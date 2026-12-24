//! `[date]`: the date, or anything else a time format can say.

use super::{
    Kind, Look, Module, Poll, Update, Wake, color, settings, shadowed, time_in, time_zone,
};
use crate::words::EN;
use jiff::ZonedDateTime;
use jiff::fmt::strtime;
use jiff::tz::TimeZone;
use rune::{Color, El, TextStyle, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "date",
    private: &[],
    build,
};

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    /// What to show, in strftime's codes. Without it, the language's usual date.
    format: Option<String>,
    /// Another time zone than this machine's, like "Europe/Paris".
    timezone: Option<String>,
    color: String,
    /// For text over pictures.
    shadow: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            format: None,
            timezone: None,
            color: "#999999".into(),
            shadow: false,
        }
    }
}

struct Date {
    format: Option<String>,
    zone: Option<TimeZone>,
    color: Color,
    shadow: bool,
    /// How often the text can change, in milliseconds.
    step: i64,
    shown: String,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let (format, color) = (s.format, color(&s.color)?);
    let show = |at: &ZonedDateTime| {
        let format = format.as_deref().unwrap_or(EN.date);
        strtime::format(format, at).map_err(|e| format!("format {format:?} does not work: {e}"))
    };
    let minute = ZonedDateTime::default();
    let second_later = &minute + Duration::from_secs(1);
    let step = if show(&minute)? == show(&second_later)? {
        60_000
    } else {
        1_000
    };
    Ok(Box::new(Date {
        format,
        zone: time_zone(s.timezone.as_deref())?,
        color,
        shadow: s.shadow,
        step,
        shown: String::new(),
    }))
}

impl Module for Date {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let format = self.format.as_deref().unwrap_or(cx.words.date);
        let shown = cx.words.time(format, &time_in(&self.zone, cx.now));
        let changed = shown != self.shown;
        self.shown = shown;
        let ms = cx.now.timestamp().as_millisecond();
        Update {
            changed,
            wake: Wake::At((ms.div_euclid(self.step) + 1) * self.step),
        }
    }

    fn view(&self, look: &Look) -> El {
        let date = text(self.shown.as_str())
            .font(TextStyle::new(look.size, 500.0).family(look.font))
            .color(self.color);
        if self.shadow {
            shadowed(date, look.size)
        } else {
            date
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        assert_eq!(try_build(""), None);
        assert_eq!(try_build("format = '%H:%M:%S'\ncolor = '#fff'"), None);
        assert!(try_build("format = '%!'").unwrap().contains("format"));
        assert!(try_build("color = 'reddish'").unwrap().contains("reddish"));
        assert!(try_build("colour = '#fff'").unwrap().contains("colour"));
    }
}
