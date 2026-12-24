//! `[home-assistant]`: the state of chosen things in a home. A tap can switch the ones that allow it.

mod api;
pub mod connection;
pub mod remote;

use super::{
    Kind, Look, Module, Poll, Update, color, every_ms, half_minute, labelled, problem, settings,
    white,
};
use crate::words::Words;
use api::{Api, Entity, State};
use remote::Remote;
use rune::{Color, El, col, el};
use serde::Deserialize;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "home-assistant",
    private: &["token", "entities"],
    build,
};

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
    remote: Remote<Api>,
    /// Which entities a tap switches.
    taps: Vec<bool>,
    color: Color,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let every = every_ms(&s.every)?;
    if every < 5_000 {
        return Err(format!("every is {:?}, but can't be under \"5s\"", s.every));
    }
    Ok(Box::new(Home {
        taps: s.entities.iter().map(|entity| entity.tap).collect(),
        remote: Remote::new(Api::new(&s.link, &s.token, s.entities)?, every),
        color: color(&s.color)?,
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
        self.remote.poll(cx)
    }

    fn tap(&mut self, part: Option<usize>) -> bool {
        part.is_some_and(|entity| self.remote.tap(entity))
    }

    fn view(&self, look: &Look) -> El {
        let h = look.size;
        let why = self.remote.problem();
        let why = why.map(|why| problem(look.name, why, look));
        let Some(things) = self.remote.seen() else {
            return el().children(why);
        };
        let width = look.width.unwrap_or(h * 16.0);
        let lines = things.iter().zip(&self.taps).enumerate();
        let lines = lines.map(|(entity, (thing, tap))| {
            let faded = matches!(thing.state, State::Unknown | State::Missing);
            let state = say(&thing.state, look.words);
            let line = labelled(&thing.name, state, faded, self.color, width, look);
            // The gap between two lines belongs to them, so that a finger finds them.
            let line = line.py(h * 0.275);
            if *tap { look.part(line, entity) } else { line }
        });
        let lines = col().w(width).my(-h * 0.275).children(lines);
        let lines = if self.remote.old {
            lines.opacity(0.4)
        } else {
            lines
        };
        match why {
            Some(why) => col().gap(h * 0.55).child(lines).child(why),
            None => lines,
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
