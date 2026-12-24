//! `[news]`: headlines from RSS and Atom feeds, one after another.

mod feeds;
mod html;

use super::fetch::Fetch;
use super::{
    Hidden, Kind, Look, Module, Poll, Update, Wake, color, every_ms, next_change, problem,
    settings, white, yes,
};
use crate::words::Words;
use feeds::{Feeds, Headline};
use rune::{Color, El, TextStyle, col, el, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "news",
    private: &["hide"],
    build,
};

const LOOK_AGAIN: Duration = Duration::from_secs(600);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    feeds: Vec<String>,
    #[serde(default = "quarter_minute")]
    every: String,
    /// Headlines that need more lines than this are cut short.
    #[serde(default = "two")]
    lines: usize,
    /// How many lines of the text about it to show under a headline.
    #[serde(default)]
    summary: usize,
    /// Leaves out headlines with one of these.
    #[serde(default)]
    hide: Vec<String>,
    /// Shows which feed a headline is from.
    #[serde(default = "yes")]
    source: bool,
    /// Shows how long ago a headline came out.
    #[serde(default = "yes")]
    age: bool,
    #[serde(default = "white")]
    color: String,
}

fn quarter_minute() -> String {
    "15s".into()
}

fn two() -> usize {
    2
}

struct News {
    feeds: Option<Feeds>,
    fetch: Option<Fetch<Vec<Headline>>>,
    every_ms: i64,
    lines: usize,
    summary: usize,
    source: bool,
    age: bool,
    color: Color,
    shown: Option<Headline>,
    /// When the one on screen went up, in Unix seconds.
    shown_at: i64,
    changes_at: i64,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if s.feeds.is_empty() {
        return Err("feeds is empty".into());
    }
    let web = |link: &String| link.starts_with("https://") || link.starts_with("http://");
    if !s.feeds.iter().all(web) {
        return Err("each of the feeds has to start with https://".into());
    }
    if s.lines == 0 {
        return Err("lines has to be at least 1".into());
    }
    Ok(Box::new(News {
        feeds: Some(Feeds::new(s.feeds, Hidden::new(&s.hide)?)),
        fetch: None,
        every_ms: every_ms(&s.every)?,
        lines: s.lines,
        summary: s.summary,
        source: s.source,
        age: s.age,
        color: color(&s.color)?,
        shown: None,
        shown_at: 0,
        changes_at: 0,
    }))
}

/// The headline after `shown`, or the newest if that one is gone from the list or was the last.
fn following<'a>(headlines: &'a [Headline], shown: Option<&Headline>) -> Option<&'a Headline> {
    // The rest can change, such as a summary that counts comments.
    let index = headlines
        .iter()
        .position(|h| shown.is_some_and(|shown| h.title == shown.title));
    index
        .and_then(|index| headlines.get(index + 1))
        .or(headlines.first())
}

fn ago(seconds: i64, words: &Words) -> String {
    let minutes = seconds.max(0) / 60;
    match minutes {
        0 => words.just_now.into(),
        1..60 => words.minutes_ago.of(minutes),
        60..1440 => words.hours_ago.of(minutes / 60),
        _ => words.days_ago.of(minutes / 1440),
    }
}

impl Module for News {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let feeds = self.feeds.take().expect("this only starts once");
            let name = cx.name.to_owned();
            Fetch::start(cx.name, cx.waker, LOOK_AGAIN, move |_| feeds.fetch(&name))
        });
        let heard = fetch.listen();
        let now_ms = cx.now.timestamp().as_millisecond();
        let due = self.shown.is_none() || now_ms >= self.changes_at;
        let mut changed = heard && self.shown.is_none();
        if let (true, Some(headlines)) = (due, &fetch.value) {
            let next = following(headlines, self.shown.as_ref()).cloned();
            changed |= next != self.shown;
            self.shown_at = cx.now.timestamp().as_second();
            self.shown = next;
            self.changes_at = next_change(now_ms, self.every_ms);
        }
        Update {
            changed,
            // The first headlines wake the app themselves.
            wake: match self.shown {
                Some(_) => Wake::At(self.changes_at),
                None => Wake::Never,
            },
        }
    }

    /// Goes on to the next headline.
    fn tap(&mut self, _part: Option<usize>) -> bool {
        self.changes_at = 0;
        self.shown.is_some()
    }

    /// If every headline is hidden.
    fn is_empty(&self) -> bool {
        let fetch = self.fetch.as_ref();
        self.shown.is_none() && fetch.is_some_and(|f| f.value.is_some() && f.problem.is_none())
    }

    fn view(&self, look: &Look) -> El {
        let Some(headline) = &self.shown else {
            let why = self.fetch.as_ref().and_then(|f| f.problem.as_ref());
            return el().children(why.map(|why| problem(look.name, why, look)));
        };
        let line = |what: &str, size: f32, weight: f32| {
            text(what)
                .font(TextStyle::new(size, weight).family(look.font))
                .color(self.color)
                .align(look.align)
                .w_full()
        };
        let source = self.source.then(|| headline.source.clone());
        let age = headline.published.filter(|_| self.age);
        let age = age.map(|at| ago(self.shown_at - at, look.words));
        let about: Vec<_> = source.into_iter().chain(age).collect();
        let about = (!about.is_empty()).then(|| {
            line(&about.join("  ·  "), look.size * 0.55, 500.0)
                .truncate()
                .opacity(0.6)
        });
        let summary = headline.summary.as_ref().filter(|_| self.summary > 0);
        let summary = summary.map(|summary| {
            line(summary, look.size * 0.65, 400.0)
                .wrap()
                .max_lines(self.summary)
                .opacity(0.75)
        });
        col()
            .w(look.width.unwrap_or(look.screen_w * 0.8))
            .gap(look.size * 0.15)
            .children(about)
            .child(
                line(&headline.title, look.size, 500.0)
                    .wrap()
                    .max_lines(self.lines),
            )
            .children(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::EN;
    use feeds::tests::headline;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        let feed = "feeds = ['https://x.test/rss']\n";
        assert_eq!(try_build(feed), None);
        let full = format!(
            "{feed}every = '1m'\nlines = 1\nsummary = 2\nhide = ['war']\nsource = false\nage = false"
        );
        assert_eq!(try_build(&full), None);
        assert!(try_build("").unwrap().contains("feeds"));
        assert!(try_build("feeds = []").unwrap().contains("empty"));
        assert!(
            try_build("feeds = ['x.test']")
                .unwrap()
                .contains("https://")
        );
        assert!(
            try_build(&format!("{feed}lines = 0"))
                .unwrap()
                .contains("lines")
        );
        assert!(
            try_build(&format!("{feed}every = 'x'"))
                .unwrap()
                .contains("every")
        );
    }

    #[test]
    fn ages_are_rounded_down() {
        let ago = |seconds| ago(seconds, &EN);
        assert_eq!([ago(-5), ago(59)], ["now", "now"]);
        assert_eq!([ago(60), ago(3599)], ["1 minute ago", "59 minutes ago"]);
        assert_eq!([ago(7200), ago(90_000)], ["2 hours ago", "1 day ago"]);
    }

    #[test]
    fn headlines_go_around() {
        let list = [headline("a", None), headline("b", None)];
        let after = |shown: Option<&str>| {
            let shown = shown.map(|title| headline(title, None));
            following(&list, shown.as_ref()).unwrap().title.clone()
        };
        assert_eq!(after(None), "a");
        assert_eq!(after(Some("a")), "b");
        assert_eq!(after(Some("b")), "a");
        assert_eq!(after(Some("gone")), "a");
        assert_eq!(following(&[], None), None);
        let mut changed = headline("a", None);
        changed.summary = Some("9 comments".into());
        assert_eq!(following(&list, Some(&changed)), Some(&list[1]));
    }
}
