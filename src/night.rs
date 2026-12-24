//! How bright the screen is, by the time of day.

use crate::config::Night;
use crate::modules::{OFFSET_MS, calm};
use jiff::ZonedDateTime;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Light {
    #[default]
    On,
    /// With this much black over it, from 0 to 1.
    Dim(f32),
    Off,
}

#[derive(Default)]
pub struct Watch {
    night: Option<Night>,
    pub light: Light,
    /// In Unix milliseconds.
    pub changes_at: Option<i64>,
}

impl Watch {
    /// Takes over the night of a new config.
    pub fn load(&mut self, night: Option<Night>, now: &ZonedDateTime) {
        self.night = night;
        self.look(now);
    }

    /// Looks at the clock if it is time. Returns whether the light changed.
    pub fn look_if_due(&mut self, now: &ZonedDateTime) -> bool {
        let now_ms = now.timestamp().as_millisecond();
        self.changes_at.is_some_and(|at| at <= now_ms) && self.look(now)
    }

    fn look(&mut self, now: &ZonedDateTime) -> bool {
        let light = match self.night {
            Some(night) if night.hours.contains(now) => night.light,
            _ => Light::On,
        };
        let next = self.night.map(|night| night.hours.next_change(now));
        self.changes_at = next.map(|at| calm(at.as_millisecond() + OFFSET_MS));
        std::mem::replace(&mut self.light, light) != light
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hours::Hours;

    #[test]
    fn it_is_dark_from_two_seconds_past_the_start() {
        let at = |time: &str| -> ZonedDateTime {
            let time = format!("2026-12-{time}[America/New_York]");
            time.parse().unwrap()
        };
        let night = Night {
            hours: Hours::new("23:00", "07:00").unwrap(),
            light: Light::Off,
        };
        let mut watch = Watch::default();
        watch.load(Some(night), &at("24T22:00:00"));
        assert_eq!(watch.light, Light::On);
        assert!(!watch.look_if_due(&at("24T23:00:01")));
        assert!(watch.look_if_due(&at("24T23:00:02")));
        assert_eq!(watch.light, Light::Off);
        let morning = at("25T07:00:02").timestamp().as_millisecond();
        assert_eq!(watch.changes_at, Some(morning));
        assert!(watch.look_if_due(&at("25T07:00:02")));
        assert_eq!(watch.light, Light::On);

        // The sun sets at any second.
        let place = crate::sun::Place::new(38.8895, -77.0353).unwrap();
        let hours = Hours::with_sun("sunset", "sunrise", place).unwrap();
        let light = Light::Off;
        for day in 10..31 {
            watch.load(
                Some(Night { hours, light }),
                &at(&format!("{day}T12:00:00")),
            );
            let into = watch.changes_at.unwrap() % 60_000;
            assert!((OFFSET_MS..59_500).contains(&into), "{into}");
        }

        // A start in the middle of the night, then a config without one.
        watch.load(Some(night), &at("25T03:00:00"));
        assert_eq!(watch.light, Light::Off);
        watch.load(None, &at("25T03:00:00"));
        assert_eq!((watch.light, watch.changes_at), (Light::On, None));
    }
}
