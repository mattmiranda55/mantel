//! Reads forecasts from Open-Meteo, which needs no key and covers the whole world.

use super::forecast::{Forecast, Period, Sky, Units};
use crate::modules::fetch;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::Deserialize;
use std::collections::BTreeSet;
use ureq::Agent;

/// The eighth day only gives the seventh its night.
const DAYS: usize = 8;
const FIELDS: &str = "temperature_2m,apparent_temperature,weather_code,is_day";
const HOUR: i64 = 3600;
/// The current weather is up to 15 minutes old when it arrives, and the next comes 10 minutes later.
const CURRENT_LASTS: i64 = 30 * 60;

pub struct Source {
    agent: Agent,
    link: String,
}

#[derive(Deserialize)]
struct Reply {
    timezone: String,
    current: Moment,
    hourly: Hourly,
}

#[derive(Clone, Copy, Deserialize)]
struct Moment {
    time: i64,
    temperature_2m: f64,
    apparent_temperature: f64,
    weather_code: u16,
    is_day: u8,
}

#[derive(Deserialize)]
struct Hourly {
    time: Vec<i64>,
    temperature_2m: Vec<f64>,
    apparent_temperature: Vec<f64>,
    weather_code: Vec<u16>,
    is_day: Vec<u8>,
}

/// Reads a WMO weather code.
fn sky(code: u16) -> Option<(Sky, &'static str)> {
    Some(match code {
        0 => (Sky::Clear, "Clear"),
        1 => (Sky::Clear, "Mostly clear"),
        2 => (Sky::PartlyCloudy, "Partly cloudy"),
        3 => (Sky::Cloudy, "Cloudy"),
        45 => (Sky::Fog, "Fog"),
        48 => (Sky::Fog, "Freezing fog"),
        51 => (Sky::Rain, "Light drizzle"),
        53 => (Sky::Rain, "Drizzle"),
        55 => (Sky::Rain, "Heavy drizzle"),
        56 => (Sky::Rain, "Light freezing drizzle"),
        57 => (Sky::Rain, "Freezing drizzle"),
        61 => (Sky::Rain, "Light rain"),
        63 => (Sky::Rain, "Rain"),
        65 => (Sky::Rain, "Heavy rain"),
        66 => (Sky::Rain, "Light freezing rain"),
        67 => (Sky::Rain, "Freezing rain"),
        71 => (Sky::Snow, "Light snow"),
        73 => (Sky::Snow, "Snow"),
        75 => (Sky::Snow, "Heavy snow"),
        77 => (Sky::Snow, "Snow grains"),
        80 => (Sky::Rain, "Light showers"),
        81 => (Sky::Rain, "Showers"),
        82 => (Sky::Rain, "Heavy showers"),
        85 => (Sky::Snow, "Light snow showers"),
        86 => (Sky::Snow, "Heavy snow showers"),
        95 => (Sky::Storm, "Thunderstorm"),
        96 => (Sky::Storm, "Thunderstorm with light hail"),
        97 => (Sky::Storm, "Heavy thunderstorm"),
        99 => (Sky::Storm, "Thunderstorm with hail"),
        _ => return None,
    })
}

fn sky_and_words(code: u16) -> (Option<Sky>, String) {
    match sky(code) {
        Some((sky, words)) => (Some(sky), words.into()),
        None => (None, format!("Weather code {code}")),
    }
}

impl Hourly {
    fn moments(self) -> Result<Vec<Moment>, String> {
        let count = self.time.len();
        let same = self.temperature_2m.len() == count
            && self.apparent_temperature.len() == count
            && self.weather_code.len() == count
            && self.is_day.len() == count;
        if count == 0 || !same {
            return Err("Open-Meteo sent a forecast with hours missing".into());
        }
        let moment = |i| Moment {
            time: self.time[i],
            temperature_2m: self.temperature_2m[i],
            apparent_temperature: self.apparent_temperature[i],
            weather_code: self.weather_code[i],
            is_day: self.is_day[i],
        };
        Ok((0..count).map(moment).collect())
    }
}

impl Moment {
    fn local(&self, zone: &TimeZone) -> Result<DateTime, jiff::Error> {
        Ok(zone.to_datetime(Timestamp::from_second(self.time)?))
    }

    fn period(&self, seconds: i64, zone: &TimeZone) -> Result<Period, jiff::Error> {
        let (sky, words) = sky_and_words(self.weather_code);
        Ok(Period {
            start: Timestamp::from_second(self.time)?,
            end: Timestamp::from_second(self.time + seconds)?,
            date: self.local(zone)?.checked_sub(6.hours())?.date(),
            daytime: self.is_day == 1,
            temperature: self.temperature_2m,
            feels_like: Some(self.apparent_temperature),
            sky,
            words,
        })
    }
}

/// A day from 6 to 18 or the night after it, with the same hours as weather.gov. There is none if the
/// forecast ends before it does.
fn half(
    hours: &[(DateTime, Moment)],
    date: Date,
    daytime: bool,
    zone: &TimeZone,
) -> Result<Option<Period>, jiff::Error> {
    let next = date.tomorrow()?;
    let at = |date: Date, hour| date.at(hour, 0, 0, 0);
    // The warmest hour can come after 18 and the coldest after 6.
    let (start, end, from, to) = if daytime {
        (at(date, 6), at(date, 18), at(date, 7), at(date, 20))
    } else {
        (at(date, 18), at(next, 6), at(date, 19), at(next, 9))
    };
    if hours.last().is_none_or(|(last, _)| *last < to) {
        return Ok(None);
    }
    let temperatures = hours
        .iter()
        .filter(|(at, _)| (from..=to).contains(at))
        .map(|(_, hour)| hour.temperature_2m);
    let temperature = temperatures.reduce(if daytime { f64::max } else { f64::min });
    // An hour's code tells what fell in the hour before it.
    let codes = hours.iter().filter(|(at, _)| start < *at && *at <= end);
    let mut codes: Vec<_> = codes.map(|(_, hour)| hour.weather_code).collect();
    codes.sort_unstable();
    let (Some(temperature), Some(worst)) = (temperature, codes.last()) else {
        return Ok(None);
    };
    // Codes from 51 are rain and snow, where one hour counts. A foggy hour doesn't make a foggy day.
    let code = if *worst >= 51 {
        *worst
    } else {
        codes[codes.len() / 2]
    };
    let (sky, words) = sky_and_words(code);
    Ok(Some(Period {
        start: zone.to_timestamp(start)?,
        end: zone.to_timestamp(end)?,
        date,
        daytime,
        temperature,
        feels_like: None,
        sky,
        words,
    }))
}

fn read(name: &str, text: &str) -> Result<Forecast, String> {
    let reply: Reply = serde_json::from_str(text)
        .map_err(|e| format!("Open-Meteo sent something that makes no sense: {e}"))?;
    let zone = TimeZone::get(&reply.timezone)
        .map_err(|e| format!("Open-Meteo sent a time zone that isn't known here: {e}"))?;
    let moments = reply.hourly.moments()?;

    let codes = moments.iter().chain([&reply.current]);
    let codes: BTreeSet<_> = codes.map(|moment| moment.weather_code).collect();
    for code in codes.into_iter().filter(|code| sky(*code).is_none()) {
        eprintln!("mantel: [{name}] there is no picture for weather code {code}");
    }
    forecast(reply.current, &moments, zone)
        .map_err(|e| format!("Open-Meteo sent a time that makes no sense: {e}"))
}

fn forecast(current: Moment, moments: &[Moment], zone: TimeZone) -> Result<Forecast, jiff::Error> {
    let mut hours = vec![current.period(CURRENT_LASTS, &zone)?];
    let mut local = Vec::new();
    for moment in moments {
        hours.push(moment.period(HOUR, &zone)?);
        local.push((moment.local(&zone)?, *moment));
    }
    let mut dates: Vec<_> = local.iter().map(|(at, _)| at.date()).collect();
    dates.dedup();
    let mut halves = Vec::new();
    for date in dates {
        for daytime in [true, false] {
            halves.extend(half(&local, date, daytime, &zone)?);
        }
    }
    Ok(Forecast {
        zone,
        hours,
        halves,
    })
}

impl Source {
    pub fn new(latitude: f64, longitude: f64, units: Units) -> Self {
        let unit = match units {
            Units::Imperial => "fahrenheit",
            Units::Metric => "celsius",
        };
        Self {
            agent: fetch::agent(),
            // Times as text would ignore a clock change during the forecast.
            link: format!(
                "https://api.open-meteo.com/v1/forecast?latitude={latitude:.4}&longitude={longitude:.4}\
                 &timezone=auto&timeformat=unixtime&forecast_days={DAYS}&temperature_unit={unit}\
                 &current={FIELDS}&hourly={FIELDS}"
            ),
        }
    }

    /// `name` is the section to name in messages.
    pub fn fetch(&self, name: &str) -> Result<Forecast, String> {
        let reply = self.agent.get(&self.link).call();
        let text = reply
            .and_then(|mut reply| reply.body_mut().read_to_string())
            .map_err(|e| format!("cannot get the forecast from Open-Meteo: {e}"))?;
        read(name, &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hours from `start`, a midnight at the place, each with a temperature and a code.
    fn sample(zone: &str, start: &str, hours: &[(f64, u16)]) -> Forecast {
        let start = at(start).as_second();
        let list = |each: &dyn Fn(usize) -> String| {
            let all: Vec<_> = (0..hours.len()).map(each).collect();
            all.join(",")
        };
        let text = format!(
            r#"{{"timezone": "{zone}", "utc_offset_seconds": 0,
            "current": {{"time": {}, "interval": 900, "temperature_2m": 20.6,
                "apparent_temperature": 18.2, "weather_code": 61, "is_day": 0}},
            "hourly": {{"time": [{}], "temperature_2m": [{}], "apparent_temperature": [{}],
                "weather_code": [{}], "is_day": [{}]}}}}"#,
            start + 900,
            list(&|i| (start + i as i64 * HOUR).to_string()),
            list(&|i| hours[i].0.to_string()),
            list(&|i| (hours[i].0 - 2.0).to_string()),
            list(&|i| hours[i].1.to_string()),
            list(&|i| u8::from((6..18).contains(&(i % 24))).to_string()),
        );
        read("weather", &text).unwrap()
    }

    fn at(time: &str) -> Timestamp {
        time.parse().unwrap()
    }

    /// Two days and ten hours, 10 degrees and clear but for the hours given.
    fn hours(special: &[(usize, f64, u16)]) -> Vec<(f64, u16)> {
        let mut hours = vec![(10.0, 0); 58];
        for (hour, temperature, code) in special {
            hours[*hour] = (*temperature, *code);
        }
        hours
    }

    fn days(forecast: &Forecast, now: &str) -> Vec<(i8, f64, Option<f64>)> {
        let days = forecast.days(at(now));
        days.map(|d| {
            let low = d.night.map(|night| night.temperature);
            (d.date.day(), d.day.temperature, low)
        })
        .collect()
    }

    #[test]
    fn a_low_belongs_to_the_night_that_follows() {
        // Sydney is 11 hours ahead, so its Thursday starts on Wednesday in UTC.
        let forecast = sample(
            "Australia/Sydney",
            "2026-12-23T13:00:00Z",
            &hours(&[
                (3, -5.0, 0),
                (19, 25.0, 0),
                (32, 4.0, 0),
                (38, 28.0, 0),
                (57, 2.0, 0),
            ]),
        );
        let thursday = (24, 25.0, Some(4.0));
        let friday = (25, 28.0, Some(2.0));
        assert_eq!(days(&forecast, "2026-12-23T13:30:00Z"), [thursday, friday]);
        assert_eq!(days(&forecast, "2026-12-24T06:59:59Z"), [thursday, friday]);
        assert_eq!(days(&forecast, "2026-12-24T07:00:00Z"), [friday]);
        assert_eq!(forecast.today(at("2026-12-23T13:00:00Z")).day(), 24);
    }

    #[test]
    fn the_last_day_can_be_without_its_night() {
        let mut hours = hours(&[]);
        hours.pop();
        let forecast = sample("Australia/Sydney", "2026-12-23T13:00:00Z", &hours);
        let shown = days(&forecast, "2026-12-23T13:00:00Z");
        assert_eq!(shown, [(24, 10.0, Some(10.0)), (25, 10.0, None)]);
    }

    #[test]
    fn days_end_on_time_when_the_clocks_change() {
        // Paris goes from UTC+1 to UTC+2 at 1:00 UTC on March 28, 2027.
        let forecast = sample("Europe/Paris", "2027-03-26T23:00:00Z", &hours(&[]));
        let ends = forecast.halves.iter().filter(|p| p.daytime).map(|p| p.end);
        let expected = ["2027-03-27T17:00:00Z", "2027-03-28T16:00:00Z"].map(at);
        assert_eq!(ends.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn now_is_the_current_weather_and_then_the_hour() {
        let hours = hours(&[(0, 21.0, 3), (1, 19.0, 45)]);
        let forecast = sample("Australia/Sydney", "2026-12-23T13:00:00Z", &hours);
        let now = |time: &str| {
            let now = forecast.now(at(time)).unwrap();
            (now.temperature, now.feels_like, now.words.as_str())
        };
        assert_eq!(
            now("2026-12-23T13:20:00Z"),
            (20.6, Some(18.2), "Light rain")
        );
        assert_eq!(now("2026-12-23T13:50:00Z"), (21.0, Some(19.0), "Cloudy"));
        assert_eq!(now("2026-12-23T14:00:00Z"), (19.0, Some(17.0), "Fog"));
        let day = |time: &str| forecast.now(at(time)).unwrap().daytime;
        assert!(!day("2026-12-23T18:59:00Z") && day("2026-12-23T19:00:00Z"));
    }

    #[test]
    fn one_hour_of_rain_counts_for_a_day_but_one_of_fog_does_not() {
        let sky = |special: &[(usize, f64, u16)]| {
            let forecast = sample("Australia/Sydney", "2026-12-23T13:00:00Z", &hours(special));
            forecast.halves[0].sky
        };
        assert_eq!(sky(&[(9, 10.0, 80)]), Some(Sky::Rain));
        assert_eq!(sky(&[(9, 10.0, 45)]), Some(Sky::Clear));
        // Six in the morning tells of the night's last hour, and 18 of the day's last.
        assert_eq!(sky(&[(6, 10.0, 80)]), Some(Sky::Clear));
        assert_eq!(sky(&[(18, 10.0, 80)]), Some(Sky::Rain));
    }

    #[test]
    fn every_code_has_a_sky_and_words() {
        let known = [
            0, 1, 2, 3, 45, 48, 51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 71, 73, 75, 77, 80, 81, 82,
            85, 86, 95, 96, 97, 99,
        ];
        let read: Vec<_> = (0..=200).filter(|code| sky(*code).is_some()).collect();
        assert_eq!(read, known);
        assert_eq!(sky(61), Some((Sky::Rain, "Light rain")));
        assert_eq!(sky(86), Some((Sky::Snow, "Heavy snow showers")));
        assert_eq!(sky(95), Some((Sky::Storm, "Thunderstorm")));
        assert_eq!(sky_and_words(42), (None, "Weather code 42".into()));
    }

    #[test]
    fn missing_hours_are_an_error() {
        let text = r#"{"timezone": "Asia/Tokyo",
            "current": {"time": 0, "temperature_2m": 1, "apparent_temperature": 1,
                "weather_code": 0, "is_day": 1},
            "hourly": {"time": [0, 3600], "temperature_2m": [1, 2], "apparent_temperature": [1],
                "weather_code": [0, 0], "is_day": [1, 1]}}"#;
        assert!(read("weather", text).unwrap_err().contains("missing"));
        assert!(read("weather", &text.replace("[1]", "[1, null]")).is_err());
        assert!(read("weather", &text.replace("Asia/Tokyo", "Mars/Base")).is_err());
    }

    #[test]
    fn units_are_asked_for() {
        let link = |units| Source::new(48.8584, 2.2945, units).link;
        assert!(link(Units::Metric).contains("temperature_unit=celsius"));
        assert!(link(Units::Imperial).contains("temperature_unit=fahrenheit"));
        assert!(link(Units::Metric).contains("latitude=48.8584&longitude=2.2945&"));
    }
}
