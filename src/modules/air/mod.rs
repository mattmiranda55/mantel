//! `[air]`: the air quality now.

mod open_meteo;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, color, problem, settings, white, yes,
};
use crate::sun::Place;
use crate::words::Words;
use open_meteo::{Air, Source};
use rune::{Color, El, TextStyle, col, el, row, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "air",
    private: &["latitude", "longitude"],
    build,
};

/// There is a new value every hour.
const EVERY: Duration = Duration::from_secs(20 * 60);
const LASTS_MS: i64 = 3 * 3_600_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    scale: Scale,
    /// Says what the number means.
    #[serde(default = "yes")]
    words: bool,
    #[serde(default = "white")]
    color: String,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Scale {
    #[default]
    Us,
    Eu,
}

struct Quality {
    source: Option<Source>,
    fetch: Option<Fetch<Air>>,
    scale: Scale,
    words: bool,
    color: Color,
    /// Whether what arrived last is too old to show.
    is_old: bool,
}

impl Scale {
    /// The highest number of each level but the last, which has no end.
    fn limits(self) -> [f64; 5] {
        match self {
            Self::Us => [50.0, 100.0, 150.0, 200.0, 300.0],
            Self::Eu => [20.0, 40.0, 60.0, 80.0, 100.0],
        }
    }

    fn level(self, index: f64) -> usize {
        let limits = self.limits();
        limits.iter().filter(|limit| index > **limit).count()
    }

    fn word(self, level: usize, words: &Words) -> &'static str {
        match self {
            Self::Us => words.air_us[level],
            Self::Eu => words.air_eu[level],
        }
    }

    /// Like the official colors, but light enough to read on black.
    fn color(self, level: usize) -> Color {
        let colors = match self {
            Self::Us => [0x4ade80, 0xffd84d, 0xff9f43, 0xff6b6b, 0xc084fc, 0xe0567f],
            Self::Eu => [0x5eead4, 0x4ade80, 0xffd84d, 0xff6b6b, 0xe0567f, 0xc084fc],
        };
        Color::srgb(colors[level])
    }
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    Place::new(s.latitude, s.longitude)?;
    let index = match s.scale {
        Scale::Us => "us_aqi",
        Scale::Eu => "european_aqi",
    };
    Ok(Box::new(Quality {
        source: Some(Source::new(s.latitude, s.longitude, index)),
        fetch: None,
        scale: s.scale,
        words: s.words,
        color: color(&s.color)?,
        is_old: false,
    }))
}

impl Module for Quality {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let source = self.source.take().expect("this only starts once");
            Fetch::start(cx.name, cx.waker, EVERY, move |_| source.fetch())
        });
        let heard = fetch.listen();
        let now = cx.now.timestamp().as_millisecond();
        let ends = fetch.value.as_ref();
        let ends = ends.map(|air| air.at.as_millisecond() + LASTS_MS + OFFSET_MS);
        let is_old = ends.is_some_and(|ends| ends <= now);
        let changed = heard || is_old != self.is_old;
        self.is_old = is_old;
        Update {
            changed,
            wake: ends.filter(|_| !is_old).map_or(Wake::Never, Wake::At),
        }
    }

    fn view(&self, look: &Look) -> El {
        let Some(fetch) = &self.fetch else {
            return el();
        };
        let Some(air) = fetch.value.as_ref().filter(|_| !self.is_old) else {
            let why = fetch.problem.as_ref();
            return el().children(why.map(|why| problem(look.name, why, look)));
        };
        let write = |what: String, size: f32, weight: f32| {
            text(what)
                .font(TextStyle::new(size, weight).family(look.font))
                .color(self.color)
        };
        let h = look.size;
        let index = air.index.round();
        let level = self.scale.level(index);
        let word = || {
            let word = write(self.scale.word(level, look.words).into(), h * 0.6, 500.0)
                .color(self.scale.color(level));
            match look.width {
                Some(_) => word.wrap().grow(1.0).min_w(0.0),
                None => word,
            }
        };
        let line = row()
            .items_center()
            .gap(h * 0.3)
            .child(write(index.to_string(), h, 600.0))
            .children(self.words.then(word));
        // Open-Meteo and Copernicus both ask for this.
        let credit = write("Open-Meteo.com, CAMS".into(), h * 0.24, 500.0).align(look.align);
        let all = col().child(line).child(credit.opacity(0.5));
        match look.width {
            Some(width) => all.w(width),
            None => all,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::EN;

    #[test]
    fn numbers_have_the_official_words() {
        let us = |index| Scale::Us.word(Scale::Us.level(index), &EN);
        assert_eq!([us(0.0), us(50.0), us(51.0)], ["Good", "Good", "Moderate"]);
        assert_eq!(us(150.0), "Unhealthy for sensitive groups");
        assert_eq!([us(301.0), us(900.0)], ["Hazardous", "Hazardous"]);
        let eu = |index| Scale::Eu.word(Scale::Eu.level(index), &EN);
        assert_eq!([eu(20.0), eu(21.0), eu(41.0)], ["Good", "Fair", "Moderate"]);
        assert_eq!([eu(100.0), eu(101.0)], ["Very poor", "Extremely poor"]);
    }

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        let here = "latitude = 48.8584\nlongitude = 2.2945\n";
        assert_eq!(try_build(here), None);
        let full = format!("{here}scale = 'eu'\nwords = false\ncolor = '#abc'");
        assert_eq!(try_build(&full), None);
        let bad = format!("{here}scale = 'uk'");
        assert!(try_build(&bad).unwrap().contains("uk"));
        let bad = "latitude = 48.8584\nlongitude = 222.0";
        assert!(try_build(bad).unwrap().contains("-180 to 180"));
    }
}
