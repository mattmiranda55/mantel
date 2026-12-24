//! A part of the day, such as from 23:00 to 7:00, or from sunset to sunrise.

use crate::modules::next_midnight;
use crate::sun::{self, Place};
use jiff::civil::{Date, Time};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hours {
    from: Edge,
    to: Edge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edge {
    At(Time),
    Sunrise(Place),
    Sunset(Place),
}

pub fn time(key: &str, text: &str) -> Result<Time, String> {
    let two = |digits: &str| match digits.as_bytes() {
        [a, b] if a.is_ascii_digit() && b.is_ascii_digit() => digits.parse().ok(),
        _ => None,
    };
    text.split_once(':')
        .and_then(|(hour, minute)| Time::new(two(hour)?, two(minute)?, 0, 0).ok())
        .ok_or(format!(
            "{key} is {text:?}, but has to be a time from \"00:00\" to \"23:59\""
        ))
}

/// When a day's clock gets to a time. A time that is skipped as the clocks go forward counts from
/// there, and one that comes twice counts the first time.
pub fn reaches(date: Date, time: Time, zone: &TimeZone) -> Option<Timestamp> {
    let at = zone.to_ambiguous_timestamp(date.to_datetime(time));
    let skipped = matches!(at.offset(), AmbiguousOffset::Gap { .. });
    let at = at.compatible().ok()?;
    if skipped {
        // The time can be the moment of the jump itself.
        let jump = zone.preceding(at + 1.nanosecond()).next();
        jump.map(|jump| jump.timestamp())
    } else {
        Some(at)
    }
}

impl Edge {
    /// When it comes on the days around a time.
    fn around(self, now: &ZonedDateTime) -> Vec<Timestamp> {
        let (zone, today) = (now.time_zone(), now.date());
        let days = (-1..=1).filter_map(|days| today.checked_add(days.days()).ok());
        let place = match self {
            Self::At(time) => return days.filter_map(|day| reaches(day, time, zone)).collect(),
            Self::Sunrise(place) | Self::Sunset(place) => place,
        };
        let sun = |day| {
            let sun = sun::day(place, day, zone).ok()?;
            if !sun.rises.is_empty() || !sun.sets.is_empty() {
                return Some(match self {
                    Self::Sunrise(_) => sun.rises,
                    _ => sun.sets,
                });
            }
            // Near the poles the sun can stay down, as if it was only up for a moment at noon. In
            // summer it is only down for a moment at midnight.
            let hour = if sun.starts_up { 0 } else { 12 };
            let first = matches!(self, Self::Sunset(_)) == sun.starts_up;
            let at = reaches(day, Time::constant(hour, 0, 0, 0), zone)?;
            Some(vec![if first { at } else { at + 1.millisecond() }])
        };
        days.filter_map(sun).flatten().collect()
    }
}

/// When something is on screen. Always, unless it has hours or days.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Times {
    hours: Option<Hours>,
    /// Hours that go past midnight count for the day they start on.
    weekdays: Option<Vec<Weekday>>,
}

impl Times {
    pub fn new(
        from: Option<&str>,
        to: Option<&str>,
        weekdays: Option<Vec<Weekday>>,
    ) -> Result<Self, String> {
        let hours = match (from, to) {
            (None, None) => None,
            (Some(from), Some(to)) => Some(Hours::new(from, to)?),
            (Some(_), None) => return Err("from also needs to".into()),
            (None, Some(_)) => return Err("to also needs from".into()),
        };
        if weekdays.as_ref().is_some_and(Vec::is_empty) {
            return Err("weekdays is empty".into());
        }
        Ok(Self { hours, weekdays })
    }

    pub fn contains(&self, now: &ZonedDateTime) -> bool {
        let since = match self.hours {
            Some(hours) => hours.since(now),
            None => Some(now.timestamp()),
        };
        since.is_some_and(|since| {
            let day = since.to_zoned_datetime(now.time_zone().clone()).weekday();
            let days = self.weekdays.as_ref();
            days.is_none_or(|days| days.iter().any(|each| each.0 == day))
        })
    }

    /// When that can next change, if it ever does.
    pub fn next_change(&self, now: &ZonedDateTime) -> Option<Timestamp> {
        match self.hours {
            Some(hours) => Some(hours.next_change(now)),
            None => self
                .weekdays
                .as_ref()
                .map(|_| next_midnight(now).timestamp()),
        }
    }
}

/// A day of the week by its English name, such as "monday".
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(from = "DayName")]
pub struct Weekday(jiff::civil::Weekday);

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum DayName {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl From<DayName> for Weekday {
    fn from(name: DayName) -> Self {
        let from_monday = name as i8 + 1;
        Self(jiff::civil::Weekday::from_monday_one_offset(from_monday).expect("it is 1 to 7"))
    }
}

impl Hours {
    /// Hours by the clock alone.
    pub fn new(from: &str, to: &str) -> Result<Self, String> {
        Self::between(Edge::At(time("from", from)?), Edge::At(time("to", to)?))
    }

    /// Hours that can also start or end at "sunrise" or "sunset".
    pub fn with_sun(from: &str, to: &str, place: Place) -> Result<Self, String> {
        let edge = |key, text| match text {
            "sunrise" => Ok(Edge::Sunrise(place)),
            "sunset" => Ok(Edge::Sunset(place)),
            text => time(key, text).map(Edge::At),
        };
        Self::between(edge("from", from)?, edge("to", to)?)
    }

    fn between(from: Edge, to: Edge) -> Result<Self, String> {
        if from == to {
            return Err("from and to are the same".into());
        }
        Ok(Self { from, to })
    }

    /// Whether a time falls in them. `from` is in, `to` is not.
    pub fn contains(&self, now: &ZonedDateTime) -> bool {
        self.since(now).is_some()
    }

    /// When they started, if a time falls in them.
    fn since(&self, now: &ZonedDateTime) -> Option<Timestamp> {
        let at = now.timestamp();
        let last = |edge: Edge| edge.around(now).into_iter().filter(|e| *e <= at).max();
        // Hours that are skipped as the clocks go forward start and end at once, which counts as an end.
        last(self.from).filter(|from| Some(*from) > last(self.to))
    }

    /// When they next start or end.
    pub fn next_change(&self, now: &ZonedDateTime) -> Timestamp {
        let at = now.timestamp();
        let changes = [self.from, self.to].map(|edge| edge.around(now));
        let next = changes.into_iter().flatten().filter(|change| *change > at);
        next.min().expect("one of them comes by tomorrow")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> ZonedDateTime {
        format!("{time}[America/New_York]").parse().unwrap()
    }

    /// Whether a time is in the hours, and what the clock says at the next change.
    fn look(from: &str, to: &str, now: &str) -> (bool, String) {
        let (hours, now) = (Hours::new(from, to).unwrap(), at(now));
        let next = hours.next_change(&now);
        assert!(next > now.timestamp());
        let clock = next.to_zoned_datetime(now.time_zone().clone());
        let text = clock.strftime("%m-%d %H:%M %Z").to_string();
        assert_ne!(hours.contains(&clock), hours.contains(&now), "{text}");
        (hours.contains(&now), text)
    }

    #[test]
    fn hours_inside_a_day() {
        let look = |now| look("08:00", "17:30", now);
        assert_eq!(
            look("2026-12-24T07:59:59"),
            (false, "12-24 08:00 EST".into())
        );
        assert_eq!(
            look("2026-12-24T08:00:00"),
            (true, "12-24 17:30 EST".into())
        );
        assert_eq!(
            look("2026-12-24T17:29:59"),
            (true, "12-24 17:30 EST".into())
        );
        assert_eq!(
            look("2026-12-24T17:30:00"),
            (false, "12-25 08:00 EST".into())
        );
    }

    #[test]
    fn hours_across_midnight() {
        let look = |now| look("23:00", "07:00", now);
        assert_eq!(
            look("2026-12-24T06:59:59"),
            (true, "12-24 07:00 EST".into())
        );
        assert_eq!(
            look("2026-12-24T07:00:00"),
            (false, "12-24 23:00 EST".into())
        );
        assert_eq!(
            look("2026-12-24T23:00:00"),
            (true, "12-25 07:00 EST".into())
        );
        assert_eq!(
            look("2026-12-25T00:00:00"),
            (true, "12-25 07:00 EST".into())
        );
        let midnight = |now| super::tests::look("20:00", "00:00", now);
        assert_eq!(
            midnight("2026-12-24T23:59:59"),
            (true, "12-25 00:00 EST".into())
        );
        assert_eq!(
            midnight("2026-12-25T00:00:00"),
            (false, "12-25 20:00 EST".into())
        );
    }

    #[test]
    fn a_time_that_is_skipped_counts_from_the_jump() {
        // On March 14, 2027, 2:00 EST turns into 3:00 EDT.
        let before = "2027-03-14T01:59:59";
        let after = "2027-03-14T03:00:00";
        assert_eq!(
            look("02:30", "08:00", before),
            (false, "03-14 03:00 EDT".into())
        );
        assert_eq!(
            look("02:30", "08:00", after),
            (true, "03-14 08:00 EDT".into())
        );
        assert_eq!(
            look("22:00", "02:30", before),
            (true, "03-14 03:00 EDT".into())
        );
        // Hours that are all skipped have none that day.
        let hours = Hours::new("02:15", "02:45").unwrap();
        assert!(!hours.contains(&at(before)) && !hours.contains(&at(after)));
        let next = hours.next_change(&at(after));
        assert_eq!(next, at("2027-03-15T02:15:00").timestamp());
    }

    #[test]
    fn a_time_that_comes_twice_counts_once() {
        // On November 1, 2026, 2:00 EDT turns into 1:00 EST.
        assert_eq!(
            look("01:30", "03:00", "2026-11-01T01:29:59-04:00"),
            (false, "11-01 01:30 EDT".into())
        );
        for now in ["2026-11-01T01:30:00-04:00", "2026-11-01T01:10:00-05:00"] {
            assert_eq!(
                look("01:30", "03:00", now),
                (true, "11-01 03:00 EST".into())
            );
            assert_eq!(
                look("22:00", "01:30", now),
                (false, "11-01 22:00 EST".into())
            );
        }
        let long = Hours::new("23:00", "07:00").unwrap();
        let slept = long.next_change(&at("2026-10-31T23:00:00"));
        let slept = slept.duration_since(at("2026-10-31T23:00:00").timestamp());
        assert_eq!(slept.as_hours(), 9);
    }

    #[test]
    fn bad_times_are_refused() {
        for (from, to, says) in [
            ("8:00", "09:00", "from is \"8:00\""),
            ("08:00", "24:00", "to is \"24:00\""),
            ("08:60", "09:00", "08:60"),
            ("0800", "09:00", "0800"),
            ("+8:00", "09:00", "+8:00"),
            ("08:00", "08:00", "the same"),
        ] {
            let error = Hours::new(from, to).unwrap_err();
            assert!(error.contains(says), "{error}");
        }
    }

    #[test]
    fn a_time_can_be_the_one_that_the_clocks_skip() {
        // New York has no 2:00 on March 14, 2027.
        let look = |now| look("02:00", "08:00", now);
        assert_eq!(
            look("2027-03-14T01:59:59"),
            (false, "03-14 03:00 EDT".into())
        );
        assert_eq!(
            look("2027-03-14T03:00:00"),
            (true, "03-14 08:00 EDT".into())
        );
        let late = Hours::new("23:00", "02:00").unwrap();
        assert!(late.contains(&at("2027-03-14T01:59:59")));
        assert!(!late.contains(&at("2027-03-14T03:00:00")));
        // Santiago has no midnight on September 5, 2027.
        let night = Hours::new("00:00", "06:00").unwrap();
        let at = |time: &str| format!("{time}[America/Santiago]").parse().unwrap();
        assert!(!night.contains(&at("2027-09-04T23:59:59")));
        assert!(night.contains(&at("2027-09-05T01:00:00")));
        assert!(!night.contains(&at("2027-09-05T06:00:00")));
    }

    #[test]
    fn times_can_have_days() {
        #[derive(Deserialize)]
        struct Section {
            weekdays: Vec<Weekday>,
        }
        let times = |hours: Option<(&str, &str)>, days: &str| {
            let section: Section = toml::from_str(&format!("weekdays = {days}")).unwrap();
            let (from, to) = hours.unzip();
            Times::new(from, to, Some(section.weekdays)).unwrap()
        };
        // December 24, 2026 is a Thursday.
        let days = times(None, "['thursday', 'saturday']");
        let on = |times: &Times, now| times.contains(&at(now));
        assert!(on(&days, "2026-12-24T00:00:00") && on(&days, "2026-12-24T23:59:59"));
        assert!(!on(&days, "2026-12-25T00:00:00") && on(&days, "2026-12-26T12:00:00"));
        let next = days.next_change(&at("2026-12-24T09:00:00"));
        assert_eq!(next, Some(at("2026-12-25T00:00:00").timestamp()));

        let late = times(Some(("22:00", "02:00")), "['thursday']");
        assert!(on(&late, "2026-12-24T22:00:00") && on(&late, "2026-12-25T01:59:59"));
        assert!(!on(&late, "2026-12-24T01:00:00") && !on(&late, "2026-12-25T22:00:00"));
        assert!(!on(&late, "2026-12-24T12:00:00"));

        let always = Times::new(None, None, None).unwrap();
        assert!(on(&always, "2026-12-24T12:00:00"));
        assert_eq!(always.next_change(&at("2026-12-24T12:00:00")), None);
        assert!(Times::new(Some("08:00"), None, None).is_err());
        assert!(Times::new(None, None, Some(Vec::new())).is_err());
        assert!(toml::from_str::<Section>("weekdays = ['mon']").is_err());
    }

    fn dark(place: (f64, f64), zone: &str, now: &str) -> (bool, String) {
        let place = Place::new(place.0, place.1).unwrap();
        let hours = Hours::with_sun("sunset", "sunrise", place).unwrap();
        let now: ZonedDateTime = format!("{now}[{zone}]").parse().unwrap();
        let next = hours.next_change(&now);
        assert!(next > now.timestamp());
        let clock = next.to_zoned_datetime(now.time_zone().clone());
        (
            hours.contains(&now),
            clock.strftime("%m-%d %H:%M").to_string(),
        )
    }

    #[test]
    fn hours_from_sunset_to_sunrise() {
        let dark = |now| dark((38.8895, -77.0353), "America/New_York", now);
        assert_eq!(dark("2026-12-24T16:50:00"), (false, "12-24 16:51".into()));
        assert_eq!(dark("2026-12-24T16:52:00"), (true, "12-25 07:24".into()));
        assert_eq!(dark("2026-12-25T00:00:00"), (true, "12-25 07:24".into()));
        assert_eq!(dark("2026-12-25T07:26:00"), (false, "12-25 16:51".into()));
        // One of them can be a time.
        let place = Place::new(38.8895, -77.0353).unwrap();
        let hours = Hours::with_sun("sunset", "23:00", place).unwrap();
        assert!(hours.contains(&at("2026-12-24T22:59:59")));
        assert!(!hours.contains(&at("2026-12-24T23:00:00")));
        assert!(!hours.contains(&at("2026-12-24T12:00:00")));
        let error = Hours::new("sunset", "23:00").unwrap_err();
        assert!(error.contains("from is \"sunset\""), "{error}");
    }

    #[test]
    fn the_sun_can_set_twice_on_a_date() {
        let reykjavik = (64.1466, -21.9426);
        let place = Place::new(reykjavik.0, reykjavik.1).unwrap();
        let zone = TimeZone::get("Atlantic/Reykjavik").unwrap();
        let twice = (1..=31).map(|day| jiff::civil::date(2027, 7, day));
        let twice: Vec<_> = twice
            .chain((20..=30).map(|day| jiff::civil::date(2027, 6, day)))
            .filter(|date| sun::day(place, *date, &zone).unwrap().sets.len() > 1)
            .collect();
        assert_eq!(twice.len(), 1, "{twice:?}");
        // Between the second sunset and midnight.
        let second = sun::day(place, twice[0], &zone).unwrap().sets[1];
        let now = (second + 1.second()).to_zoned_datetime(zone);
        assert_eq!(now.date(), twice[0]);
        assert!(
            Hours::with_sun("sunset", "sunrise", place)
                .unwrap()
                .contains(&now)
        );
    }

    #[test]
    fn near_the_poles_it_stays_dark_or_light() {
        let dark = |now: &str| dark((69.6492, 18.9553), "Europe/Oslo", now).0;
        for hour in ["00:00", "06:00", "11:59", "12:01", "18:00", "23:59"] {
            assert!(dark(&format!("2026-12-24T{hour}:00")), "{hour}");
            assert!(!dark(&format!("2027-06-21T{hour}:02")), "{hour}");
        }
        // The last night before the summer, and the first one after it.
        assert!(!dark("2027-05-19T12:00:00") && !dark("2027-05-21T00:30:00"));
        assert!(dark("2027-08-01T00:30:00"));
        // The last day before the winter.
        assert!(!dark("2026-11-24T11:30:00") && dark("2026-11-24T18:00:00"));
        assert!(dark("2026-12-01T11:30:00"));
    }
}
