//! `[assistant]`: what Claude or ChatGPT says to a prompt, and to `mantel ask`.

mod api;
mod ear;

use super::drawing::Drawing;
use super::fetch::Fetch;
use super::{
    Kind, Look, Module, Poll, Update, Wake, calm, color, duration, problem, settings, white, yes,
};
use crate::hours::{reaches, time};
use crate::words::Words;
use api::{Answer, Api, ONCE, Reply, Service};
use ear::{Ear, Heard, Listening, Reader, Stage};
use jiff::civil::Time;
use jiff::{SignedDuration, ZonedDateTime};
use rune::{Align, Color, El, TextStyle, col, row, text};
use serde::Deserialize;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "assistant",
    private: &["key", "prompt", "voice_key", "voice_command"],
    build,
};

/// How long to wait after an answer that went wrong.
const AGAIN_MS: i64 = 3_600_000;

/// How long its page stays for an answer, unless that goes sooner.
const READ_MS: i64 = 60_000;

/// How long it says that it didn't hear anything.
const NOTICE_MS: i64 = 8_000;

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
    /// Lets people ask with a microphone.
    #[serde(default)]
    voice: bool,
    /// For OpenAI, which turns speech into text. Not needed if `key` is for it, too.
    voice_key: Option<String>,
    /// Turns speech into text instead of OpenAI.
    voice_command: Option<String>,
    /// As `arecord -L` calls it.
    microphone: Option<String>,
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
    ear: Option<Ear>,
    /// Whether the next poll starts to listen.
    tapped: bool,
    listening: Option<(Listening, Stage)>,
    /// What went wrong with the microphone, or none if it didn't hear anything, and until when to say so.
    notice: Option<(Option<String>, i64)>,
    /// The microphone, plain and red.
    pictures: Option<[Drawing; 2]>,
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
    /// Until when its page has to stay for it, counted the same way.
    read_until: Option<i64>,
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
    let api = Api::new(s.service, &s.key, s.model, s.web)?;
    let ear = if s.voice {
        let reader = match (s.voice_command, s.voice_key) {
            (Some(_), Some(_)) => return Err("set either voice_key or voice_command".into()),
            (Some(command), None) if command.trim().is_empty() => {
                return Err("voice_command is empty".into());
            }
            (Some(command), None) => Reader::Command(command),
            (None, Some(key)) => {
                let api = Api::new(Service::ChatGpt, &key, None, false);
                Reader::OpenAi(Box::new(api.map_err(|e| format!("voice_{e}"))?))
            }
            (None, None) if s.service == Service::ChatGpt => Reader::OpenAi(Box::new(api.clone())),
            (None, None) => {
                return Err(
                    "voice also needs voice_key or voice_command, because Claude \
                    doesn't turn speech into text"
                        .into(),
                );
            }
        };
        let microphone = s.microphone.unwrap_or_else(|| "default".into());
        Some(Ear { microphone, reader })
    } else {
        for (key, is_set) in [
            ("voice_key", s.voice_key.is_some()),
            ("voice_command", s.voice_command.is_some()),
            ("microphone", s.microphone.is_some()),
        ] {
            if is_set {
                return Err(format!("{key} also needs voice = true"));
            }
        }
        None
    };
    Ok(Box::new(Assistant {
        api,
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
        ear,
        tapped: false,
        listening: None,
        notice: None,
        pictures: None,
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

/// A microphone in that color.
fn microphone(color: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="none" stroke="{color}" stroke-width="5" stroke-linecap="round"><rect x="23" y="6" width="18" height="32" rx="9" fill="{color}" stroke="none"/><path d="M14 29a18 18 0 0 0 36 0M32 48v10M22 58h20"/></svg>"#
    )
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

    /// Returns when to look at the microphone again.
    fn poll_voice(&mut self, cx: &Poll, changed: &mut bool) -> Option<i64> {
        let now_ms = cx.now.timestamp().as_millisecond();
        let ear = self.ear.as_ref()?;
        self.pictures.get_or_insert_with(|| {
            ["#ffffff", "#ff453a"].map(|c| Drawing::new(microphone(c).into_bytes(), cx.waker))
        });
        if std::mem::take(&mut self.tapped) {
            self.notice = None;
            let listening = ear.listen(cx.waker, cx.words.code);
            self.listening = Some((listening, Stage::Recording));
            *changed = true;
        }
        *changed |= self.notice.take_if(|(_, until)| *until <= now_ms).is_some();
        if let Some((listening, shown)) = &mut self.listening {
            let stage = listening.stage();
            if stage != *shown && calm(now_ms) != now_ms {
                return Some(calm(now_ms));
            }
            if stage != *shown {
                *changed = true;
                *shown = stage.clone();
            }
            if let Stage::Done(done) = stage {
                self.listening = None;
                let trouble = match done {
                    Ok(Heard::Question(question)) => {
                        self.question = Some(question);
                        return None;
                    }
                    Ok(Heard::Cancelled) => return None,
                    Ok(Heard::Nothing) => None,
                    Err(why) => {
                        eprintln!("mantel: [{}] {why}", cx.name);
                        Some(why)
                    }
                };
                self.notice = Some((trouble, calm(now_ms + NOTICE_MS)));
            }
        }
        self.notice.as_ref().map(|(_, until)| *until)
    }

    fn poll_question(&mut self, cx: &Poll) -> bool {
        let now_ms = cx.now.timestamp().as_millisecond();
        let mut changed = false;
        // The next question can follow up on it.
        let listening = self.listening.is_some();
        let gone =
            |asked: &mut Asked| !listening && asked.until.is_some_and(|until| until <= now_ms);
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
                read_until: None,
            });
            changed = true;
        }
        let Some(asked) = &mut self.asked else {
            return changed;
        };
        if asked.fetch.listen() {
            changed = true;
            asked.until = Some(calm(now_ms + self.stay_ms));
            asked.read_until = Some(now_ms + self.stay_ms.min(READ_MS));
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

    /// One of the pictures, with words next to it.
    fn microphone(&self, picture: usize, what: &str, size: f32, look: &Look) -> El {
        let pictures = self.pictures.as_ref();
        let picture = pictures.map(|all| all[picture].view([size * 1.2; 2], look.scale));
        let line = row()
            .items_center()
            .gap(size * 0.4)
            .children(picture)
            .child(self.words(what, size, look));
        match look.align {
            Align::Start => line.justify_start(),
            Align::End => line.justify_end(),
            _ => line.justify_center(),
        }
    }

    fn words(&self, what: &str, size: f32, look: &Look) -> El {
        text(what)
            .font(TextStyle::new(size, 500.0).family(look.font))
            .color(self.color)
    }

    fn line(&self, what: &str, size: f32, look: &Look) -> El {
        self.words(what, size, look).align(look.align).w_full()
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
        let mut changed = false;
        let voice = self.poll_voice(cx, &mut changed);
        changed |= self.poll_prompt(cx) | self.poll_question(cx);
        let due = self.prompt.as_ref().and_then(|prompt| prompt.due);
        let asked = self.asked.as_ref().filter(|_| self.listening.is_none());
        let until = asked.and_then(|asked| asked.until);
        let next = due.into_iter().chain(until).chain(voice).min();
        Update {
            changed,
            wake: next.map_or(Wake::Never, Wake::At),
        }
    }

    fn ask(&mut self, question: &str) {
        self.question = Some(question.to_owned());
    }

    /// Starts to listen, or ends that.
    fn tap(&mut self, _part: Option<usize>) -> bool {
        match &self.listening {
            Some((listening, _)) => listening.finish(),
            None => self.tapped = self.ear.is_some(),
        }
        self.ear.is_some()
    }

    /// Nobody can see that it listens any more.
    fn hide(&mut self) {
        self.tapped = false;
        self.listening = None;
        self.notice = None;
    }

    fn is_busy(&self, now_ms: i64) -> bool {
        let reading = |asked: &Asked| asked.read_until.is_none_or(|until| until > now_ms);
        self.tapped || self.listening.is_some() || self.asked.as_ref().is_some_and(reading)
    }

    /// Until there is an answer or a question.
    fn is_empty(&self) -> bool {
        let waiting = |prompt: &Prompt| {
            let failed = prompt.fetch.as_ref().is_some_and(|f| f.problem.is_some());
            prompt.reply.is_none() && !failed
        };
        self.ear.is_none() && self.asked.is_none() && self.prompt.as_ref().is_none_or(waiting)
    }

    fn view(&self, look: &Look) -> El {
        let h = look.size;
        let all = col().w(look.width.unwrap_or(h * 22.0)).gap(h * 0.3);
        let small = |what: &str| self.line(what, h * 0.7, look).wrap_anywhere();
        let waiting = || self.line("...", h, look);
        if let Some((_, stage)) = &self.listening {
            return all.child(match stage {
                Stage::Recording => self.microphone(1, look.words.listening, h, look),
                Stage::Reading | Stage::Done(_) => waiting(),
            });
        }
        let all = if let Some((trouble, _)) = &self.notice {
            all.child(match trouble {
                Some(why) => problem(look.name, why, look),
                None => small(look.words.heard_nothing),
            })
        } else if let Some(asked) = &self.asked {
            let fetch = &asked.fetch;
            let reply = self.reply(fetch.value.as_ref(), fetch.problem.as_ref(), look);
            let is_waiting = reply.is_none();
            let all = all
                .child(small(&asked.question).max_lines(3).opacity(0.6))
                .child(reply.unwrap_or_else(waiting));
            if is_waiting {
                return all;
            }
            all
        } else if let Some(prompt) = &self.prompt {
            let trouble = prompt.fetch.as_ref().and_then(|f| f.problem.as_ref());
            all.children(self.reply(prompt.reply.as_ref(), trouble, look))
        } else {
            all
        };
        let ear = self.ear.as_ref();
        all.children(ear.map(|_| {
            self.microphone(0, look.words.tap_to_ask, h * 0.7, look)
                .opacity(0.6)
        }))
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
        let chatgpt = "service = 'chatgpt'\nkey = 'a'\nvoice = true\nmicrophone = 'plughw:1'";
        assert_eq!(try_build(chatgpt), None);
        for voice in ["voice_key = 'b'", "voice_command = 'whisper-cli -f'"] {
            assert_eq!(try_build(&format!("{one}voice = true\n{voice}")), None);
        }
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
            ("voice = true", "voice_key or voice_command"),
            ("voice = true\nvoice_key = ''", "voice_key"),
            ("voice = true\nvoice_command = ' '", "voice_command"),
            (
                "voice = true\nvoice_key = 'a'\nvoice_command = 'a'",
                "either",
            ),
            ("voice_key = 'a'", "needs voice = true"),
            ("microphone = 'a'", "needs voice = true"),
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
