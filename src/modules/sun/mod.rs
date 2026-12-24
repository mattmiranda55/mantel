//! `[sun]`: sunrise, sunset and the moon.

mod moon;

use super::drawing::Drawing;
use super::{
    Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, clock_format, color, next_midnight,
    settings, time_in, time_zone, twelve, white, yes,
};
use crate::sun::{self, Day, Place};
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use rune::{Align, Color, El, TextStyle, col, row, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "sun",
    private: &["latitude", "longitude", "timezone"],
    build,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    latitude: f64,
    longitude: f64,
    #[serde(default = "twelve")]
    hours: u8,
    /// Another time zone than this machine's, like "Europe/Paris".
    timezone: Option<String>,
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
    zone: Option<TimeZone>,
    show_sun: bool,
    show_moon: bool,
    color: Color,
    shown: Option<Shown>,
}

/// Everything about one date.
struct Shown {
    now: ZonedDateTime,
    sun: Day,
    /// From 0 for new.
    phase: usize,
    moon: Drawing,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if !s.sun && !s.moon {
        return Err("there is nothing to show with sun and moon off".into());
    }
    Ok(Box::new(Sun {
        place: Place::new(s.latitude, s.longitude)?,
        format: clock_format(s.hours)?,
        zone: time_zone(s.timezone.as_deref())?,
        show_sun: s.sun,
        show_moon: s.moon,
        color: color(&s.color)?,
        shown: None,
    }))
}

impl Shown {
    fn on(now: ZonedDateTime, place: Place, cx: &Poll) -> Result<Self, jiff::Error> {
        let (date, zone) = (now.date(), now.time_zone());
        let noon = date.at(12, 0, 0, 0).to_zoned_datetime(zone.clone())?;
        let angle = sun::moon(noon.timestamp());
        Ok(Self {
            sun: sun::day(place, date, zone)?,
            phase: sun::moon_phase(date, zone)?,
            moon: Drawing::new(
                moon::svg(angle, place.latitude < 0.0).into_bytes(),
                cx.waker,
            ),
            now,
        })
    }
}

impl Module for Sun {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        // The date changes once the clock has flipped.
        let flipped = time_in(&self.zone, cx.now) - Duration::from_millis(OFFSET_MS as u64);
        let midnight = next_midnight(&flipped).timestamp();
        let old = self.shown.as_ref().map(|shown| &shown.now);
        // The time zone can change as well.
        let changed = old.is_none_or(|old| {
            old.date() != flipped.date() || old.time_zone() != flipped.time_zone()
        });
        if changed {
            self.shown = Some(Shown::on(flipped, self.place, cx).expect("the date has a next one"));
        }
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
                .child(shown.moon.view([side, side], look.scale))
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
