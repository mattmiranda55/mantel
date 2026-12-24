//! A part of the day, such as from 23:00 to 7:00.

use jiff::civil::{Date, Time};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{Timestamp, ToSpan, ZonedDateTime};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hours {
    from: Time,
    to: Time,
}

fn time(key: &str, text: &str) -> Result<Time, String> {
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
fn reaches(date: Date, time: Time, zone: &TimeZone) -> Option<Timestamp> {
    let at = zone.to_ambiguous_timestamp(date.to_datetime(time));
    let skipped = matches!(at.offset(), AmbiguousOffset::Gap { .. });
    let at = at.compatible().ok()?;
    if skipped {
        zone.preceding(at).next().map(|jump| jump.timestamp())
    } else {
        Some(at)
    }
}

impl Hours {
    pub fn new(from: &str, to: &str) -> Result<Self, String> {
        let hours = Self {
            from: time("from", from)?,
            to: time("to", to)?,
        };
        if hours.from == hours.to {
            return Err(format!("from and to are both {from:?}"));
        }
        Ok(hours)
    }

    /// The starts and ends around a time.
    fn around(&self, now: &ZonedDateTime) -> impl Iterator<Item = (Timestamp, Timestamp)> {
        let (zone, today) = (now.time_zone(), now.date());
        (-1..=1).filter_map(move |days| {
            let first = today.checked_add(days.days()).ok()?;
            let last = if self.from < self.to {
                first
            } else {
                first.tomorrow().ok()?
            };
            Some((
                reaches(first, self.from, zone)?,
                reaches(last, self.to, zone)?,
            ))
        })
    }

    /// Whether a time falls in them. `from` is in, `to` is not.
    pub fn contains(&self, now: &ZonedDateTime) -> bool {
        let at = now.timestamp();
        self.around(now).any(|(start, end)| start <= at && at < end)
    }

    /// When they next start or end.
    pub fn next_change(&self, now: &ZonedDateTime) -> Timestamp {
        let at = now.timestamp();
        let changes = self.around(now).flat_map(|(start, end)| [start, end]);
        changes
            .filter(|change| *change > at)
            .min()
            .expect("they start again tomorrow")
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
            ("08:00", "08:00", "both \"08:00\""),
        ] {
            let error = Hours::new(from, to).unwrap_err();
            assert!(error.contains(says), "{error}");
        }
    }
}
