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

#[derive(Debug, PartialEq)]
pub struct Forecast {
    hours: Vec<Period>,
    /// Half days: a day, then its night.
    halves: Vec<Period>,
}

#[derive(Debug, PartialEq)]
pub struct Period {
    start: Timestamp,
    end: Timestamp,
    /// The day it belongs to. The hours after midnight belong to the night of the day before.
    date: Date,
    pub daytime: bool,
    pub temperature: f64,
    /// Counts wind and humidity. weather.gov only gives those by the hour.
    pub feels_like: Option<f64>,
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
    temperature_unit: String,
    relative_humidity: Option<Measure>,
    wind_speed: Option<String>,
    icon: Option<String>,
    short_forecast: String,
}

#[derive(Deserialize)]
struct Measure {
    value: Option<f64>,
}

/// The National Weather Service's wind chill and heat index, in Fahrenheit and miles an hour.
fn feels_like(t: f64, humidity: f64, wind: f64) -> f64 {
    if t <= 50.0 && wind > 3.0 {
        let w = wind.powf(0.16);
        return 35.74 + 0.6215 * t - 35.75 * w + 0.4275 * t * w;
    }
    let r = humidity;
    let simple = 0.5 * (t + 61.0 + (t - 68.0) * 1.2 + r * 0.094);
    if t < 80.0 || (simple + t) / 2.0 < 80.0 {
        return t;
    }
    let index = -42.379 + 2.04901523 * t + 10.14333127 * r
        - 0.22475541 * t * r
        - 0.00683783 * t * t
        - 0.05481717 * r * r
        + 0.00122874 * t * t * r
        + 0.00085282 * t * r * r
        - 0.00000199 * t * t * r * r;
    if r < 13.0 && t <= 112.0 {
        index - (13.0 - r) / 4.0 * ((17.0 - (t - 95.0).abs()) / 17.0).sqrt()
    } else if r > 85.0 && t <= 87.0 {
        index + (r - 85.0) / 10.0 * (87.0 - t) / 5.0
    } else {
        index
    }
}

impl RawPeriod {
    fn feels_like(&self) -> Option<f64> {
        let humidity = self.relative_humidity.as_ref()?.value?;
        // Wind reads "15 mph", "5 to 10 mph" or "24 km/h".
        let words = self.wind_speed.as_ref()?.split(' ');
        let wind: f64 = words.filter_map(|word| word.parse().ok()).next_back()?;
        Some(if self.temperature_unit == "C" {
            let t = self.temperature * 1.8 + 32.0;
            (feels_like(t, humidity, wind / 1.609344) - 32.0) / 1.8
        } else {
            feels_like(self.temperature, humidity, wind)
        })
    }

    fn read(self) -> Result<Period, jiff::Error> {
        let local: DateTime = self.start_time.parse()?;
        let sky = self.icon.as_deref().and_then(Sky::from_icon);
        if sky.is_none() {
            eprintln!("mantel: [weather] there is no picture for {:?}", self.icon);
        }
        let feels_like = self.feels_like();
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
            feels_like,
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
            "temperature": {temperature}, "shortForecast": "Rain", "windSpeed": "5 mph", "temperatureUnit": "F",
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
    fn wind_and_humidity_change_what_it_feels_like() {
        let round = |t, humidity, wind| feels_like(t, humidity, wind).round();
        // From the wind chill and heat index charts on weather.gov.
        assert_eq!(
            [round(30.0, 50.0, 10.0), round(0.0, 50.0, 15.0)],
            [21.0, -19.0]
        );
        assert_eq!(
            [round(90.0, 70.0, 5.0), round(100.0, 40.0, 0.0)],
            [106.0, 109.0]
        );
        assert_eq!(
            [round(65.0, 90.0, 20.0), round(40.0, 90.0, 2.0)],
            [65.0, 40.0]
        );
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
