//! Reads forecasts from Open-Meteo, which needs no key and covers the whole world.

use super::Units;
use super::forecast::{Description, Details, Forecast, Period, Sky};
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
const RAIN: &str = "precipitation_probability";
const DETAILS: &str = "wind_speed_10m,wind_direction_10m,relative_humidity_2m,uv_index";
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
    /// Only for whole hours, and not for all of them everywhere.
    precipitation_probability: Option<f64>,
    // Only for now.
    wind_speed_10m: Option<f64>,
    wind_direction_10m: Option<f64>,
    relative_humidity_2m: Option<f64>,
    uv_index: Option<f64>,
}

#[derive(Deserialize)]
struct Hourly {
    time: Vec<i64>,
    temperature_2m: Vec<f64>,
    apparent_temperature: Vec<f64>,
    weather_code: Vec<u16>,
    is_day: Vec<u8>,
    precipitation_probability: Vec<Option<f64>>,
}

/// Reads a WMO weather code.
fn sky(code: u16) -> Option<Sky> {
    Some(match code {
        0 | 1 => Sky::Clear,
        2 => Sky::PartlyCloudy,
        3 => Sky::Cloudy,
        45 | 48 => Sky::Fog,
        51 | 53 | 55..=57 | 61 | 63 | 65..=67 | 80..=82 => Sky::Rain,
        71 | 73 | 75 | 77 | 85 | 86 => Sky::Snow,
        95..=97 | 99 => Sky::Storm,
        _ => return None,
    })
}

impl Hourly {
    fn moments(self) -> Result<Vec<Moment>, String> {
        let count = self.time.len();
        let same = self.temperature_2m.len() == count
            && self.apparent_temperature.len() == count
            && self.weather_code.len() == count
            && self.is_day.len() == count
            && self.precipitation_probability.len() == count;
        if count == 0 || !same {
            return Err("Open-Meteo sent a forecast with hours missing".into());
        }
        let moment = |i| Moment {
            time: self.time[i],
            temperature_2m: self.temperature_2m[i],
            apparent_temperature: self.apparent_temperature[i],
            weather_code: self.weather_code[i],
            is_day: self.is_day[i],
            precipitation_probability: self.precipitation_probability[i],
            wind_speed_10m: None,
            wind_direction_10m: None,
            relative_humidity_2m: None,
            uv_index: None,
        };
        Ok((0..count).map(moment).collect())
    }
}

impl Moment {
    fn local(&self, zone: &TimeZone) -> Result<DateTime, jiff::Error> {
        Ok(zone.to_datetime(Timestamp::from_second(self.time)?))
    }

    fn period(&self, seconds: i64, zone: &TimeZone) -> Result<Period, jiff::Error> {
        Ok(Period {
            start: Timestamp::from_second(self.time)?,
            end: Timestamp::from_second(self.time + seconds)?,
            date: self.local(zone)?.checked_sub(6.hours())?.date(),
            daytime: self.is_day == 1,
            temperature: self.temperature_2m,
            feels_like: Some(self.apparent_temperature),
            rain: self.precipitation_probability,
            sky: sky(self.weather_code),
            words: Description::Code(self.weather_code),
            details: Details {
                wind: self.wind_speed_10m,
                from: self.wind_direction_10m,
                humidity: self.relative_humidity_2m,
                uv: self.uv_index,
            },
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
    // An hour's code and its chance of rain are about the hour before it.
    let within = hours.iter().filter(|(at, _)| start < *at && *at <= end);
    let rain = within
        .clone()
        .filter_map(|(_, hour)| hour.precipitation_probability)
        .reduce(f64::max);
    let mut codes: Vec<_> = within.map(|(_, hour)| hour.weather_code).collect();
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
    Ok(Some(Period {
        start: zone.to_timestamp(start)?,
        end: zone.to_timestamp(end)?,
        date,
        daytime,
        temperature,
        feels_like: None,
        rain,
        sky: sky(code),
        words: Description::Code(code),
        details: Details::default(),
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
    for (index, moment) in moments.iter().enumerate() {
        // An hour's chance of rain is about the hour before it.
        let next = moments.get(index + 1);
        hours.push(Period {
            rain: next.and_then(|next| next.precipitation_probability),
            ..moment.period(HOUR, &zone)?
        });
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
        let (unit, wind) = match units {
            Units::Imperial => ("fahrenheit", "mph"),
            Units::Metric => ("celsius", "kmh"),
        };
        Self {
            agent: fetch::agent(),
            // Times as text would ignore a clock change during the forecast.
            link: format!(
                "https://api.open-meteo.com/v1/forecast?latitude={latitude:.4}&longitude={longitude:.4}\
                 &timezone=auto&timeformat=unixtime&forecast_days={DAYS}&temperature_unit={unit}\
                 &wind_speed_unit={wind}&current={FIELDS},{DETAILS}&hourly={FIELDS},{RAIN}"
            ),
        }
    }

    /// `name` is the section to name in messages.
    pub fn fetch(&self, name: &str) -> Result<Forecast, String> {
        let text = fetch::text(&self.agent, &self.link)
            .map_err(|e| format!("cannot get the forecast from Open-Meteo: {e}"))?;
        read(name, &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{EN, LANGUAGES};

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
                "apparent_temperature": 18.2, "weather_code": 61, "is_day": 0,
                "wind_speed_10m": 12.4, "wind_direction_10m": 350, "relative_humidity_2m": 60,
                "uv_index": 3.35}},
            "hourly": {{"time": [{}], "temperature_2m": [{}], "apparent_temperature": [{}],
                "weather_code": [{}], "is_day": [{}], "precipitation_probability": [{}]}}}}"#,
            start + 900,
            list(&|i| (start + i as i64 * HOUR).to_string()),
            list(&|i| hours[i].0.to_string()),
            list(&|i| (hours[i].0 - 2.0).to_string()),
            list(&|i| hours[i].1.to_string()),
            list(&|i| u8::from((6..18).contains(&(i % 24))).to_string()),
            // The hour of the day, and unknown at noon.
            list(&|i| match i % 24 {
                12 => "null".into(),
                hour => hour.to_string(),
            }),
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
            (now.temperature, now.feels_like, &now.words)
        };
        assert_eq!(
            now("2026-12-23T13:20:00Z"),
            (20.6, Some(18.2), &Description::Code(61))
        );
        assert_eq!(
            now("2026-12-23T13:50:00Z"),
            (21.0, Some(19.0), &Description::Code(3))
        );
        assert_eq!(
            now("2026-12-23T14:00:00Z"),
            (19.0, Some(17.0), &Description::Code(45))
        );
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
        let read: Vec<_> = (0..=200).filter(|code| sky(*code).is_some()).collect();
        for words in LANGUAGES {
            assert_eq!(read, words.weather.map(|(code, _)| code), "{}", words.code);
        }
        assert_eq!(EN.weather(61), "Light rain");
        assert_eq!(EN.weather(42), "Weather code 42");
        assert_eq!(
            [61, 86, 95].map(sky),
            [Some(Sky::Rain), Some(Sky::Snow), Some(Sky::Storm)]
        );
    }

    #[test]
    fn the_next_hours_start_with_the_next_full_one() {
        // India is five and a half hours ahead, so its hours start at half past in UTC.
        let forecast = sample(
            "Asia/Kolkata",
            "2026-12-23T18:30:00Z",
            &hours(&[(3, 7.0, 0)]),
        );
        let next = |now: &str| {
            let hours = forecast.next_hours(at(now));
            let show = |hour: &Period| {
                let local = hour.start.to_zoned_datetime(forecast.zone.clone());
                (local.strftime("%-I %p").to_string(), hour.temperature)
            };
            hours.map(show).take(2).collect::<Vec<_>>()
        };
        let shown = [("3 AM".into(), 7.0), ("4 AM".into(), 10.0)];
        assert_eq!(next("2026-12-23T20:30:00Z"), shown);
        assert_eq!(next("2026-12-23T21:29:59Z"), shown);
        assert_eq!(next("2026-12-23T21:30:00Z")[0].0, "4 AM");
        // Paris has no 2 AM on March 28, 2027.
        let forecast = sample("Europe/Paris", "2027-03-27T23:00:00Z", &hours(&[]));
        let next = forecast.next_hours(at("2027-03-27T23:59:00Z"));
        let local = next.map(|hour| hour.start.to_zoned_datetime(forecast.zone.clone()).hour());
        assert_eq!(local.take(3).collect::<Vec<_>>(), [1, 3, 4]);
    }

    #[test]
    fn a_day_has_its_highest_chance_of_rain() {
        let forecast = sample("Australia/Sydney", "2026-12-23T13:00:00Z", &hours(&[]));
        let halves = forecast.halves.iter().map(|half| half.rain);
        assert_eq!(halves.take(2).collect::<Vec<_>>(), [Some(18.0), Some(23.0)]);
        // The current weather comes without one.
        let hours = forecast.hours.iter().map(|hour| hour.rain);
        assert_eq!(
            hours.take(3).collect::<Vec<_>>(),
            [None, Some(1.0), Some(2.0)]
        );
    }

    #[test]
    fn missing_hours_are_an_error() {
        let text = r#"{"timezone": "Asia/Tokyo",
            "current": {"time": 0, "temperature_2m": 1, "apparent_temperature": 1,
                "weather_code": 0, "is_day": 1},
            "hourly": {"time": [0, 3600], "temperature_2m": [1, 2], "apparent_temperature": [1],
                "weather_code": [0, 0], "is_day": [1, 1],
                "precipitation_probability": [0, null]}}"#;
        assert!(read("weather", text).unwrap_err().contains("missing"));
        assert!(read("weather", &text.replace("[1]", "[1, null]")).is_err());
        assert!(read("weather", &text.replace("Asia/Tokyo", "Mars/Base")).is_err());
    }

    #[test]
    fn units_are_asked_for() {
        let link = |units| Source::new(48.8584, 2.2945, units).link;
        assert!(link(Units::Metric).contains("temperature_unit=celsius&wind_speed_unit=kmh&"));
        assert!(link(Units::Imperial).contains("temperature_unit=fahrenheit"));
        assert!(link(Units::Metric).contains("latitude=48.8584&longitude=2.2945&"));
    }
}
