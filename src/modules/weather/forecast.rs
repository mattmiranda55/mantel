//! What a forecast looks like, whichever source it came from.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

#[derive(Debug, PartialEq)]
pub struct Forecast {
    /// The place's own, which can differ from the screen's.
    pub zone: TimeZone,
    /// The first one that a time falls in counts.
    pub hours: Vec<Period>,
    /// Half days: a day, then its night.
    pub halves: Vec<Period>,
}

#[derive(Debug, PartialEq)]
pub struct Period {
    pub start: Timestamp,
    pub end: Timestamp,
    /// The day it belongs to. The hours after midnight belong to the night of the day before.
    pub date: Date,
    pub daytime: bool,
    pub temperature: f64,
    /// Counts wind and humidity. Only hours have it.
    pub feels_like: Option<f64>,
    /// The chance of rain or snow, in percent.
    pub rain: Option<f64>,
    pub sky: Option<Sky>,
    pub words: Description,
    pub details: Details,
}

/// More about the weather now, as far as the source knows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    /// In miles or kilometers an hour.
    pub wind: Option<f64>,
    /// Where the wind comes from, in degrees from north.
    pub from: Option<f64>,
    /// In percent.
    pub humidity: Option<f64>,
    pub uv: Option<f64>,
}

/// What the weather is like.
#[derive(Clone, Debug, PartialEq)]
pub enum Description {
    /// Open-Meteo's code for it.
    Code(u16),
    /// In the words of weather.gov.
    Text(String),
}

pub struct Day<'a> {
    pub date: Date,
    pub day: &'a Period,
    /// The last day can be without its night.
    pub night: Option<&'a Period>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sky {
    Clear,
    PartlyCloudy,
    Cloudy,
    Rain,
    Storm,
    Snow,
    Fog,
    Wind,
}

impl Forecast {
    pub fn now(&self, now: Timestamp) -> Option<&Period> {
        self.hours.iter().find(|h| h.start <= now && now < h.end)
    }

    /// The hours that haven't started yet.
    pub fn next_hours(&self, now: Timestamp) -> impl Iterator<Item = &Period> {
        self.hours.iter().filter(move |hour| hour.start > now)
    }

    /// The date at the place.
    pub fn today(&self, now: Timestamp) -> Date {
        self.zone.to_datetime(now).date()
    }

    /// Days whose daytime isn't over yet, so an evening starts with tomorrow.
    pub fn days(&self, now: Timestamp) -> impl Iterator<Item = Day<'_>> {
        let days = self.halves.iter().filter(move |p| p.daytime && now < p.end);
        days.map(|day| Day {
            date: day.date,
            day,
            night: self
                .halves
                .iter()
                .find(|p| !p.daytime && p.date == day.date),
        })
    }

    /// When the current hour or a day ends, which changes what `now`, `today` and `days` say.
    pub fn changes_after(&self, now: Timestamp) -> Option<Timestamp> {
        let ends = self.hours.iter().chain(&self.halves).map(|p| p.end);
        ends.filter(|end| *end > now).min()
    }
}
