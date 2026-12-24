//! `[weather]`: the weather now and for the next days.

mod forecast;
mod icons;
mod open_meteo;
mod warnings;
mod weather_gov;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, OFFSET_MS, Poll, Units, Update, Wake, color, problem, settings, short_day,
    twelve, white, yes,
};
use crate::sun::Place;
use crate::words::{Words, fill};
use forecast::{Day, Description, Details, Forecast, Period};
use icons::Icons;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use rune::{Align, Color, El, TextStyle, col, el, row, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;
use warnings::{Severity, Warning};

pub const KIND: Kind = Kind {
    name: "weather",
    private: &["latitude", "longitude"],
    build,
};

const EVERY: Duration = Duration::from_secs(600);
const WARNINGS_EVERY: Duration = Duration::from_secs(300);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    source: Source,
    #[serde(default)]
    units: Units,
    /// Shows the weather now.
    #[serde(default = "yes")]
    current: bool,
    /// How many days to show, up to 6.
    #[serde(default = "three")]
    days: usize,
    /// How many of the next hours to show, up to 12.
    #[serde(default)]
    hours: usize,
    /// Writes those on a 12 or 24-hour clock.
    #[serde(default = "twelve")]
    clock: u8,
    /// Starts with today until its evening. If not, always with tomorrow.
    #[serde(default = "yes")]
    today: bool,
    /// Shows what it feels like, if that differs from the temperature.
    #[serde(default = "yes")]
    feels_like: bool,
    /// Describes the weather now.
    #[serde(default = "yes")]
    words: bool,
    #[serde(default = "yes")]
    icons: bool,
    /// Shows the low of each day's night.
    #[serde(default = "yes")]
    lows: bool,
    /// Shows the chance of rain or snow.
    #[serde(default)]
    rain: bool,
    // More about the weather now.
    #[serde(default)]
    wind: bool,
    #[serde(default)]
    humidity: bool,
    #[serde(default)]
    uv: bool,
    /// Shows what the weather service warns about.
    #[serde(default)]
    warnings: bool,
    #[serde(default)]
    layout: Layout,
    #[serde(default = "white")]
    color: String,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Layout {
    /// Everything side by side, where `size` is the height of it all.
    #[default]
    Row,
    /// A line for each day under the weather now, where `size` is the height of the weather now.
    Stacked,
}

fn three() -> usize {
    3
}

#[derive(Default, Deserialize)]
enum Source {
    #[default]
    #[serde(rename = "weather.gov")]
    WeatherGov,
    #[serde(rename = "open-meteo")]
    OpenMeteo,
}

type Get = Box<dyn Fn(&str) -> Result<Forecast, String> + Send>;

struct Weather {
    get: Option<Get>,
    fetch: Option<Fetch<Forecast>>,
    /// Only if warnings are on.
    get_warnings: Option<warnings::Source>,
    warnings: Option<Fetch<Vec<Warning>>>,
    icons: Option<Icons>,
    settings: Settings,
    /// Whose data it is, for a source whose license asks to say so on screen.
    credit: Option<&'static str>,
    color: Color,
    /// How to write a full hour, and any other time.
    hour: &'static str,
    minute: &'static str,
    now: ZonedDateTime,
    /// When the forecast on screen has to move on to the next hour or day.
    changes_at: Option<i64>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    Place::new(s.latitude, s.longitude)?;
    if s.days > 6 {
        return Err(format!("days is {}, but can't be more than 6", s.days));
    }
    if s.hours > 12 {
        return Err(format!("hours is {}, but can't be more than 12", s.hours));
    }
    let (hour, minute) = match s.clock {
        12 => ("%-I %p", "%-I:%M %p"),
        24 => ("%H:%M", "%H:%M"),
        clock => return Err(format!("clock is {clock}, but can only be 12 or 24")),
    };
    if !s.current && s.days == 0 && s.hours == 0 && !s.warnings {
        return Err("there is nothing to show with current off and days and hours at 0".into());
    }
    if s.warnings && matches!(s.source, Source::OpenMeteo) {
        return Err("warnings only works with weather.gov, in the United States".into());
    }
    if s.uv && matches!(s.source, Source::WeatherGov) {
        return Err("uv only works with open-meteo".into());
    }
    for (name, on) in [("wind", s.wind), ("humidity", s.humidity), ("uv", s.uv)] {
        if on && !s.current {
            return Err(format!("{name} needs current"));
        }
    }
    let (get, credit): (Get, _) = match s.source {
        Source::WeatherGov => {
            let source = weather_gov::Source::new(s.latitude, s.longitude, s.units);
            (Box::new(move |name| source.fetch(name)), None)
        }
        Source::OpenMeteo => {
            let source = open_meteo::Source::new(s.latitude, s.longitude, s.units);
            (
                Box::new(move |name| source.fetch(name)),
                Some("Open-Meteo.com"),
            )
        }
    };
    Ok(Box::new(Weather {
        get: Some(get),
        fetch: None,
        get_warnings: s
            .warnings
            .then(|| warnings::Source::new(s.latitude, s.longitude)),
        warnings: None,
        icons: None,
        color: color(&s.color)?,
        hour,
        minute,
        settings: s,
        credit,
        now: ZonedDateTime::default(),
        changes_at: None,
    }))
}

impl Module for Weather {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let get = self.get.take().expect("this only starts once");
            let name = cx.name.to_owned();
            Fetch::start(cx.name, cx.waker, EVERY, move |_| get(&name))
        });
        self.icons.get_or_insert_with(|| Icons::new(cx.waker));

        if let Some(source) = self.get_warnings.take() {
            let get = move |_: &dyn Fn(_)| source.fetch();
            self.warnings = Some(Fetch::start(cx.name, cx.waker, WARNINGS_EVERY, get));
        }

        let now = cx.now.timestamp();
        let warned = self.warnings.as_mut().is_some_and(Fetch::listen);
        let heard = fetch.listen() || warned;
        let due = self.changes_at.is_some_and(|at| at <= now.as_millisecond());
        if heard || due {
            self.now = cx.now.clone();
            let forecast = fetch.value.as_ref();
            let moves_on = forecast.and_then(|forecast| forecast.changes_after(now));
            let ends = self.active().map(|warning| warning.until);
            let next = moves_on.into_iter().chain(ends).min();
            self.changes_at = next.map(|at| at.as_millisecond() + OFFSET_MS);
        }
        Update {
            changed: heard || due,
            wake: self.changes_at.map_or(Wake::Never, Wake::At),
        }
    }

    fn view(&self, look: &Look) -> El {
        let Some(Fetch {
            value,
            problem: why,
            ..
        }) = &self.fetch
        else {
            return el();
        };
        let Some(forecast) = value else {
            let zone = self.now.time_zone();
            return col()
                .children(self.warnings(zone, self.now.date(), look))
                .children(why.as_ref().map(|why| problem(look.name, why, look)));
        };
        let now = self.now.timestamp();
        let current = forecast.now(now).filter(|_| self.settings.current);
        let today = forecast.today(now);
        let skip = |day: &Day| !self.settings.today && day.date <= today;
        let days = forecast
            .days(now)
            .filter(|day| !skip(day))
            .take(self.settings.days);
        let credit = self.credit.map(|credit| {
            self.text(credit.into(), look.size * 0.11, 500.0, look)
                .align(look.align)
                .opacity(0.5)
        });
        if self.settings.layout == Layout::Stacked {
            return col()
                .w(look.width.unwrap_or(look.size * 4.0))
                .gap(look.size * 0.08)
                .children(self.warnings(&forecast.zone, today, look))
                .children(current.map(|period| self.current(period, look)))
                .children(self.hours(forecast, now, look))
                .children(days.map(|day| self.day_line(&day, today, look)))
                .children(credit);
        }
        let hours = self.hours(forecast, now, look);
        let line = row()
            .items_center()
            .gap(look.size * 0.35)
            .children(current.map(|period| self.current(period, look)))
            .children(days.map(|day| self.day(&day, today, look)));
        col()
            .gap(look.size * 0.04)
            .children(self.warnings(&forecast.zone, today, look))
            .child(line)
            .children(hours)
            .children(credit)
    }

    fn is_empty(&self) -> bool {
        let s = &self.settings;
        let only_warnings = !s.current && s.days == 0 && s.hours == 0;
        let loaded = |fetch: &Fetch<_>| fetch.value.is_some();
        only_warnings
            && self.warnings.as_ref().is_some_and(loaded)
            && self.active().next().is_none()
    }
}

impl Weather {
    /// The warnings that aren't over.
    fn active(&self) -> impl Iterator<Item = &Warning> {
        let warnings = self
            .warnings
            .iter()
            .flat_map(|fetch| &fetch.value)
            .flatten();
        warnings.filter(|warning| warning.until > self.now.timestamp())
    }

    /// The two most severe warnings and how many more there are.
    fn warnings(&self, zone: &TimeZone, today: Date, look: &Look) -> Option<El> {
        let fetch = self.warnings.as_ref()?;
        if let (None, Some(why)) = (&fetch.value, &fetch.problem) {
            return Some(problem(look.name, why, look));
        }
        let line = |what: String| {
            self.text(what, look.size * 0.19, 600.0, look)
                .wrap()
                .max_lines(2)
        };
        let warnings = self.active().take(2).map(|warning| {
            let until = warning.until.to_zoned_datetime(zone.clone());
            let full = until.minute() == 0;
            let mut time = look
                .words
                .time(if full { self.hour } else { self.minute }, &until);
            if until.date() != today {
                time = format!("{} {time}", short_day(until.date(), today, look.words));
            }
            let color = match warning.severity {
                Severity::Extreme | Severity::Severe => 0xff6b6b,
                _ => 0xffc04d,
            };
            let what = look.words.warning.replace("{time}", &time);
            line(what.replace("{name}", &warning.event)).color(Color::srgb(color))
        });
        let warnings: Vec<_> = warnings.collect();
        let more = self.active().count() - warnings.len();
        let more = (more > 0).then(|| line(fill(look.words.more, &more.to_string())).opacity(0.7));
        (!warnings.is_empty()).then(|| col().children(warnings).children(more))
    }

    fn icon(&self, period: &Period, side: f32, look: &Look) -> Option<El> {
        let icons = self.icons.as_ref().expect("the first poll makes them");
        let place = el().size(side, side);
        self.settings.icons.then(|| match period.sky {
            Some(sky) => place.pixels(&icons.get(sky, period.daytime, side, look.scale)),
            None => place,
        })
    }

    fn details(&self, details: &Details, words: &Words) -> Vec<String> {
        let s = &self.settings;
        let wind = details.wind.filter(|_| s.wind).map(|wind| {
            let unit = match s.units {
                Units::Imperial => "mph",
                Units::Metric => "km/h",
            };
            let from = details.from.filter(|_| wind.round() > 0.0);
            let from = from.map(|from| words.compass[(from / 45.0).round() as usize % 8]);
            let wind = format!(
                "{} {wind:.0} {unit} {}",
                words.wind,
                from.unwrap_or_default()
            );
            wind.trim_end().to_owned()
        });
        let humidity = details.humidity.filter(|_| s.humidity);
        let humidity = humidity.map(|humidity| format!("{} {humidity:.0}%", words.humidity));
        let uv = details.uv.filter(|_| s.uv);
        let uv = uv.map(|uv| format!("UV {uv:.0}"));
        [wind, humidity, uv].into_iter().flatten().collect()
    }

    fn current(&self, period: &Period, look: &Look) -> El {
        let h = look.size;
        let feels = period.feels_like.map(degrees);
        let feels =
            feels.filter(|feels| *feels != degrees(period.temperature) && self.settings.feels_like);
        let feels = feels.map(|feels| fill(look.words.feels_like, &feels));
        let words = self.settings.words.then(|| match &period.words {
            Description::Code(code) => look.words.weather(*code),
            Description::Text(words) => words.clone(),
        });
        let words: Vec<_> = words.into_iter().chain(feels).collect();
        let words = (!words.is_empty()).then(|| {
            self.text(words.join("  ·  "), h * 0.17, 500.0, look)
                .truncate()
                .opacity(0.7)
        });
        let details = self.details(&period.details, look.words);
        // In a narrow place it goes on in a second line.
        let details = (!details.is_empty()).then(|| {
            let whole = details.iter().map(|part| part.replace(' ', "\u{a0}"));
            let line = whole.collect::<Vec<_>>().join("\u{a0}\u{a0}·\u{a0} ");
            self.text(line, h * 0.17, 500.0, look)
                .max_lines(2)
                .opacity(0.7)
        });
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .child(self.text(degrees(period.temperature), h * 0.5, 600.0, look))
            .children(words)
            .children(details);
        row()
            .items_center()
            .gap(h * 0.12)
            .children(self.icon(period, h * 0.8, look))
            .child(words)
    }

    /// The next hours in a row, if there are any to show.
    fn hours(&self, forecast: &Forecast, now: Timestamp, look: &Look) -> Option<El> {
        let count = self.settings.hours;
        if count == 0 {
            return None;
        }
        let size = look.size * 0.19;
        let (line, size) = if self.settings.layout == Layout::Stacked {
            let width = look.width.unwrap_or(look.size * 4.0);
            let line = row().justify_between();
            (line, size.min(width / count as f32 * 0.3))
        } else {
            (row().gap(look.size * 0.25).pt(look.size * 0.08), size)
        };
        let small = |what: String| self.text(what, size, 500.0, look);
        let hour = |period: &Period| {
            let at = period.start.to_zoned_datetime(forecast.zone.clone());
            col()
                .items_center()
                .child(small(look.words.time(self.hour, &at)).opacity(0.7))
                .children(self.icon(period, size * 1.8, look))
                .child(small(degrees(period.temperature)))
                .children(
                    self.rain(period)
                        .map(|rain| small(rain).color(rain_color())),
                )
        };
        Some(line.children(forecast.next_hours(now).take(count).map(hour)))
    }

    fn day_line(&self, day: &Day, today: Date, look: &Look) -> El {
        let h = look.size;
        let part = |what: String| self.text(what, h * 0.24, 500.0, look);
        let degree = |what: String| part(what).w(h * 0.55).align(Align::End);
        let low = || {
            let low = day.night.map(|night| degrees(night.temperature));
            degree(low.unwrap_or_default()).opacity(0.6)
        };
        // The column stays for days without rain, so that the others line up.
        let rain = || part(self.rain(day.day).unwrap_or_default());
        let rain = || rain().w(h * 0.7).align(Align::End).color(rain_color());
        row()
            .items_center()
            .child(part(name(day, today, look.words)).grow(1.0))
            .children(self.icon(day.day, h * 0.36, look))
            .child(degree(degrees(day.day.temperature)))
            .children(self.settings.lows.then(low))
            .children(self.settings.rain.then(rain))
    }

    fn day(&self, day: &Day, today: Date, look: &Look) -> El {
        let h = look.size;
        let small = |what: String| self.text(what, h * 0.19, 500.0, look);
        let night = day.night.filter(|_| self.settings.lows);
        let low = night.map(|night| small(degrees(night.temperature)).opacity(0.6));
        col()
            .items_center()
            .child(small(name(day, today, look.words)).opacity(0.7))
            .children(self.icon(day.day, h * 0.46, look))
            .child(
                row()
                    .gap(h * 0.08)
                    .child(small(degrees(day.day.temperature)))
                    .children(low)
                    .children(
                        self.rain(day.day)
                            .map(|rain| small(rain).color(rain_color())),
                    ),
            )
    }

    /// The chance of rain, if there is one worth showing.
    fn rain(&self, period: &Period) -> Option<String> {
        let rain = period
            .rain
            .filter(|rain| self.settings.rain && *rain >= 10.0)?;
        Some(format!("{rain:.0}%"))
    }

    fn text(&self, what: String, size: f32, weight: f32, look: &Look) -> El {
        text(what)
            .font(TextStyle::new(size, weight).family(look.font))
            .color(self.color)
    }
}

/// The color of the drops in the pictures.
fn rain_color() -> Color {
    Color::srgb(0x5cb0ff)
}

fn name(day: &Day, today: Date, words: &Words) -> String {
    if day.date == today {
        words.today.into()
    } else {
        words.weekday(day.date).into()
    }
}

fn degrees(temperature: f64) -> String {
    // Adding zero turns -0 into 0.
    format!("{:.0}°", temperature.round() + 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        let here = "latitude = 38.9\nlongitude = -77.0\n";
        assert_eq!(try_build(here), None);
        let full = format!(
            "{here}units = 'metric'\ncurrent = false\ndays = 6\ntoday = false\nlayout = 'stacked'\ncolor = '#abc'\n\
             feels_like = false\nwords = false\nicons = false\nlows = false\nrain = true\nhours = 12\nclock = 24\nwarnings = true"
        );
        assert_eq!(try_build(&full), None);
        for source in ["weather.gov", "open-meteo"] {
            assert_eq!(try_build(&format!("{here}source = '{source}'")), None);
        }
        assert!(try_build("latitude = 38").unwrap().contains("longitude"));
        assert!(
            try_build("latitude = 98\nlongitude = 0")
                .unwrap()
                .contains("90")
        );
        for (bad, says) in [
            ("days = 7", "more than 6"),
            ("days = 0\ncurrent = false", "nothing to show"),
            ("hours = 13", "more than 12"),
            ("clock = 6", "12 or 24"),
            (
                "warnings = true\nsource = 'open-meteo'",
                "only works with weather.gov",
            ),
            ("uv = true", "uv only works with open-meteo"),
            ("wind = true\ncurrent = false", "wind needs current"),
            ("units = 'kelvin'", "kelvin"),
            ("source = 'almanac'", "open-meteo"),
            ("color = 'blue'", "blue"),
        ] {
            let error = try_build(&format!("{here}{bad}")).unwrap();
            assert!(error.contains(says), "{error}");
        }
    }

    #[test]
    fn degrees_are_whole_and_zero_has_no_sign() {
        let shown = [21.4, -0.4, -0.6, -12.0].map(degrees);
        assert_eq!(shown, ["21°", "0°", "-1°", "-12°"]);
    }
}
