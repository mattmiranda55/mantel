//! `[text]`: a text of your own, or several that take turns.

use super::{
    Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, color, every_ms, next_change, settings,
    shadowed, white,
};
use jiff::Timestamp;
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use rune::{Color, El, TextStyle, text};
use serde::Deserialize;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "text",
    private: &["text", "texts"],
    build,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    text: Option<String>,
    texts: Option<Vec<String>>,
    /// How long each of the texts stays.
    every: Option<String>,
    #[serde(default = "white")]
    color: String,
    /// How bold it is.
    #[serde(default = "medium")]
    weight: u16,
    /// For text over pictures.
    #[serde(default)]
    shadow: bool,
}

fn medium() -> u16 {
    500
}

struct Texts {
    texts: Vec<String>,
    every_ms: i64,
    color: Color,
    weight: f32,
    shadow: bool,
    shown: Option<usize>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let texts = match (s.text, s.texts) {
        (Some(_), None) if s.every.is_some() => return Err("every needs texts".into()),
        (Some(text), None) => vec![text],
        (None, Some(texts)) => texts,
        _ => return Err("needs either text or texts".into()),
    };
    if texts.is_empty() || texts.iter().any(|text| text.trim().is_empty()) {
        return Err("text or texts has an empty one".into());
    }
    if !(100..=900).contains(&s.weight) {
        return Err(format!("weight is {}, but goes from 100 to 900", s.weight));
    }
    Ok(Box::new(Texts {
        texts: texts.iter().map(|text| text.trim_end().into()).collect(),
        every_ms: every_ms(s.every.as_deref().unwrap_or("1h"))?,
        color: color(&s.color)?,
        weight: s.weight.into(),
        shadow: s.shadow,
        shown: None,
    }))
}

/// Which text is on at a time, and when the next one comes in Unix milliseconds. It goes by local time, so
/// that "24h" changes at midnight, and a restart shows the same text again.
fn turn(count: usize, every_ms: i64, now: &ZonedDateTime) -> (usize, i64) {
    let ahead = i64::from(now.offset().seconds()) * 1_000;
    let local = now.timestamp().as_millisecond() + ahead;
    let turns = (local - OFFSET_MS).div_euclid(every_ms);
    let index = turns.rem_euclid(count as i64) as usize;
    let next = next_change(local, every_ms);
    // The clocks can change before then.
    let civil = Timestamp::from_millisecond(next).expect("it is within a year");
    let civil = TimeZone::UTC.to_datetime(civil);
    let at = now
        .time_zone()
        .to_timestamp(civil)
        .expect("it is within a year");
    let at = at.as_millisecond();
    (index, if at > local - ahead { at } else { next - ahead })
}

impl Module for Texts {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let (index, next) = turn(self.texts.len(), self.every_ms, cx.now);
        Update {
            changed: self.shown.replace(index) != Some(index),
            wake: if self.texts.len() > 1 {
                Wake::At(next)
            } else {
                Wake::Never
            },
        }
    }

    fn view(&self, look: &Look) -> El {
        let shown = &self.texts[self.shown.unwrap_or(0)];
        let line = text(shown.as_str())
            .font(TextStyle::new(look.size, self.weight).family(look.font))
            .color(self.color)
            .align(look.align)
            .wrap_anywhere();
        let line = match look.width {
            Some(width) => line.w(width),
            None => line.max_w(look.screen_w),
        };
        if self.shadow {
            shadowed(line, look.size)
        } else {
            line
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        assert_eq!(try_build("text = 'Hi'\nweight = 900\nshadow = true"), None);
        assert_eq!(try_build("texts = ['Hi', 'Ho']\nevery = '24h'"), None);
        for (bad, says) in [
            ("", "either"),
            ("text = 'Hi'\ntexts = ['Ho']", "either"),
            ("text = 'Hi'\nevery = '1h'", "needs texts"),
            ("text = ' \n'", "empty"),
            ("texts = []", "empty"),
            ("texts = ['Hi', '']", "empty"),
            ("texts = ['Hi']\nevery = 'often'", "every"),
            ("text = 'Hi'\nweight = 50", "weight"),
        ] {
            let error = try_build(&bad.replace(" \n'", " '")).unwrap();
            assert!(error.contains(says), "{bad}: {error}");
        }
    }

    #[test]
    fn texts_take_turns_by_local_time() {
        let day = 24 * 3_600_000;
        let show = |count, every_ms, now: &str| {
            let now: ZonedDateTime = format!("{now}[America/New_York]").parse().unwrap();
            let (index, next) = turn(count, every_ms, &now);
            let next = jiff::Timestamp::from_millisecond(next).unwrap();
            let next = next.to_zoned_datetime(now.time_zone().clone());
            (index, next.strftime("%d %H:%M:%S").to_string())
        };
        let (first, next) = show(3, day, "2026-12-24T00:00:02");
        assert_eq!(next, "25 00:00:02");
        assert_eq!(show(3, day, "2026-12-25T00:00:01"), (first, next));
        let (second, _) = show(3, day, "2026-12-25T00:00:02");
        assert_eq!(second, (first + 1) % 3);
        // The clocks go forward on March 14.
        assert_eq!(show(3, day, "2027-03-14T12:00:00").1, "15 00:00:02");
        assert_eq!(show(3, day, "2027-03-14T00:00:02").1, "15 00:00:02");
        assert_eq!(show(2, 1_800_000, "2027-03-14T01:40:00").1, "14 03:00:02");
        // And back on November 7, so 1:30 comes twice.
        assert_eq!(show(3, day, "2027-11-07T00:00:02").1, "08 00:00:02");
        assert_eq!(
            show(2, 1_800_000, "2027-11-07T01:10:00-05:00").1,
            "07 01:30:02"
        );
        assert_eq!(show(2, 1_800_000, "2026-12-24T09:10:00").1, "24 09:30:02");
        assert_eq!(show(1, 1_800_000, "2026-12-24T09:10:00").0, 0);
    }
}
