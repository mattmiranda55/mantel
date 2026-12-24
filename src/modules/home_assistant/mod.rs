//! `[home-assistant]`: the state of chosen things in a home. It only reads.

mod api;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, Poll, Update, Wake, calm, color, every_ms, half_minute, labelled, problem,
    settings, white,
};
use crate::words::Words;
use api::{Api, Entity, State, Thing};
use rune::{Color, El, col, el};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "home-assistant",
    private: &["token", "entities"],
    build,
};

/// States fade once fetching them has failed for this many times `every`.
const OLD_AFTER: i64 = 5;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    link: String,
    token: String,
    entities: Vec<Entity>,
    /// How often to look.
    #[serde(default = "half_minute")]
    every: String,
    #[serde(default = "white")]
    color: String,
}

struct Home {
    api: Option<Api>,
    fetch: Option<Fetch<Vec<Thing>>>,
    every_ms: i64,
    color: Color,
    /// Whether the states are too old to trust.
    old: bool,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let every = every_ms(&s.every)?;
    if every < 5_000 {
        return Err(format!("every is {:?}, but can't be under \"5s\"", s.every));
    }
    Ok(Box::new(Home {
        api: Some(Api::new(&s.link, &s.token, s.entities)?),
        fetch: None,
        every_ms: every,
        color: color(&s.color)?,
        old: false,
    }))
}

fn say<'a>(state: &'a State, words: &Words) -> &'a str {
    let words = &words.home;
    match state {
        State::Text(text) => text,
        State::Open => words.open,
        State::Closed => words.closed,
        State::Detected => words.detected,
        State::Clear => words.clear,
        State::Fine => words.fine,
        State::Locked => words.locked,
        State::Unlocked => words.unlocked,
        State::On => words.on,
        State::Off => words.off,
        State::Home => words.home,
        State::Away => words.away,
        State::Unknown => "–",
        State::Missing => words.missing,
    }
}

impl Module for Home {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let every = Duration::from_millis(self.every_ms as u64);
        let fetch = self.fetch.get_or_insert_with(|| {
            let mut api = self.api.take().expect("this only starts once");
            let name = cx.name.to_owned();
            Fetch::start(cx.name, cx.waker, every, move |_| api.fetch(&name))
        });
        let heard = fetch.listen();
        let now_ms = cx.now.timestamp().as_millisecond();
        let old_at = fetch
            .failing_since
            .map(|since| calm(since.as_millisecond() + OLD_AFTER * self.every_ms));
        let old = old_at.is_some_and(|at| at <= now_ms);
        let aged = std::mem::replace(&mut self.old, old) != old;
        let wake = old_at.filter(|_| !old);
        Update {
            changed: heard || aged,
            wake: wake.map_or(Wake::Never, Wake::At),
        }
    }

    fn view(&self, look: &Look) -> El {
        let h = look.size;
        let fetch = self.fetch.as_ref();
        let Some(things) = fetch.and_then(|fetch| fetch.value.as_ref()) else {
            let why = fetch.and_then(|fetch| fetch.problem.as_ref());
            return el().children(why.map(|why| problem(look.name, why, look)));
        };
        let width = look.width.unwrap_or(h * 16.0);
        let things = things.iter().map(|thing| {
            let faded = matches!(thing.state, State::Unknown | State::Missing);
            let state = say(&thing.state, look.words);
            labelled(&thing.name, state, faded, self.color, width, look)
        });
        let things = col().w(width).gap(h * 0.55).children(things);
        if self.old {
            things.opacity(0.4)
        } else {
            things
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |more: &str| {
            let start = "link = 'https://ha.test'\ntoken = 'abc'\n";
            build(format!("{start}{more}").parse().unwrap()).err()
        };
        let one = "entities = [{ id = 'light.a' }, { id = 'lock.b', name = 'B' }]\n";
        assert_eq!(try_build(one), None);
        assert_eq!(
            try_build(&format!("{one}every = '5s'\ncolor = '#fff'")),
            None
        );
        for (bad, says) in [
            ("", "entities"),
            ("entities = [{ name = 'A' }]", "id"),
            (&format!("{one}every = '4s'"), "\"5s\""),
            (&format!("{one}every = 'x'"), "every"),
        ] {
            assert!(try_build(bad).unwrap().contains(says), "{bad}");
        }
    }
}
