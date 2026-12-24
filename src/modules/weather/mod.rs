//! `[weather]`: the weather now and for the next days.

mod forecast;
mod icons;

use super::fetch::Fetch;
use super::{Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, color, problem, settings};
use forecast::{Day, Forecast, Period, Source};
use icons::Icons;
use jiff::Zoned;
use rune::{Color, El, TextStyle, col, el, row, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "weather",
    private: &["latitude", "longitude"],
    build,
};

const EVERY: Duration = Duration::from_secs(600);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    units: Units,
    /// Shows the weather now.
    #[serde(default = "yes")]
    current: bool,
    /// How many days to show, up to 6.
    #[serde(default = "three")]
    days: usize,
    #[serde(default = "white")]
    color: String,
}

fn yes() -> bool {
    true
}

fn three() -> usize {
    3
}

fn white() -> String {
    "#ffffff".into()
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Units {
    #[default]
    Imperial,
    Metric,
}

struct Weather {
    source: Option<Source>,
    fetch: Option<Fetch<Forecast>>,
    icons: Option<Icons>,
    current: bool,
    days: usize,
    color: Color,
    now: Zoned,
    /// When the forecast on screen has to move on to the next hour or day.
    changes_at: Option<i64>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if !(-90.0..=90.0).contains(&s.latitude) || !(-180.0..=180.0).contains(&s.longitude) {
        return Err("latitude goes from -90 to 90 and longitude from -180 to 180".into());
    }
    if s.days > 6 {
        return Err(format!("days is {}, but can't be more than 6", s.days));
    }
    if !s.current && s.days == 0 {
        return Err("there is nothing to show with current off and days at 0".into());
    }
    let units = match s.units {
        Units::Imperial => "us",
        Units::Metric => "si",
    };
    Ok(Box::new(Weather {
        source: Some(Source::new(s.latitude, s.longitude, units)),
        fetch: None,
        icons: None,
        current: s.current,
        days: s.days,
        color: color(&s.color)?,
        now: Zoned::default(),
        changes_at: None,
    }))
}

impl Module for Weather {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let source = self.source.take().expect("this only starts once");
            Fetch::start(KIND.name, cx.waker, EVERY, move |_| source.fetch())
        });
        self.icons.get_or_insert_with(|| Icons::new(cx.waker));

        let now = cx.now.timestamp();
        let heard = fetch.listen();
        let due = self.changes_at.is_some_and(|at| at <= now.as_millisecond());
        if heard || due {
            self.now = cx.now.clone();
            self.changes_at = fetch
                .value
                .as_ref()
                .and_then(|forecast| forecast.changes_after(now))
                .map(|at| at.as_millisecond() + OFFSET_MS);
        }
        Update {
            changed: heard || due,
            // A new forecast wakes the app itself.
            wake: Wake::At(self.changes_at.unwrap_or(now.as_millisecond() + 60_000)),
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
            return el().children(why.as_ref().map(|why| problem(KIND.name, why, look)));
        };
        let now = self.now.timestamp();
        let current = forecast.now(now).filter(|_| self.current);
        let days = forecast.days(now).take(self.days);
        row()
            .items_center()
            .gap(look.size * 0.35)
            .children(current.map(|period| self.current(period, look)))
            .children(days.map(|day| self.day(&day, look)))
    }
}

impl Weather {
    fn icon(&self, period: &Period, side: f32, look: &Look) -> El {
        let icons = self.icons.as_ref().expect("the first poll makes them");
        let place = el().size(side, side);
        match period.sky {
            Some(sky) => place.pixels(&icons.get(sky, period.daytime, side, look.scale)),
            None => place,
        }
    }

    fn current(&self, period: &Period, look: &Look) -> El {
        let h = look.size;
        let words = col()
            .child(self.text(degrees(period), h * 0.5, 600.0, look))
            .child(
                self.text(period.words.clone(), h * 0.17, 500.0, look)
                    .opacity(0.7),
            );
        row()
            .items_center()
            .gap(h * 0.12)
            .child(self.icon(period, h * 0.8, look))
            .child(words)
    }

    fn day(&self, day: &Day, look: &Look) -> El {
        let h = look.size;
        let name = if day.date == self.now.date() {
            "Today".into()
        } else {
            day.date.strftime("%a").to_string()
        };
        let small = |what: String| self.text(what, h * 0.19, 500.0, look);
        let low = day.night.map(|night| small(degrees(night)).opacity(0.6));
        col()
            .items_center()
            .child(small(name).opacity(0.7))
            .child(self.icon(day.day, h * 0.46, look))
            .child(
                row()
                    .gap(h * 0.08)
                    .child(small(degrees(day.day)))
                    .children(low),
            )
    }

    fn text(&self, what: String, size: f32, weight: f32, look: &Look) -> El {
        text(what)
            .font(TextStyle::new(size, weight).family(look.font))
            .color(self.color)
    }
}

fn degrees(period: &Period) -> String {
    format!("{:.0}°", period.temperature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        let here = "latitude = 38.9\nlongitude = -77.0\n";
        assert_eq!(try_build(here), None);
        let full = format!("{here}units = 'metric'\ncurrent = false\ndays = 6\ncolor = '#abc'");
        assert_eq!(try_build(&full), None);
        assert!(try_build("latitude = 38").unwrap().contains("longitude"));
        assert!(
            try_build("latitude = 98\nlongitude = 0")
                .unwrap()
                .contains("90")
        );
        for (bad, says) in [
            ("days = 7", "more than 6"),
            ("days = 0\ncurrent = false", "nothing to show"),
            ("units = 'kelvin'", "kelvin"),
            ("color = 'blue'", "blue"),
        ] {
            let error = try_build(&format!("{here}{bad}")).unwrap();
            assert!(error.contains(says), "{error}");
        }
    }
}
