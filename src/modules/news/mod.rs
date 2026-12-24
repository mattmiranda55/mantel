//! `[news]`: headlines from RSS and Atom feeds, one after another.

mod feeds;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, Poll, Update, Wake, color, every_ms, next_change, problem, settings,
};
use crate::config::Length;
use feeds::{Feeds, Headline};
use rune::{Color, El, TextStyle, col, el, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "news",
    private: &[],
    build,
};

const LOOK_AGAIN: Duration = Duration::from_secs(600);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    feeds: Vec<String>,
    #[serde(default = "quarter_minute")]
    every: String,
    /// How wide headlines can get.
    #[serde(default = "most")]
    width: Length,
    /// Headlines that need more lines than this are cut short.
    #[serde(default = "two")]
    lines: usize,
    /// Shows which feed a headline is from.
    #[serde(default = "yes")]
    source: bool,
    #[serde(default = "white")]
    color: String,
}

fn quarter_minute() -> String {
    "15s".into()
}

fn most() -> Length {
    Length::Percent(80.0)
}

fn two() -> usize {
    2
}

fn yes() -> bool {
    true
}

fn white() -> String {
    "#ffffff".into()
}

struct News {
    feeds: Option<Feeds>,
    fetch: Option<Fetch<Vec<Headline>>>,
    every_ms: i64,
    width: Length,
    lines: usize,
    source: bool,
    color: Color,
    shown: Option<Headline>,
    changes_at: i64,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if s.feeds.is_empty() {
        return Err("feeds is empty".into());
    }
    let web = |link: &&String| !link.starts_with("https://") && !link.starts_with("http://");
    if let Some(link) = s.feeds.iter().find(web) {
        return Err(format!("the feed {link:?} has to start with https://"));
    }
    if s.lines == 0 {
        return Err("lines has to be at least 1".into());
    }
    Ok(Box::new(News {
        feeds: Some(Feeds::new(s.feeds)),
        fetch: None,
        every_ms: every_ms(&s.every)?,
        width: s.width,
        lines: s.lines,
        source: s.source,
        color: color(&s.color)?,
        shown: None,
        changes_at: 0,
    }))
}

/// The headline after `shown`, or the newest if that one is gone from the list or was the last.
fn following<'a>(headlines: &'a [Headline], shown: Option<&Headline>) -> Option<&'a Headline> {
    let index = headlines.iter().position(|h| Some(h) == shown);
    index
        .and_then(|index| headlines.get(index + 1))
        .or(headlines.first())
}

impl Module for News {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let feeds = self.feeds.take().expect("this only starts once");
            Fetch::start(KIND.name, cx.waker, LOOK_AGAIN, move |_| feeds.fetch())
        });
        let heard = fetch.listen();
        let now_ms = cx.now.timestamp().as_millisecond();
        let due = self.shown.is_none() || now_ms >= self.changes_at;
        let mut changed = heard && self.shown.is_none();
        if let (true, Some(headlines)) = (due, &fetch.value) {
            let next = following(headlines, self.shown.as_ref()).cloned();
            changed |= next != self.shown;
            self.shown = next;
            self.changes_at = next_change(now_ms, self.every_ms);
        }
        Update {
            changed,
            // The first headlines wake the app themselves.
            wake: Wake::At(if self.changes_at > now_ms {
                self.changes_at
            } else {
                now_ms + 60_000
            }),
        }
    }

    fn view(&self, look: &Look) -> El {
        let Some(headline) = &self.shown else {
            let why = self.fetch.as_ref().and_then(|f| f.problem.as_ref());
            return el().children(why.map(|why| problem(KIND.name, why, look)));
        };
        let line = |what: &str, size: f32, weight: f32| {
            text(what)
                .font(TextStyle::new(size, weight).family(look.font))
                .color(self.color)
                .align(look.align)
                .w_full()
        };
        let source = self.source.then(|| {
            line(&headline.source, look.size * 0.55, 500.0)
                .truncate()
                .opacity(0.6)
        });
        col()
            .w(self.width.of(look.screen_w))
            .gap(look.size * 0.15)
            .children(source)
            .child(
                line(&headline.title, look.size, 500.0)
                    .wrap()
                    .max_lines(self.lines),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use feeds::tests::headline;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        let feed = "feeds = ['https://x.test/rss']\n";
        assert_eq!(try_build(feed), None);
        let full = format!("{feed}every = '1m'\nwidth = 900\nlines = 1\nsource = false");
        assert_eq!(try_build(&full), None);
        assert!(try_build("").unwrap().contains("feeds"));
        assert!(try_build("feeds = []").unwrap().contains("empty"));
        assert!(try_build("feeds = ['x.test']").unwrap().contains("x.test"));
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
    }
}
