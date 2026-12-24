//! `[countdown]`: how long it is until a day or a time.

use super::{Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, color, settings, white};
use crate::words::{Words, fill};
use jiff::civil::{self, DateTime};
use jiff::{SignedDuration, ZonedDateTime};
use rune::{Color, El, TextStyle, text};
use serde::Deserialize;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "countdown",
    private: &["name"],
    build,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// A date, with or without a time.
    to: String,
    /// What happens then.
    name: String,
    /// Starts over for the next year.
    #[serde(default)]
    yearly: bool,
    #[serde(default = "white")]
    color: String,
}

struct Target {
    date: civil::Date,
    time: Option<civil::Time>,
    yearly: bool,
}

#[derive(Debug, PartialEq)]
enum Left {
    Days(i32),
    /// Hours and minutes, on the day itself.
    Time(i64, i64),
    Today,
    Over,
}

struct Countdown {
    target: Target,
    name: String,
    color: Color,
    left: Left,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if s.name.trim().is_empty() {
        return Err("name is empty".into());
    }
    let bad = || {
        let to = &s.to;
        format!("to is {to:?}, but has to look like \"2027-07-04\" or \"2027-07-04 18:00\"")
    };
    let (date, time) = if s.to.contains(' ') {
        let at = DateTime::strptime("%Y-%m-%d %H:%M", &s.to).map_err(|_| bad())?;
        (at.date(), Some(at.time()))
    } else {
        let date = civil::Date::strptime("%Y-%m-%d", &s.to).map_err(|_| bad())?;
        (date, None)
    };
    Ok(Box::new(Countdown {
        target: Target {
            date,
            time,
            yearly: s.yearly,
        },
        name: s.name,
        color: color(&s.color)?,
        left: Left::Over,
    }))
}

impl Target {
    /// How long is left at a time.
    fn left(&self, now: &ZonedDateTime) -> Left {
        if !self.yearly {
            return self.left_until(self.date, now);
        }
        let first = i32::from(self.date.year().max(now.year()));
        let mut years = (first..).map(|year| self.in_year(year as i16));
        years
            .find_map(|date| {
                let left = self.left_until(date, now);
                (left != Left::Over).then_some(left)
            })
            .expect("every year has this day")
    }

    /// The same day in another year. February 29 can turn into March 1.
    fn in_year(&self, year: i16) -> civil::Date {
        let (month, day) = (self.date.month(), self.date.day());
        civil::Date::new(year, month, day).unwrap_or_else(|_| civil::date(year, 3, 1))
    }

    fn left_until(&self, date: civil::Date, now: &ZonedDateTime) -> Left {
        let days = (date - now.date()).get_days();
        match (days, self.time) {
            (1.., _) => Left::Days(days),
            (0, None) => Left::Today,
            (0, Some(time)) => {
                let zone = now.time_zone().clone();
                let end = date.to_datetime(time).to_zoned_datetime(zone);
                let left = end.map_or(SignedDuration::ZERO, |end| now.duration_until(&end));
                let minutes = (left.as_secs() + 59) / 60;
                if left.is_positive() {
                    Left::Time(minutes / 60, minutes % 60)
                } else {
                    Left::Over
                }
            }
            _ => Left::Over,
        }
    }
}

fn say(left: &Left, name: &str, words: &Words) -> String {
    let time = match *left {
        Left::Over => return String::new(),
        Left::Today => return fill(words.is_today, name),
        Left::Days(days) => words.days.of(days.into()),
        Left::Time(0, minutes) => words.minutes.of(minutes),
        Left::Time(hours, 0) => words.hours.of(hours),
        Left::Time(hours, minutes) => {
            format!("{} {}", words.hours.of(hours), words.minutes.of(minutes))
        }
    };
    let sentence = words.time_until.replace("{time}", &time);
    sentence.replace("{name}", name)
}

impl Module for Countdown {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        // On a clock that is two seconds late, everything changes clear of the flip.
        let late = SignedDuration::from_millis(OFFSET_MS);
        let now = cx.now - late;
        let left = self.target.left(&now);
        let next = if matches!(left, Left::Time(..)) {
            let into = now.timestamp().as_millisecond().rem_euclid(60_000);
            &now + SignedDuration::from_millis(60_000 - into)
        } else {
            now.tomorrow()
                .and_then(|day| day.start_of_day())
                .expect("there is a tomorrow")
        };
        let changed = left != self.left;
        self.left = left;
        Update {
            changed,
            wake: Wake::At((next + late).timestamp().as_millisecond()),
        }
    }

    fn is_empty(&self) -> bool {
        self.left == Left::Over
    }

    fn view(&self, look: &Look) -> El {
        let what = text(say(&self.left, &self.name, look.words))
            .font(TextStyle::new(look.size, 500.0).family(look.font))
            .color(self.color)
            .align(look.align);
        match look.width {
            Some(width) => what.wrap().w(width),
            None => what,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::EN;
    use rune::{Tx, Waker};
    use std::sync::Arc;

    fn make(to: &str, more: &str) -> Result<Box<dyn Module>, String> {
        let section = format!("to = '{to}'\nname = 'Summer'\n{more}");
        build(section.parse().unwrap())
    }

    fn target(to: &str, yearly: bool) -> Target {
        let (date, time) = to.split_once(' ').unwrap_or((to, ""));
        Target {
            date: date.parse().unwrap(),
            time: (!time.is_empty()).then(|| time.parse().unwrap()),
            yearly,
        }
    }

    fn at(time: &str) -> ZonedDateTime {
        format!("{time}[America/New_York]").parse().unwrap()
    }

    #[test]
    fn bad_settings_are_refused() {
        for good in ["2027-07-04", "2027-07-04 18:00", "2028-02-29"] {
            assert!(
                make(good, "yearly = true\ncolor = '#fff'").is_ok(),
                "{good}"
            );
        }
        for bad in [
            "",
            "July 4",
            "2027-02-29",
            "2027-13-01",
            "2027-07-04 25:00",
            "2027-07-04 6 PM",
            "2027-07-04T18:00",
        ] {
            assert!(make(bad, "").err().unwrap().contains("2027-07-04 18:00"));
        }
        let error = |section: &str| build(section.parse().unwrap()).err().unwrap();
        assert!(error("to = '2027-07-04'\nname = ' '").contains("empty"));
        assert!(error("to = '2027-07-04'").contains("name"));
        assert!(error("name = 'a'").contains("to"));
    }

    #[test]
    fn days_are_dates_apart() {
        let summer = target("2027-07-04", false);
        // The clocks change in between, twice.
        for (now, left) in [
            ("2026-07-04T23:59:59", Left::Days(365)),
            ("2027-03-13T23:30:00", Left::Days(113)),
            ("2027-07-03T00:00:00", Left::Days(1)),
            ("2027-07-03T23:59:59", Left::Days(1)),
            ("2027-07-04T00:00:00", Left::Today),
            ("2027-07-04T23:59:59", Left::Today),
            ("2027-07-05T00:00:00", Left::Over),
        ] {
            assert_eq!(summer.left(&at(now)), left, "{now}");
        }
    }

    #[test]
    fn the_last_day_counts_minutes() {
        let party = target("2027-07-04 18:00", false);
        for (now, left) in [
            ("2027-07-03T19:00:00", Left::Days(1)),
            ("2027-07-04T00:00:00", Left::Time(18, 0)),
            ("2027-07-04T16:29:01", Left::Time(1, 31)),
            ("2027-07-04T17:59:00", Left::Time(0, 1)),
            ("2027-07-04T17:59:59", Left::Time(0, 1)),
            ("2027-07-04T18:00:00", Left::Over),
            ("2027-07-05T09:00:00", Left::Over),
        ] {
            assert_eq!(party.left(&at(now)), left, "{now}");
        }
        // An hour goes missing on this day.
        let spring = target("2027-03-14 12:00", false);
        assert_eq!(spring.left(&at("2027-03-14T00:00:00")), Left::Time(11, 0));
    }

    #[test]
    fn birthdays_start_over() {
        let birthday = target("2027-07-04", true);
        for (now, left) in [
            // Not before the first one.
            ("2025-07-04T12:00:00", Left::Days(730)),
            ("2027-07-04T12:00:00", Left::Today),
            ("2027-07-05T12:00:00", Left::Days(365)),
        ] {
            assert_eq!(birthday.left(&at(now)), left, "{now}");
        }
        let leap = target("2024-02-29", true);
        assert_eq!(leap.left(&at("2027-02-28T12:00:00")), Left::Days(1));
        assert_eq!(leap.left(&at("2027-03-01T12:00:00")), Left::Today);
        assert_eq!(leap.left(&at("2027-03-02T12:00:00")), Left::Days(364));
        assert_eq!(leap.left(&at("2028-02-29T12:00:00")), Left::Today);
        let timed = target("2027-07-04 18:00", true);
        assert_eq!(timed.left(&at("2027-07-04T18:00:00")), Left::Days(366));
    }

    #[test]
    fn it_reads_like_a_sentence() {
        let say = |left: Left| say(&left, "Summer", &EN);
        assert_eq!(say(Left::Days(12)), "12 days until Summer");
        assert_eq!(say(Left::Days(1)), "1 day until Summer");
        assert_eq!(say(Left::Today), "Summer is today");
        assert_eq!(say(Left::Time(2, 1)), "2 hours 1 minute until Summer");
        assert_eq!(say(Left::Time(1, 0)), "1 hour until Summer");
        assert_eq!(say(Left::Time(0, 5)), "5 minutes until Summer");
        assert_eq!(say(Left::Over), "");
    }

    #[test]
    fn it_changes_two_seconds_late() {
        let waker: Waker = Arc::new(|| ());
        let mut party = make("2027-07-04 18:00", "").unwrap();
        let mut poll = |time: &str| {
            let update = party.poll(&mut Poll {
                name: "countdown",
                now: &at(time),
                clock: 0.0,
                tx: &mut Tx::default(),
                waker: &waker,
                words: &EN,
            });
            let Wake::At(ms) = update.wake else {
                panic!("it always changes at some time");
            };
            let wake = jiff::Timestamp::from_millisecond(ms).unwrap();
            let wake = wake.to_zoned_datetime(at(time).time_zone().clone());
            (update.changed, wake.strftime("%d %H:%M:%S").to_string())
        };
        let wake = |changed, at: &str| (changed, at.to_owned());
        assert_eq!(poll("2027-07-03T12:00:00"), wake(true, "04 00:00:02"));
        assert_eq!(poll("2027-07-04T00:00:00"), wake(false, "04 00:00:02"));
        assert_eq!(poll("2027-07-04T00:00:02"), wake(true, "04 00:01:02"));
        assert_eq!(poll("2027-07-04T17:59:30"), wake(true, "04 18:00:02"));
        assert_eq!(poll("2027-07-04T18:00:00"), wake(false, "04 18:00:02"));
        assert_eq!(poll("2027-07-04T18:00:02"), wake(true, "05 00:00:02"));
    }
}
