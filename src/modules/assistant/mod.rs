//! `[assistant]`: what Claude or ChatGPT says to a prompt, and to `mantel ask`.

mod api;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, Poll, Update, Wake, calm, color, duration, problem, settings, white, yes,
};
use crate::hours::{reaches, time};
use crate::words::Words;
use api::{Answer, Api, ONCE, Reply, Service};
use jiff::civil::Time;
use jiff::{SignedDuration, ZonedDateTime};
use rune::{Color, El, TextStyle, col, el, text};
use serde::Deserialize;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "assistant",
    private: &["key", "prompt"],
    build,
};

/// How long to wait after an answer that went wrong.
const AGAIN_MS: i64 = 3_600_000;

/// How many questions it remembers.
const REMEMBERS: usize = 5;

/// About as many as fit on a line, unless the module has a `width`.
const WORDS_ON_A_LINE: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    service: Service,
    key: String,
    model: Option<String>,
    /// What to ask it at the times in `at`.
    prompt: Option<String>,
    at: Option<Vec<String>>,
    /// Lets it search the web.
    #[serde(default)]
    web: bool,
    /// How long the answer to a question stays.
    #[serde(default = "five_minutes")]
    stay: String,
    /// The most lines of an answer.
    #[serde(default = "eight")]
    lines: usize,
    /// Shows which service wrote it, and the websites it used.
    #[serde(default = "yes")]
    source: bool,
    #[serde(default = "white")]
    color: String,
}

fn five_minutes() -> String {
    "5m".into()
}

fn eight() -> usize {
    8
}

struct Assistant {
    api: Api,
    service: Service,
    prompt: Option<Prompt>,
    /// From `mantel ask`, until the next poll starts it.
    question: Option<String>,
    asked: Option<Asked>,
    /// The questions that `asked` follows, and their answers.
    before: Vec<(String, String)>,
    stay_ms: i64,
    lines: usize,
    source: bool,
    color: Color,
}

struct Prompt {
    text: String,
    at: Vec<Time>,
    /// When to ask next, once it has asked.
    due: Option<i64>,
    fetch: Option<Fetch<Reply>>,
    /// The last one stays until there is another.
    reply: Option<Reply>,
}

struct Asked {
    question: String,
    fetch: Fetch<Reply>,
    /// When it goes, counted from the last answer or problem.
    until: Option<i64>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if s.prompt.as_ref().is_some_and(|text| text.trim().is_empty()) {
        return Err("prompt is empty".into());
    }
    if s.at.is_some() && s.prompt.is_none() {
        return Err("at also needs a prompt".into());
    }
    let at = s.at.unwrap_or_else(|| vec!["06:00".into()]);
    if at.is_empty() {
        return Err("at is empty".into());
    }
    let at: Vec<_> = at
        .iter()
        .map(|text| time("at", text))
        .collect::<Result<_, _>>()?;
    let stay = duration("stay", &s.stay)?;
    if !(SignedDuration::from_secs(5)..=SignedDuration::from_hours(24)).contains(&stay) {
        return Err(format!(
            "stay is {:?}, but goes from \"5s\" to \"24h\"",
            s.stay
        ));
    }
    if s.lines == 0 {
        return Err("lines has to be at least 1".into());
    }
    Ok(Box::new(Assistant {
        api: Api::new(s.service, &s.key, s.model, s.web)?,
        service: s.service,
        prompt: s.prompt.map(|text| Prompt {
            text,
            at,
            due: None,
            fetch: None,
            reply: None,
        }),
        question: None,
        asked: None,
        before: Vec::new(),
        stay_ms: stay.as_millis() as i64,
        lines: s.lines,
        source: s.source,
        color: color(&s.color)?,
    }))
}

/// The next of these times of day, in Unix milliseconds and clear of the clock's flip.
fn next_of(times: &[Time], now: &ZonedDateTime) -> i64 {
    let days = [now.date(), now.date().tomorrow().expect("there is one")];
    let all = days.iter().flat_map(|day| {
        times
            .iter()
            .map(|time| reaches(*day, *time, now.time_zone()))
    });
    let all = all.flatten().map(|at| calm(at.as_millisecond()));
    all.filter(|at| *at > now.timestamp().as_millisecond())
        .min()
        .expect("tomorrow has every time")
}

/// What it has to know about the place where its answer goes.
fn system(lines: usize, now: &ZonedDateTime, words: &Words) -> String {
    format!(
        "Your answer goes on a dashboard on a wall, which people read from across the room. \
         Write it in {}, in at most {} words, as plain text without Markdown and links. \
         Start with the answer itself, and don't end with a question or an offer. It is {}.",
        words.language,
        lines * WORDS_ON_A_LINE,
        now.strftime("%A, %B %-d, %Y, %H:%M"),
    )
}

impl Assistant {
    fn start(&self, cx: &Poll, questions: Vec<String>, answers: Vec<String>) -> Fetch<Reply> {
        let system = system(self.lines, cx.now, cx.words);
        let (api, name) = (self.api.clone(), cx.name.to_owned());
        Fetch::start(cx.name, cx.waker, ONCE, move |_| {
            let reply = api.ask(&system, &questions, &answers)?;
            if let Err(why) = &reply {
                eprintln!("mantel: [{name}] {why}");
            }
            Ok(reply)
        })
    }

    /// Returns whether anything changed.
    fn poll_prompt(&mut self, cx: &Poll) -> bool {
        let now_ms = cx.now.timestamp().as_millisecond();
        let Some(prompt) = &self.prompt else {
            return false;
        };
        let start = prompt.due.is_none_or(|due| due <= now_ms);
        let fetch = start.then(|| self.start(cx, vec![prompt.text.clone()], Vec::new()));
        let prompt = self.prompt.as_mut().expect("it is there above");
        if start {
            prompt.fetch = fetch;
            prompt.due = Some(next_of(&prompt.at, cx.now));
        }
        let fetch = prompt.fetch.as_mut().expect("it has started");
        if !fetch.listen() {
            return false;
        }
        if let Some(reply) = &fetch.value {
            if reply.is_err() {
                let again = calm(now_ms + AGAIN_MS);
                prompt.due = prompt.due.map(|due| due.min(again));
            }
            prompt.reply = Some(reply.clone());
        }
        true
    }

    fn poll_question(&mut self, cx: &Poll) -> bool {
        let now_ms = cx.now.timestamp().as_millisecond();
        let mut changed = false;
        let gone = |asked: &mut Asked| asked.until.is_some_and(|until| until <= now_ms);
        if self.asked.take_if(gone).is_some() {
            self.before.clear();
            changed = true;
        }
        if let Some(question) = self.question.take() {
            let (mut questions, answers): (Vec<_>, Vec<_>) = self.before.iter().cloned().unzip();
            questions.push(question.clone());
            self.asked = Some(Asked {
                question,
                fetch: self.start(cx, questions, answers),
                until: None,
            });
            changed = true;
        }
        let Some(asked) = &mut self.asked else {
            return changed;
        };
        if asked.fetch.listen() {
            changed = true;
            asked.until = Some(calm(now_ms + self.stay_ms));
            if let Some(Ok(answer)) = &asked.fetch.value {
                self.before
                    .push((asked.question.clone(), answer.text.clone()));
                let extra = self.before.len().saturating_sub(REMEMBERS);
                self.before.drain(..extra);
            }
        }
        changed
    }

    fn answer(&self, answer: &Answer, look: &Look) -> El {
        let about = self.source.then(|| {
            let service = [self.service.name().to_owned()];
            let about: Vec<_> = service.iter().chain(&answer.sites).cloned().collect();
            self.line(&about.join("  ·  "), look.size * 0.55, look)
                .truncate()
                .opacity(0.6)
        });
        col()
            .gap(look.size * 0.3)
            .child(
                self.line(&answer.text, look.size, look)
                    .wrap_anywhere()
                    .max_lines(self.lines),
            )
            .children(about)
    }

    fn line(&self, what: &str, size: f32, look: &Look) -> El {
        text(what)
            .font(TextStyle::new(size, 500.0).family(look.font))
            .color(self.color)
            .align(look.align)
            .w_full()
    }

    /// An answer, or what is in its place.
    fn reply(&self, reply: Option<&Reply>, trouble: Option<&String>, look: &Look) -> Option<El> {
        match (reply, trouble) {
            (Some(Ok(answer)), _) => Some(self.answer(answer, look)),
            (Some(Err(why)), _) | (None, Some(why)) => Some(problem(look.name, why, look)),
            (None, None) => None,
        }
    }
}

impl Module for Assistant {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let changed = self.poll_prompt(cx) | self.poll_question(cx);
        let due = self.prompt.as_ref().and_then(|prompt| prompt.due);
        let until = self.asked.as_ref().and_then(|asked| asked.until);
        let next = due.into_iter().chain(until).min();
        Update {
            changed,
            wake: next.map_or(Wake::Never, Wake::At),
        }
    }

    fn ask(&mut self, question: &str) {
        self.question = Some(question.to_owned());
    }

    /// Until there is an answer or a question.
    fn is_empty(&self) -> bool {
        let waiting = |prompt: &Prompt| {
            let failed = prompt.fetch.as_ref().is_some_and(|f| f.problem.is_some());
            prompt.reply.is_none() && !failed
        };
        self.asked.is_none() && self.prompt.as_ref().is_none_or(waiting)
    }

    fn view(&self, look: &Look) -> El {
        let all = col()
            .w(look.width.unwrap_or(look.size * 22.0))
            .gap(look.size * 0.3);
        if let Some(asked) = &self.asked {
            let fetch = &asked.fetch;
            let reply = self.reply(fetch.value.as_ref(), fetch.problem.as_ref(), look);
            let question = self
                .line(&asked.question, look.size * 0.7, look)
                .wrap_anywhere()
                .max_lines(3)
                .opacity(0.6);
            let waiting = || self.line("...", look.size, look);
            return all.child(question).child(reply.unwrap_or_else(waiting));
        }
        let Some(prompt) = &self.prompt else {
            return el();
        };
        let trouble = prompt.fetch.as_ref().and_then(|f| f.problem.as_ref());
        all.children(self.reply(prompt.reply.as_ref(), trouble, look))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::EN;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        let one = "service = 'claude'\nkey = 'a'\n";
        assert_eq!(try_build(one), None);
        let full = "service = 'chatgpt'\nkey = 'a'\nmodel = 'b'\nprompt = 'Hi'\nat = ['06:00', '18:30']\n\
            web = true\nstay = '1m'\nlines = 3\nsource = false\ncolor = '#0f0'";
        assert_eq!(try_build(full), None);
        for (bad, says) in [
            ("key = 'a'", "service"),
            ("service = 'claude'", "key"),
            ("service = 'hal'\nkey = 'a'", "service"),
            ("service = 'claude'\nkey = ''", "key"),
        ] {
            assert!(try_build(bad).unwrap().contains(says), "{bad}");
        }
        for (bad, says) in [
            ("prompt = ' '", "prompt"),
            ("at = ['06:00']", "needs a prompt"),
            ("prompt = 'Hi'\nat = []", "at is empty"),
            ("prompt = 'Hi'\nat = ['6']", "at"),
            ("stay = '1s'", "stay"),
            ("lines = 0", "lines"),
            ("model = ''", "model"),
            ("color = 'x'", "color"),
        ] {
            let error = try_build(&format!("{one}{bad}")).unwrap();
            assert!(error.contains(says), "{bad}: {error}");
        }
    }

    #[test]
    fn it_asks_at_the_next_time() {
        let times = ["06:00", "18:30", "02:30"].map(|text| time("at", text).unwrap());
        let next = |now: &str| {
            let now: ZonedDateTime = format!("{now}[America/New_York]").parse().unwrap();
            let next = jiff::Timestamp::from_millisecond(next_of(&times, &now)).unwrap();
            let next = next.to_zoned_datetime(now.time_zone().clone());
            next.strftime("%d %H:%M:%S").to_string()
        };
        assert_eq!(next("2026-12-24T03:00:00"), "24 06:00:02");
        assert_eq!(next("2026-12-24T06:00:01"), "24 06:00:02");
        assert_eq!(next("2026-12-24T06:00:02"), "24 18:30:02");
        assert_eq!(next("2026-12-24T18:30:02"), "25 02:30:02");
        // The clocks skip 2:30 on March 14.
        assert_eq!(next("2027-03-14T00:00:00"), "14 03:00:02");
    }

    #[test]
    fn it_knows_where_its_answer_goes() {
        let now = "2027-01-15T10:08:20[America/New_York]".parse().unwrap();
        let system = system(8, &now, &EN);
        assert!(system.contains("in English, in at most 64 words"));
        assert!(system.ends_with("It is Friday, January 15, 2027, 10:08."));
        assert!(!system.contains("York"));
    }
}
