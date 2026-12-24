//! `[system]`: how the Pi itself is doing.

mod reading;

use super::fetch::Fetch;
use super::{Kind, Look, Module, Poll, Update, Wake, color, settings, white};
use crate::words::{Words, fill};
use reading::{Part, Value, read};
use rune::{Color, El, TextStyle, col, el, row, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "system",
    private: &[],
    build,
};

const LOOK_AGAIN: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    show: Vec<Part>,
    units: Units,
    color: String,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Units {
    Imperial,
    Metric,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show: vec![Part::Temperature, Part::Memory, Part::Disk, Part::Uptime],
            units: Units::Imperial,
            color: white(),
        }
    }
}

struct System {
    parts: Vec<Part>,
    units: Units,
    color: Color,
    /// A value for each part, where there is one.
    fetch: Option<Fetch<Vec<Option<Value>>>>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if s.show.is_empty() {
        return Err("show is empty".into());
    }
    Ok(Box::new(System {
        parts: s.show,
        units: s.units,
        color: color(&s.color)?,
        fetch: None,
    }))
}

fn label(part: Part, words: &Words) -> &'static str {
    match part {
        Part::Temperature => words.temperature,
        Part::Memory => words.memory,
        Part::Disk => words.disk,
        Part::Uptime => words.uptime,
        Part::Address => words.address,
    }
}

fn say(value: &Value, units: Units, words: &Words) -> String {
    match value {
        Value::Celsius(degrees) if units == Units::Imperial => {
            format!("{:.0} °F", degrees * 1.8 + 32.0)
        }
        Value::Celsius(degrees) => format!("{degrees:.0} °C"),
        Value::Percent(percent) => format!("{percent}%"),
        Value::Free(bytes) => {
            let megabytes = bytes / 1_000_000;
            let space = match megabytes {
                ..1_000 => format!("{megabytes} MB"),
                _ => format!("{} GB", megabytes / 1_000),
            };
            fill(words.free, &space)
        }
        Value::Minutes(minutes @ ..60) => words.minutes.of(*minutes),
        Value::Minutes(minutes @ ..1_440) => words.hours.of(minutes / 60),
        Value::Minutes(minutes) => words.days.of(minutes / 1_440),
        Value::Address(address) => address.to_string(),
    }
}

impl Module for System {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let parts = self.parts.clone();
            let look = move |_: &dyn Fn(_)| Ok(parts.iter().map(|part| read(*part)).collect());
            Fetch::start(cx.name, cx.waker, LOOK_AGAIN, look)
        });
        Update {
            changed: fetch.listen(),
            wake: Wake::Never,
        }
    }

    fn view(&self, look: &Look) -> El {
        let h = look.size;
        let Some(values) = self.fetch.as_ref().and_then(|fetch| fetch.value.as_ref()) else {
            return el();
        };
        let line = |what: &str| {
            text(what)
                .font(TextStyle::new(h, 500.0).family(look.font))
                .color(self.color)
                .truncate()
        };
        let width = look.width.unwrap_or(h * 16.0);
        let rows = self.parts.iter().zip(values).map(|(part, value)| {
            let value = match value {
                Some(value) => line(&say(value, self.units, look.words)),
                None => line("–").opacity(0.4),
            };
            row()
                .items_center()
                .gap(h * 0.6)
                .child(
                    line(label(*part, look.words))
                        .opacity(0.6)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(value.max_w(width * 0.7))
        });
        col().w(width).gap(h * 0.55).children(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::EN;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        assert_eq!(try_build(""), None);
        let all = "show = ['address', 'uptime', 'disk', 'memory', 'temperature']\nunits = 'metric'";
        assert_eq!(try_build(all), None);
        for (bad, says) in [
            ("show = []", "empty"),
            ("show = ['cpu']", "temperature"),
            ("units = 'kelvin'", "metric"),
        ] {
            assert!(try_build(bad).unwrap().contains(says));
        }
    }

    #[test]
    fn values_are_short() {
        let say = |value| say(&value, Units::Metric, &EN);
        assert_eq!(say(Value::Celsius(51.6)), "52 °C");
        let warm = super::say(&Value::Celsius(51.6), Units::Imperial, &EN);
        assert_eq!(warm, "125 °F");
        assert_eq!(say(Value::Percent(31)), "31%");
        assert_eq!(say(Value::Free(850_400_000)), "850 MB free");
        assert_eq!(say(Value::Free(112_900_000_000)), "112 GB free");
        assert_eq!(say(Value::Minutes(0)), "0 minutes");
        assert_eq!(say(Value::Minutes(61)), "1 hour");
        assert_eq!(say(Value::Minutes(2 * 1_440)), "2 days");
    }
}
