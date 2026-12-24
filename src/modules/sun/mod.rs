//! `[sun]`: sunrise, sunset and the moon.

mod moon;

use super::{
    Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, clock_format, color, next_midnight,
    settings, twelve, white, yes,
};
use crate::sun::{self, Day, Place};
use jiff::ZonedDateTime;
use jiff::civil::Date;
use moon::Moon;
use rune::{Align, Color, El, TextStyle, col, row, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "sun",
    private: &["latitude", "longitude"],
    build,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    latitude: f64,
    longitude: f64,
    #[serde(default = "twelve")]
    hours: u8,
    /// Shows when the sun rises and sets.
    #[serde(default = "yes")]
    sun: bool,
    /// Shows the moon and its phase.
    #[serde(default = "yes")]
    moon: bool,
    #[serde(default = "white")]
    color: String,
}

struct Sun {
    place: Place,
    format: &'static str,
    show_sun: bool,
    show_moon: bool,
    color: Color,
    shown: Option<Shown>,
}

/// Everything about one date.
struct Shown {
    date: Date,
    now: ZonedDateTime,
    sun: Day,
    /// From 0 for new.
    phase: usize,
    moon: Moon,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if !s.sun && !s.moon {
        return Err("there is nothing to show with sun and moon off".into());
    }
    Ok(Box::new(Sun {
        place: Place::new(s.latitude, s.longitude)?,
        format: clock_format(s.hours)?,
        show_sun: s.sun,
        show_moon: s.moon,
        color: color(&s.color)?,
        shown: None,
    }))
}

impl Shown {
    fn on(date: Date, place: Place, cx: &Poll) -> Result<Self, jiff::Error> {
        let zone = cx.now.time_zone();
        let noon = date.at(12, 0, 0, 0).to_zoned_datetime(zone.clone())?;
        let angle = sun::moon(noon.timestamp());
        Ok(Self {
            date,
            now: cx.now.clone(),
            sun: sun::day(place, date, zone)?,
            phase: sun::moon_phase(date, zone)?,
            moon: Moon::new(angle, place.latitude < 0.0, cx.waker),
        })
    }
}

impl Module for Sun {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        // The date changes once the clock has flipped.
        let flipped = cx.now - Duration::from_millis(OFFSET_MS as u64);
        let date = flipped.date();
        let old = self.shown.as_ref();
        // The time zone can change as well.
        let changed = old
            .is_none_or(|shown| shown.date != date || shown.now.time_zone() != cx.now.time_zone());
        if changed {
            self.shown = Some(Shown::on(date, self.place, cx).expect("the date has a next one"));
        }
        let midnight = next_midnight(&flipped).timestamp();
        Update {
            changed,
            wake: Wake::At(midnight.as_millisecond() + OFFSET_MS),
        }
    }

    fn view(&self, look: &Look) -> El {
        let h = look.size;
        let shown = self.shown.as_ref().expect("the first poll sets it");
        let write = |what: String| {
            text(what)
                .font(TextStyle::new(h, 500.0).family(look.font))
                .color(self.color)
        };
        let words = look.words;
        let sun = &shown.sun;
        let lines = [(words.sunrise, &sun.rises), (words.sunset, &sun.sets)];
        let mut lines: Vec<_> = lines
            .into_iter()
            .filter_map(|(name, at)| {
                let at = at.first()?.to_zoned_datetime(shown.now.time_zone().clone());
                let at = words.time(self.format, &at);
                let name = write(name.into()).truncate().min_w(0.0);
                let name = name.opacity(0.7).grow(1.0);
                let at = write(at).align(Align::End);
                Some(row().gap(h * 0.8).child(name).child(at))
            })
            .collect();
        if lines.is_empty() {
            let all_day = if sun.starts_up {
                words.sun_up
            } else {
                words.sun_down
            };
            lines.push(write(all_day.into()));
        }
        let moon = self.show_moon.then(|| {
            let side = h * 1.5;
            row()
                .items_center()
                .gap(h * 0.5)
                .child(shown.moon.view(side, look.scale))
                .child(write(words.moon[shown.phase].into()).truncate().min_w(0.0))
        });
        let all = col().gap(h * 0.35);
        let all = match look.width {
            Some(width) => all.w(width),
            None => all,
        };
        all.children(self.show_sun.then_some(lines).into_iter().flatten())
            .children(moon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |more: &str| {
            let section = format!("latitude = 38.8895\nlongitude = -77.0353\n{more}");
            build(section.parse().unwrap()).err()
        };
        assert_eq!(try_build(""), None);
        assert_eq!(try_build("hours = 24\nmoon = false\ncolor = '#abc'"), None);
        for (bad, says) in [
            ("sun = false\nmoon = false", "nothing to show"),
            ("hours = 13", "12 or 24"),
            ("stars = true", "stars"),
        ] {
            assert!(try_build(bad).unwrap().contains(says));
        }
        let nowhere = "latitude = 91\nlongitude = 0".parse().unwrap();
        assert!(build(nowhere).err().unwrap().contains("latitude"));
    }
}
