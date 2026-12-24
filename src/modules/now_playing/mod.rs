//! `[now-playing]`: the song, film or program that a player of Home Assistant plays. A tap pauses it.

mod player;

use super::drawing::Drawing;
use super::home_assistant::remote::Remote;
use super::{Kind, Look, Module, Poll, Update, color, every_ms, problem, settings, white, yes};
use player::{Players, Playing};
use rune::{Color, El, TextStyle, col, el, row, text};
use serde::Deserialize;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "now-playing",
    private: &["token", "players"],
    build,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    link: String,
    token: String,
    /// The first of these that plays something is shown.
    players: Vec<String>,
    /// How often to look.
    #[serde(default = "ten_seconds")]
    every: String,
    #[serde(default = "yes")]
    cover: bool,
    #[serde(default = "yes")]
    artist: bool,
    #[serde(default)]
    album: bool,
    /// Whether a tap pauses it and goes on.
    #[serde(default = "yes")]
    tap: bool,
    #[serde(default = "white")]
    color: String,
}

fn ten_seconds() -> String {
    "10s".into()
}

struct NowPlaying {
    remote: Remote<Players>,
    artist: bool,
    album: bool,
    tap: bool,
    color: Color,
    cover: Option<Drawing>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let every = every_ms(&s.every)?;
    if every < 5_000 {
        return Err(format!("every is {:?}, but can't be under \"5s\"", s.every));
    }
    let players = Players::new(&s.link, &s.token, s.players, s.cover)?;
    Ok(Box::new(NowPlaying {
        remote: Remote::new(players, every),
        artist: s.artist,
        album: s.album,
        tap: s.tap,
        color: color(&s.color)?,
        cover: None,
    }))
}

impl NowPlaying {
    fn playing(&self) -> Option<&Playing> {
        self.remote.seen()?.as_ref()
    }
}

impl Module for NowPlaying {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let update = self.remote.poll(cx);
        let playing = self.remote.seen().and_then(Option::as_ref);
        let file = playing.and_then(|playing| playing.cover.as_ref());
        if self.cover.as_ref().map(|cover| &cover.file) != file {
            self.cover = file.map(|file| Drawing::new(file.clone(), cx.waker));
        }
        update
    }

    /// If nothing plays.
    fn is_empty(&self) -> bool {
        self.playing().is_none() && self.remote.problem().is_none()
    }

    fn tap(&mut self, _part: Option<usize>) -> bool {
        let player = self.playing().map(|playing| playing.player);
        player.is_some_and(|player| self.tap && self.remote.tap(player))
    }

    fn view(&self, look: &Look) -> El {
        let h = look.size;
        let why = self.remote.problem();
        let why = why.map(|why| problem(look.name, why, look));
        let Some(playing) = self.playing() else {
            return el().children(why);
        };
        let line = |what: &str, size: f32| {
            text(what)
                .font(TextStyle::new(size, 500.0).family(look.font))
                .color(self.color)
                .truncate()
        };
        let artist = playing.artist.as_deref().filter(|_| self.artist);
        let album = playing.album.as_deref().filter(|_| self.album);
        let under = [artist, album].into_iter().flatten();
        let words = col()
            .gap(h * 0.06)
            .grow(1.0)
            .min_w(0.0)
            .child(line(&playing.title, h * 0.32))
            .children(under.map(|what| line(what, h * 0.23).opacity(0.6)));
        let cover = self.cover.as_ref().filter(|cover| !cover.is_broken());
        let cover = cover.map(|cover| cover.view([h, h], look.scale).radius(h * 0.08));
        let shown = row()
            .w(look.width.unwrap_or(h * 5.0))
            .min_h(h)
            .items_center()
            .gap(h * 0.2)
            .children(cover)
            .child(words);
        let shown = if playing.paused || self.remote.old {
            shown.opacity(0.4)
        } else {
            shown
        };
        match why {
            Some(why) => col().gap(h * 0.1).child(shown).child(why),
            None => shown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |more: &str| {
            let start = "link = 'https://ha.test'\ntoken = 'secret'\n";
            build(format!("{start}{more}").parse().unwrap()).err()
        };
        let one = "players = ['media_player.a']\n";
        assert_eq!(try_build(one), None);
        for (bad, says) in [
            ("", "players"),
            ("players = []", "players is empty"),
            ("players = ['light.a']", "media_player.kitchen"),
            (&format!("{one}every = '4s'"), "\"5s\""),
            (&format!("{one}color = 'x'"), "color"),
        ] {
            let error = try_build(bad).unwrap();
            assert!(error.contains(says) && !error.contains("secret"), "{error}");
        }
    }
}
