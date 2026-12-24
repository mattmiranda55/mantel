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
    by_clock: Light,
    /// Whether somebody turned the screen on or off. It counts until the night next starts or ends.
    pub by_hand: Option<bool>,
    /// Until when a touch keeps the screen on, in Unix milliseconds.
    woken_until: Option<i64>,
    /// In Unix milliseconds.
    changes_at: Option<i64>,
}

/// How long a touch keeps the screen on.
const AWAKE_MS: i64 = 60_000;

impl Watch {
    /// Takes over the night of a new config.
    pub fn load(&mut self, night: Option<Night>, now: &ZonedDateTime) {
        self.night = night;
        self.look(now);
    }

    /// Looks at the clock again, because the time jumped.
    pub fn look_again(&mut self, now: &ZonedDateTime) {
        self.changes_at = Some(i64::MIN);
        self.woken_until = None;
        self.look_if_due(now);
    }

    /// Turns the screen on for a minute, because somebody touched it.
    pub fn wake(&mut self, now: &ZonedDateTime) {
        self.woken_until = Some(calm(now.timestamp().as_millisecond() + AWAKE_MS));
    }

    /// Keeps the screen on for longer if a touch turned it on, because somebody is using it.
    pub fn stay_awake(&mut self, now: &ZonedDateTime) {
        if self.woken_until.is_some() {
            self.wake(now);
        }
    }

    /// Turns the screen on or off, or leaves it to the clock.
    pub fn switch(&mut self, on: Option<bool>) {
        self.by_hand = on;
        self.woken_until = None;
    }

    /// When to look at the clock next, in Unix milliseconds.
    pub fn next_look(&self) -> Option<i64> {
        self.changes_at.into_iter().chain(self.woken_until).min()
    }

    pub fn light(&self) -> Light {
        if self.woken_until.is_some() {
            return Light::On;
        }
        match self.by_hand {
            Some(true) => Light::On,
            Some(false) => Light::Off,
            None => self.by_clock,
        }
    }

    /// Looks at the clock if it is time.
    pub fn look_if_due(&mut self, now: &ZonedDateTime) {
        let now_ms = now.timestamp().as_millisecond();
        let before = self.by_clock;
        self.woken_until.take_if(|until| *until <= now_ms);
        if self.changes_at.is_some_and(|at| at <= now_ms) {
            self.look(now);
        }
        if self.by_clock != before {
            self.by_hand = None;
        }
    }

    fn look(&mut self, now: &ZonedDateTime) {
        self.by_clock = match self.night {
            Some(night) if night.hours.contains(now) => night.light,
            _ => Light::On,
        };
        let next = self.night.map(|night| night.hours.next_change(now));
        self.changes_at = next.map(|at| calm(at.as_millisecond() + OFFSET_MS));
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
        assert_eq!(watch.light(), Light::On);
        watch.look_if_due(&at("24T23:00:01"));
        assert_eq!(watch.light(), Light::On);
        watch.look_if_due(&at("24T23:00:02"));
        assert_eq!(watch.light(), Light::Off);
        let morning = at("25T07:00:02").timestamp().as_millisecond();
        assert_eq!(watch.changes_at, Some(morning));
        watch.look_if_due(&at("25T07:00:02"));
        assert_eq!(watch.light(), Light::On);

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
        assert_eq!(watch.light(), Light::Off);
        watch.load(None, &at("25T03:00:00"));
        assert_eq!((watch.light(), watch.changes_at), (Light::On, None));
    }

    #[test]
    fn a_touch_wakes_it_for_a_minute() {
        let at = |time: &str| -> ZonedDateTime {
            let time = format!("2026-12-25T{time}[America/New_York]");
            time.parse().unwrap()
        };
        let ms = |time: &str| Some(at(time).timestamp().as_millisecond());
        let night = Night {
            hours: Hours::new("23:00", "07:00").unwrap(),
            light: Light::Off,
        };
        let mut watch = Watch::default();
        watch.load(Some(night), &at("03:00:00"));
        assert_eq!(watch.next_look(), ms("07:00:02"));
        watch.wake(&at("03:00:10"));
        assert_eq!(watch.light(), Light::On);
        assert_eq!(watch.next_look(), ms("03:01:10"));
        // Another touch starts the minute again, and it never ends as the clock flips.
        watch.wake(&at("03:00:59.8"));
        assert_eq!(watch.next_look(), ms("03:02:02"));
        watch.look_if_due(&at("03:02:01"));
        assert_eq!(watch.light(), Light::On);
        watch.look_if_due(&at("03:02:02"));
        assert_eq!(watch.light(), Light::Off);
        assert_eq!(watch.next_look(), ms("07:00:02"));

        // An order counts right away.
        watch.wake(&at("04:00:00"));
        watch.switch(Some(false));
        assert_eq!(watch.light(), Light::Off);
        watch.wake(&at("04:00:00"));
        assert_eq!(watch.light(), Light::On);
        watch.look_again(&at("01:00:00"));
        assert_eq!(watch.light(), Light::Off);
    }

    #[test]
    fn a_hand_wins_until_the_night_starts_or_ends() {
        let at = |time: &str| -> ZonedDateTime {
            let time = format!("2026-12-{time}[America/New_York]");
            time.parse().unwrap()
        };
        let night = Night {
            hours: Hours::new("23:00", "07:00").unwrap(),
            light: Light::Dim(0.7),
        };
        let mut watch = Watch::default();
        watch.load(Some(night), &at("24T22:00:00"));
        watch.by_hand = Some(false);
        watch.look_if_due(&at("24T22:30:00"));
        assert_eq!(watch.light(), Light::Off);
        // A new config is no reason to turn it on.
        watch.load(Some(night), &at("24T22:31:00"));
        assert_eq!(watch.light(), Light::Off);
        watch.look_if_due(&at("24T23:00:02"));
        assert_eq!(watch.light(), Light::Dim(0.7));
        watch.by_hand = Some(true);
        watch.look_if_due(&at("25T03:00:00"));
        assert_eq!(watch.light(), Light::On);
        watch.by_hand = None;
        assert_eq!(watch.light(), Light::Dim(0.7));
        watch.by_hand = Some(false);
        watch.look_if_due(&at("25T07:00:02"));
        assert_eq!(watch.light(), Light::On);
        // Without a night, it stays.
        watch.load(None, &at("25T08:00:00"));
        watch.by_hand = Some(false);
        watch.look_if_due(&at("28T08:00:00"));
        assert_eq!(watch.light(), Light::Off);
    }
}
