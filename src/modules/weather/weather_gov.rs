//! Reads forecasts from weather.gov, which needs no key and covers the United States.

use super::Units;
use super::forecast::{Description, Details, Forecast, Period, Sky};
use crate::modules::fetch;
use jiff::ToSpan;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;
use ureq::Agent;

pub struct Source {
    agent: Agent,
    place: String,
    units: &'static str,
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
    time_zone: String,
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
    probability_of_precipitation: Option<Measure>,
    wind_speed: Option<String>,
    /// Such as "NNW".
    wind_direction: Option<String>,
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

/// Reads a point of the compass.
fn degrees(point: &str) -> Option<f64> {
    let points = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    let index = points.iter().position(|each| *each == point)?;
    Some(index as f64 * 22.5)
}

impl RawPeriod {
    /// Reads "15 mph", "5 to 10 mph" or "24 km/h".
    fn wind(&self) -> Option<f64> {
        let words = self.wind_speed.as_ref()?.split(' ');
        words.filter_map(|word| word.parse().ok()).next_back()
    }

    fn feels_like(&self) -> Option<f64> {
        let humidity = self.relative_humidity.as_ref()?.value?;
        let wind = self.wind()?;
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
        let feels_like = self.feels_like();
        let details = Details {
            wind: self.wind(),
            from: self.wind_direction.as_deref().and_then(degrees),
            humidity: self.relative_humidity.as_ref().and_then(|h| h.value),
            uv: None,
        };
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
            rain: self
                .probability_of_precipitation
                .and_then(|rain| rain.value),
            sky,
            words: Description::Text(self.short_forecast),
            details,
        })
    }
}

fn periods(name: &str, reply: Reply<Periods>) -> Result<Vec<Period>, String> {
    let periods = reply.properties.periods;
    let icons: BTreeSet<_> = periods.iter().map(|period| &period.icon).collect();
    let unknown = |icon: &&Option<String>| icon.as_deref().and_then(Sky::from_icon).is_none();
    for icon in icons.into_iter().filter(unknown) {
        eprintln!("mantel: [{name}] there is no picture for {icon:?}");
    }
    periods
        .into_iter()
        .map(RawPeriod::read)
        .collect::<Result<_, _>>()
        .map_err(|e| format!("weather.gov sent a time that makes no sense: {e}"))
}

impl Source {
    pub fn new(latitude: f64, longitude: f64, units: Units) -> Self {
        Self {
            agent: fetch::agent(),
            // weather.gov takes no more than four decimals.
            place: format!("{latitude:.4},{longitude:.4}"),
            units: match units {
                Units::Imperial => "us",
                Units::Metric => "si",
            },
        }
    }

    /// `name` is the section to name in messages.
    pub fn fetch(&self, name: &str) -> Result<Forecast, String> {
        let link = format!("https://api.weather.gov/points/{}", self.place);
        let point: Reply<Point> = self.get(name, &link)?;
        let zone = TimeZone::get(&point.properties.time_zone)
            .map_err(|e| format!("weather.gov sent a time zone that isn't known here: {e}"))?;
        let with_units = |link: &str| format!("{link}?units={}", self.units);
        let hours = self.get(name, &with_units(&point.properties.forecast_hourly))?;
        let halves = self.get(name, &with_units(&point.properties.forecast))?;
        Ok(Forecast {
            zone,
            hours: periods(name, hours)?,
            halves: periods(name, halves)?,
        })
    }

    fn get<T: DeserializeOwned>(&self, name: &str, link: &str) -> Result<T, String> {
        let text = fetch::text(&self.agent, link).map_err(|e| match e {
            ureq::Error::StatusCode(404) => {
                format!(
                    "weather.gov has no forecast for this place, because it only covers the \
                         United States. Set source = \"open-meteo\" under [{name}]"
                )
            }
            e => format!("cannot get the forecast from weather.gov: {e}"),
        })?;
        serde_json::from_str(&text)
            .map_err(|e| format!("weather.gov sent something that makes no sense: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;

    fn period(start: &str, end: &str, day: bool, temperature: i32, icon: &str) -> String {
        format!(
            r#"{{"startTime": "{start}:00-05:00", "endTime": "{end}:00-05:00", "isDaytime": {day},
            "temperature": {temperature}, "shortForecast": "Rain", "windSpeed": "5 mph", "temperatureUnit": "F",
            "probabilityOfPrecipitation": {{"unitCode": "wmoUnit:percent", "value": null}},
            "icon": "https://api.weather.gov/icons/land/day/{icon}?size=medium"}}"#
        )
    }

    fn read(list: &[String]) -> Vec<Period> {
        let text = format!(r#"{{"properties": {{"periods": [{}]}}}}"#, list.join(","));
        periods("weather", serde_json::from_str(&text).unwrap()).unwrap()
    }

    /// From one in the morning on Thursday the 24th, when there is an extra half night.
    fn sample() -> Forecast {
        Forecast {
            zone: TimeZone::get("America/New_York").unwrap(),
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

    fn at(time: &str) -> Timestamp {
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
    fn details_can_be_missing() {
        let details = |more: &str| {
            let hour = period("2026-12-24T01:00", "2026-12-24T02:00", false, 61, "few");
            let hour = hour.replace(r#""windSpeed": "5 mph""#, more);
            let d = read(&[hour]).remove(0).details;
            (d.wind, d.from, d.humidity)
        };
        let all = r#""windSpeed": "5 to 10 mph", "windDirection": "NNW", "relativeHumidity": {"value": 61}"#;
        assert_eq!(details(all), (Some(10.0), Some(337.5), Some(61.0)));
        let calm =
            r#""windSpeed": "0 mph", "windDirection": "", "relativeHumidity": {"value": null}"#;
        assert_eq!(details(calm), (Some(0.0), None, None));
        assert_eq!(details(r#""windSpeed": null"#), (None, None, None));
    }

    #[test]
    fn today_is_the_date_at_the_place() {
        let day = |time: &str| sample().today(time.parse().unwrap()).day();
        assert_eq!(day("2026-12-24T04:59:00Z"), 23);
        assert_eq!(day("2026-12-24T05:00:00Z"), 24);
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
