//! `[clock]`: the time, as plain text.

use super::{
    Kind, Look, Module, Poll, Update, Wake, color, half_day, settings, shadowed, time_in, time_zone,
};
use jiff::tz::TimeZone;
use rune::{Color, El, TextStyle, row, text};
use serde::Deserialize;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "clock",
    private: &[],
    build,
};

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    /// 12 or 24.
    hours: u8,
    /// Only shows with 12 hours.
    ampm: bool,
    seconds: bool,
    /// Another time zone than this machine's, like "Europe/Paris".
    timezone: Option<String>,
    color: String,
    /// For text over pictures.
    shadow: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hours: 12,
            ampm: false,
            seconds: false,
            timezone: None,
            color: "#ffffff".into(),
            shadow: false,
        }
    }
}

struct Clock {
    format: &'static str,
    ampm: bool,
    zone: Option<TimeZone>,
    color: Color,
    shadow: bool,
    /// How often it changes, in milliseconds.
    step: i64,
    shown: String,
    /// AM or PM, if it shows.
    half: Option<&'static str>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let format = match (s.hours, s.seconds) {
        (12, false) => "%-I:%M",
        (12, true) => "%-I:%M:%S",
        (24, false) => "%H:%M",
        (24, true) => "%H:%M:%S",
        _ => return Err(format!("hours is {}, but can only be 12 or 24", s.hours)),
    };
    Ok(Box::new(Clock {
        format,
        ampm: s.ampm && s.hours == 12,
        zone: time_zone(s.timezone.as_deref())?,
        color: color(&s.color)?,
        shadow: s.shadow,
        step: if s.seconds { 1_000 } else { 60_000 },
        shown: String::new(),
        half: None,
    }))
}

impl Module for Clock {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let at = time_in(&self.zone, cx.now);
        let shown = at.strftime(self.format).to_string();
        let half = self.ampm.then(|| cx.words.half_day(at.hour()));
        let changed = shown != self.shown || half != self.half;
        self.shown = shown;
        self.half = half;
        let ms = cx.now.timestamp().as_millisecond();
        Update {
            changed,
            wake: Wake::At((ms.div_euclid(self.step) + 1) * self.step),
        }
    }

    fn view(&self, look: &Look) -> El {
        // Digits of one width keep the time from moving sideways.
        let style = TextStyle::new(look.size, 600.0)
            .features("'tnum' 1")
            .family(look.font);
        let time = text(self.shown.as_str()).font(style).color(self.color);
        let finish = |text: El| match self.shadow {
            true => shadowed(text, look.size),
            false => text,
        };
        let Some(half) = self.half else {
            return finish(time);
        };
        let style = TextStyle::new(look.size * 0.36, 600.0).family(look.font);
        row()
            .items_baseline()
            .gap(look.size * 0.12)
            .child(finish(time))
            .child(finish(half_day(half, style, self.color, look.words)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        assert_eq!(try_build(""), None);
        assert_eq!(
            try_build("hours = 24\nseconds = true\ncolor = '#fff'"),
            None
        );
        assert!(try_build("hours = 13").unwrap().contains("13"));
        assert_eq!(try_build("ampm = true"), None);
        assert!(try_build("color = 'blue'").unwrap().contains("blue"));
        assert_eq!(try_build("timezone = 'Asia/Tokyo'"), None);
        assert!(
            try_build("timezone = 'Tokio'")
                .unwrap()
                .contains("Europe/Paris")
        );
        assert!(try_build("hour = 24").unwrap().contains("hour"));
    }
}
