//! `[sports]`: the game that is on, the last score or the next game of each team.

mod espn;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, clock_format, color, day_name, duration,
    problem, settings, twelve, white, yes,
};
use crate::words::Words;
use espn::{Game, Side, State, Team};
use jiff::ZonedDateTime;
use rune::{Align, Color, El, Image, ImageCache, SurfaceFit, TextStyle, col, el, row, text};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "sports",
    private: &[],
    build,
};

/// Only a game that is on needs the network this often.
const EVERY: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    teams: Vec<String>,
    /// How long a score stays, from the start of the game.
    #[serde(default = "most_of_a_day")]
    keep: String,
    /// Leaves out games that are further away than this.
    #[serde(default = "week")]
    ahead: String,
    #[serde(default = "yes")]
    logos: bool,
    /// Shows the teams' names. Without them, a team that has no logo still gets its name.
    #[serde(default = "yes")]
    names: bool,
    #[serde(default = "yes")]
    league: bool,
    #[serde(default = "twelve")]
    hours: u8,
    #[serde(default = "white")]
    color: String,
}

fn most_of_a_day() -> String {
    "18h".into()
}

fn week() -> String {
    "168h".into()
}

struct Shown {
    team: Option<Team>,
    fetch: Option<Fetch<Option<Game>>>,
}

struct Sports {
    teams: Vec<Shown>,
    logos: bool,
    names: bool,
    league: bool,
    time_format: &'static str,
    color: Color,
    cache: Option<ImageCache>,
    /// By file and by width in pixels.
    drawn: RefCell<HashMap<(PathBuf, u32), Image>>,
    now: ZonedDateTime,
    /// Midnight, when "Tomorrow" turns into "Today".
    changes_at: i64,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if s.teams.is_empty() {
        return Err("teams is empty".into());
    }
    if !s.logos && !s.names {
        return Err("there is nothing to show with logos and names off".into());
    }
    let keep = duration("keep", &s.keep)?;
    let ahead = duration("ahead", &s.ahead)?;
    let teams = s.teams.iter().map(|team| {
        Ok(Shown {
            team: Some(Team::new(team, keep, ahead)?),
            fetch: None,
        })
    });
    Ok(Box::new(Sports {
        teams: teams.collect::<Result<_, String>>()?,
        logos: s.logos,
        names: s.names,
        league: s.league,
        time_format: clock_format(s.hours)?,
        color: color(&s.color)?,
        cache: None,
        drawn: RefCell::default(),
        now: ZonedDateTime::default(),
        changes_at: 0,
    }))
}

impl Module for Sports {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        self.cache
            .get_or_insert_with(|| ImageCache::new(cx.waker.clone()));
        let mut heard = false;
        for shown in &mut self.teams {
            let fetch = shown.fetch.get_or_insert_with(|| {
                let mut team = shown.team.take().expect("this only starts once");
                let name = cx.name.to_owned();
                Fetch::start(cx.name, cx.waker, EVERY, move |_| team.fetch(&name))
            });
            heard |= fetch.listen();
        }
        let due = cx.now.timestamp().as_millisecond() >= self.changes_at;
        if heard || due {
            self.now = cx.now.clone();
            let midnight = self.now.tomorrow().and_then(|day| day.start_of_day());
            let midnight = midnight.expect("there is a tomorrow").timestamp();
            self.changes_at = midnight.as_millisecond() + OFFSET_MS;
        }
        Update {
            changed: heard || due,
            wake: Wake::At(self.changes_at),
        }
    }

    fn view(&self, look: &Look) -> El {
        let fetches = || self.teams.iter().flat_map(|team| &team.fetch);
        let mut games: Vec<&Game> = Vec::new();
        for game in fetches().flat_map(|f| &f.value).flatten() {
            // Two of the teams can play each other.
            if games.iter().all(|shown| shown.id != game.id) {
                games.push(game);
            }
        }
        if games.is_empty() {
            if let Some(why) = fetches().find_map(|f| f.problem.as_ref()) {
                return problem(look.name, why, look);
            }
            let loaded = !self.teams.is_empty() && fetches().all(|f| f.value.is_some());
            let none = || {
                self.text(look.words.no_games, look.size * 0.32, look)
                    .opacity(0.6)
            };
            return el().children(loaded.then(none));
        }
        col()
            .w(look.width.unwrap_or(look.size * 6.0))
            .gap(look.size * 0.22)
            .children(games.into_iter().map(|game| self.game(game, look)))
    }
}

impl Sports {
    fn text(&self, what: &str, size: f32, look: &Look) -> El {
        text(what)
            .font(TextStyle::new(size, 500.0).family(look.font))
            .color(self.color)
    }

    fn logo(&self, side: &Side, width: f32, look: &Look) -> El {
        let place = el().size(width, width);
        let Some(file) = &side.logo else {
            return place;
        };
        let cache = self.cache.as_ref().expect("the first poll makes the cache");
        let pixels = (width * look.scale).round() as u32;
        let mut drawn = self.drawn.borrow_mut();
        let logo = drawn.entry((file.clone(), pixels)).or_insert_with(|| {
            cache.file_resized(file, [width, width], look.scale, SurfaceFit::Fit)
        });
        place.pixels(logo.pixels())
    }

    fn side(&self, game: &Game, side: &Side, look: &Look) -> El {
        let h = look.size;
        let scored = matches!(game.state, State::On | State::Over);
        let score = side.score.as_deref().filter(|_| scored);
        let named = self.names || side.logo.is_none();
        let name = if named { side.name.as_str() } else { "" };
        let lost = game.state == State::Over && !side.won;
        row()
            .items_center()
            .gap(h * 0.14)
            .children(self.logos.then(|| self.logo(side, h * 0.44, look)))
            .child(
                self.text(name, h * 0.32, look)
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .children(score.map(|score| self.text(score, h * 0.36, look)))
            .opacity(if lost { 0.6 } else { 1.0 })
    }

    fn game(&self, game: &Game, look: &Look) -> El {
        let h = look.size;
        let status = match game.state {
            State::Before => self.starts(game, look.words),
            _ => game.detail.clone(),
        };
        let status = self.text(&status, h * 0.23, look).align(Align::End);
        let status = if game.state == State::On {
            status.color(Color::srgb_u8(0x4a, 0xde, 0x80))
        } else {
            status
        };
        let league = self.league.then(|| {
            self.text(&game.league.to_uppercase(), h * 0.18, look)
                .align(Align::End)
                .opacity(0.5)
        });
        let sides = game.sides.iter().map(|side| self.side(game, side, look));
        row()
            .items_center()
            .gap(h * 0.25)
            .child(col().grow(1.0).min_w(0.0).gap(h * 0.08).children(sides))
            .child(
                col()
                    .w(h * 1.9)
                    .gap(h * 0.06)
                    .child(status)
                    .children(league),
            )
    }

    fn starts(&self, game: &Game, words: &Words) -> String {
        let start = game.start.to_zoned_datetime(self.now.time_zone().clone());
        let day = day_name(start.date(), self.now.date(), words);
        if game.time_known {
            format!("{day} {}", words.time(self.time_format, &start))
        } else {
            day
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        let teams = "teams = ['nba/ny', 'ncaab/151']\n";
        assert_eq!(try_build(teams), None);
        let full = "keep = '6h'\nahead = '48h'\nlogos = false\nleague = false\nhours = 24";
        assert_eq!(try_build(&format!("{teams}{full}")), None);
        for (bad, says) in [
            ("teams = []", "empty"),
            ("teams = ['knicks']", "nba/ny"),
            ("teams = ['nba/']", "nba/ny"),
            ("teams = ['nba/../x']", "nba/ny"),
            ("teams = ['chess/ny']", "The leagues are: nfl"),
        ] {
            let error = try_build(bad).unwrap();
            assert!(error.contains(says), "{error}");
        }
        assert_eq!(try_build(&format!("{teams}names = false")), None);
        let neither = format!("{teams}names = false\nlogos = false");
        assert!(try_build(&neither).unwrap().contains("nothing to show"));
        assert!(
            try_build(&format!("{teams}keep = 'x'"))
                .unwrap()
                .contains("keep")
        );
    }
}
