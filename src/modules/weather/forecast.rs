//! Reads forecasts from weather.gov, which needs no key and covers the United States.

use crate::modules::fetch;
use jiff::civil::{Date, DateTime};
use jiff::{Timestamp, ToSpan};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use ureq::Agent;

pub struct Source {
    agent: Agent,
    place: String,
    units: &'static str,
}

#[derive(Debug)]
pub struct Forecast {
    hours: Vec<Period>,
    /// Half days: a day, then its night.
    halves: Vec<Period>,
}

#[derive(Debug)]
pub struct Period {
    start: Timestamp,
    end: Timestamp,
    /// The day it belongs to. The hours after midnight belong to the night of the day before.
    date: Date,
    pub daytime: bool,
    pub temperature: f64,
    pub sky: Option<Sky>,
    pub words: String,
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

impl Sky {
    /// Reads the first of weather.gov's icon codes from an icon's link, such as
    /// ".../icons/land/night/tsra,100/rain,90?size=medium".
    fn from_icon(link: &str) -> Option<Self> {
        let codes = link
            .split_once("/day/")
            .or_else(|| link.split_once("/night/"))?
            .1;
        let code = codes.split(['/', ',', '?']).next()?;
        Some(match code {
            "skc" | "few" | "hot" | "cold" => Self::Clear,
            "sct" => Self::PartlyCloudy,
            "bkn" | "ovc" => Self::Cloudy,
            "rain" | "rain_showers" | "rain_showers_hi" | "sleet" | "rain_sleet" | "fzra"
            | "rain_fzra" => Self::Rain,
            "tsra" | "tsra_sct" | "tsra_hi" => Self::Storm,
            "snow" | "rain_snow" | "snow_sleet" | "snow_fzra" | "blizzard" => Self::Snow,
            "fog" | "haze" | "smoke" | "dust" => Self::Fog,
            "wind_skc" | "wind_few" | "wind_sct" | "wind_bkn" | "wind_ovc" | "tornado"
            | "hurricane" | "tropical_storm" => Self::Wind,
            _ => return None,
        })
    }
}

#[derive(Deserialize)]
struct Reply<T> {
    properties: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Point {
    forecast: String,
    forecast_hourly: String,
}

#[derive(Deserialize)]
struct Periods {
    periods: Vec<RawPeriod>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPeriod {
    start_time: String,
    end_time: String,
    is_daytime: bool,
    temperature: f64,
    icon: Option<String>,
    short_forecast: String,
}

impl RawPeriod {
    fn read(self) -> Result<Period, jiff::Error> {
        let local: DateTime = self.start_time.parse()?;
        let sky = self.icon.as_deref().and_then(Sky::from_icon);
        if sky.is_none() {
            eprintln!("mantel: [weather] there is no picture for {:?}", self.icon);
        }
        Ok(Period {
            start: self.start_time.parse()?,
            end: self.end_time.parse()?,
            date: if self.is_daytime {
                local.date()
            } else {
                local.checked_sub(12.hours())?.date()
            },
            daytime: self.is_daytime,
            temperature: self.temperature,
            sky,
            words: self.short_forecast,
        })
    }
}

fn periods(reply: Reply<Periods>) -> Result<Vec<Period>, String> {
    let periods = reply.properties.periods.into_iter();
    periods
        .map(RawPeriod::read)
        .collect::<Result<_, _>>()
        .map_err(|e| format!("weather.gov sent a time that makes no sense: {e}"))
}

impl Source {
    pub fn new(latitude: f64, longitude: f64, units: &'static str) -> Self {
        Self {
            agent: fetch::agent(),
            // weather.gov takes no more than four decimals.
            place: format!("{latitude:.4},{longitude:.4}"),
            units,
        }
    }

    pub fn fetch(&self) -> Result<Forecast, String> {
        let link = format!("https://api.weather.gov/points/{}", self.place);
        let point: Reply<Point> = self.get(&link)?;
        let with_units = |link: &str| format!("{link}?units={}", self.units);
        let hours = self.get(&with_units(&point.properties.forecast_hourly))?;
        let halves = self.get(&with_units(&point.properties.forecast))?;
        Ok(Forecast {
            hours: periods(hours)?,
            halves: periods(halves)?,
        })
    }

    fn get<T: DeserializeOwned>(&self, link: &str) -> Result<T, String> {
        let text = self
            .agent
            .get(link)
            .call()
            .and_then(|mut reply| reply.body_mut().read_to_string())
            .map_err(|e| match e {
                ureq::Error::StatusCode(404) => {
                    "weather.gov has no forecast for this place. It only covers the United States"
                        .into()
                }
                e => format!("cannot get the forecast from weather.gov: {e}"),
            })?;
        serde_json::from_str(&text)
            .map_err(|e| format!("weather.gov sent something that makes no sense: {e}"))
    }
}

impl Forecast {
    pub fn now(&self, now: Timestamp) -> Option<&Period> {
        self.hours.iter().find(|h| h.start <= now && now < h.end)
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

    /// When the current hour or a day ends, which changes what `now` and `days` say.
    pub fn changes_after(&self, now: Timestamp) -> Option<Timestamp> {
        let ends = self.hours.iter().chain(&self.halves).map(|p| p.end);
        ends.filter(|end| *end > now).min()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn period(start: &str, end: &str, day: bool, temperature: i32, icon: &str) -> String {
        format!(
            r#"{{"startTime": "{start}:00-05:00", "endTime": "{end}:00-05:00", "isDaytime": {day},
            "temperature": {temperature}, "shortForecast": "Rain", "windSpeed": "5 mph",
            "icon": "https://api.weather.gov/icons/land/day/{icon}?size=medium"}}"#
        )
    }

    fn read(list: &[String]) -> Vec<Period> {
        let text = format!(r#"{{"properties": {{"periods": [{}]}}}}"#, list.join(","));
        periods(serde_json::from_str(&text).unwrap()).unwrap()
    }

    /// From one in the morning on Thursday the 24th, when there is an extra half night.
    pub fn sample() -> Forecast {
        Forecast {
            hours: read(&[
                period("2026-12-24T01:00", "2026-12-24T02:00", false, 61, "tsra,90"),
                period("2026-12-24T02:00", "2026-12-24T03:00", false, 60, "bkn"),
            ]),
            halves: read(&[
                period("2026-12-24T01:00", "2026-12-24T06:00", false, 59, "rain"),
                period(
                    "2026-12-24T06:00",
                    "2026-12-24T18:00",
                    true,
                    69,
                    "tsra,100/rain,80",
                ),
                period("2026-12-24T18:00", "2026-12-25T06:00", false, 32, "snow"),
                period("2026-12-25T06:00", "2026-12-25T18:00", true, 41, "few"),
            ]),
        }
    }

    pub fn at(time: &str) -> Timestamp {
        format!("{time}:00-05:00").parse().unwrap()
    }

    #[test]
    fn days_pair_with_the_night_that_follows() {
        let forecast = sample();
        let show = |now: &str| {
            let days = forecast.days(at(now));
            days.map(|d| {
                (
                    d.date.day(),
                    d.day.temperature,
                    d.night.map(|n| n.temperature),
                )
            })
            .collect::<Vec<_>>()
        };
        let friday = (25, 41.0, None);
        assert_eq!(show("2026-12-24T01:30"), [(24, 69.0, Some(32.0)), friday]);
        assert_eq!(show("2026-12-24T17:59"), [(24, 69.0, Some(32.0)), friday]);
        assert_eq!(show("2026-12-24T18:00"), [friday]);
    }

    #[test]
    fn now_is_the_hour_that_is_running() {
        let forecast = sample();
        let now = |time: &str| forecast.now(at(time)).map(|p| (p.temperature, p.sky));
        assert_eq!(now("2026-12-24T01:59"), Some((61.0, Some(Sky::Storm))));
        assert_eq!(now("2026-12-24T02:00"), Some((60.0, Some(Sky::Cloudy))));
        assert_eq!(now("2026-12-24T03:00"), None);
        let next = forecast.changes_after(at("2026-12-24T02:00"));
        assert_eq!(next, Some(at("2026-12-24T03:00")));
    }

    #[test]
    fn icon_links_say_what_the_sky_is_like() {
        let sky = |codes: &str| Sky::from_icon(&format!("https://x.test/icons/land/night/{codes}"));
        assert_eq!(sky("tsra,100/tsra,90?size=medium"), Some(Sky::Storm));
        assert_eq!(sky("few?size=small"), Some(Sky::Clear));
        assert_eq!(sky("wind_bkn"), Some(Sky::Wind));
        assert_eq!(sky("frogs"), None);
        assert_eq!(Sky::from_icon("nothing"), None);
    }
}
