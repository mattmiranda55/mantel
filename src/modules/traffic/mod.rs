//! `[traffic]`: how long the drive to work takes now, and to other places.

mod tomtom;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, Poll, Update, color, every_ms, key, problem, settings, white, yes,
};
use crate::sun::Place;
use rune::{Color, El, TextStyle, col, el, row, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;
use tomtom::{Answer, Source, Trip};

pub const KIND: Kind = Kind {
    name: "traffic",
    private: &["key", "routes"],
    build,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// From TomTom.
    key: String,
    routes: Vec<Route>,
    /// How often to look.
    #[serde(default = "ten_minutes")]
    every: String,
    /// Shows how much of the time is because of traffic.
    #[serde(default = "yes")]
    delay: bool,
    #[serde(default = "white")]
    color: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    name: String,
    /// Latitude and longitude, like the ones below.
    from: [f64; 2],
    to: [f64; 2],
    /// Places on the way.
    #[serde(default)]
    through: Vec<[f64; 2]>,
}

fn ten_minutes() -> String {
    "10m".into()
}

struct Traffic {
    source: Option<Source>,
    fetch: Option<Fetch<Answer>>,
    names: Vec<String>,
    every_ms: i64,
    delay: bool,
    color: Color,
    old: bool,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let key = key(&s.key, "TomTom")?;
    let every = every_ms(&s.every)?;
    if every < 60_000 {
        return Err(format!("every is {:?}, but can't be under \"1m\"", s.every));
    }
    if s.routes.is_empty() {
        return Err("routes is empty".into());
    }
    let mut routes = Vec::new();
    for route in &s.routes {
        let mut places = vec![route.from];
        places.extend(&route.through);
        places.push(route.to);
        for [latitude, longitude] in &places {
            Place::new(*latitude, *longitude).map_err(|e| {
                format!("each place in routes has to look like [38.8895, -77.0353]: {e}")
            })?;
        }
        routes.push(places);
    }
    Ok(Box::new(Traffic {
        source: Some(Source::new(&key, &routes)),
        fetch: None,
        names: s.routes.into_iter().map(|route| route.name).collect(),
        every_ms: every,
        delay: s.delay,
        color: color(&s.color)?,
        old: false,
    }))
}

/// Writes a time like "25 min" or "1 h 5 min", which all of mantel's languages do.
fn say(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{} min", minutes.max(1)),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// The delay if it matters, and its color.
fn delay(trip: &Trip) -> Option<(String, Color)> {
    let usual = (trip.seconds - trip.delay).max(1) as f64;
    let share = trip.delay as f64 / usual;
    if trip.delay < 60 || share < 0.1 {
        return None;
    }
    let color = if share < 0.35 { 0xffd84d } else { 0xff6b6b };
    Some((format!("+{}", say(trip.delay)), Color::srgb(color)))
}

impl Module for Traffic {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let mut source = self.source.take().expect("this only starts once");
            let every = Duration::from_millis(self.every_ms as u64);
            let name = cx.name.to_owned();
            Fetch::start(cx.name, cx.waker, every, move |_| source.fetch(&name))
        });
        fetch.update(&mut self.old, self.every_ms, cx.now)
    }

    fn view(&self, look: &Look) -> El {
        let Some(fetch) = &self.fetch else {
            return el();
        };
        let Some(Answer { trips, credit }) = &fetch.value else {
            let why = fetch.problem.as_ref();
            return el().children(why.map(|why| problem(look.name, why, look)));
        };
        let h = look.size;
        let write = |what: &str, color: Color| {
            text(what)
                .font(TextStyle::new(h, 500.0).family(look.font))
                .color(color)
                .truncate()
        };
        let lines = self.names.iter().zip(trips).map(|(name, trip)| {
            let time = trip.map_or("–".into(), |trip| say(trip.seconds));
            let late = trip.as_ref().and_then(delay).filter(|_| self.delay);
            row()
                .items_center()
                .gap(h * 0.6)
                .child(write(name, self.color).opacity(0.6).grow(1.0).min_w(0.0))
                .children(late.map(|(late, color)| write(&late, color)))
                .child(write(&time, self.color))
        });
        let lines = col()
            .w(look.width.unwrap_or(h * 16.0))
            .gap(h * 0.55)
            .children(lines)
            .child(
                text(credit)
                    .font(TextStyle::new(h * 0.6, 500.0).family(look.font))
                    .color(self.color.alpha(0.5))
                    .align(look.align),
            );
        if self.old { lines.opacity(0.4) } else { lines }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_short() {
        let said = [0, 89, 90, 3569, 3570, 3600, 3900, 7200].map(say);
        assert_eq!(
            said,
            [
                "1 min",
                "1 min",
                "2 min",
                "59 min",
                "1 h",
                "1 h",
                "1 h 5 min",
                "2 h"
            ]
        );
    }

    #[test]
    fn only_a_delay_that_matters_shows() {
        let late = |minutes: i64, late: i64| {
            let trip = Trip {
                seconds: minutes * 60,
                delay: late * 60,
            };
            delay(&trip).map(|(late, _)| late)
        };
        assert_eq!([late(30, 0), late(60, 5), late(5, 0)], [None, None, None]);
        assert_eq!(late(30, 4).unwrap(), "+4 min");
        assert_eq!(late(100, 70).unwrap(), "+1 h 10 min");
        assert_eq!(late(10, 10).unwrap(), "+10 min");
    }

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |text: &str| build(text.parse().unwrap()).err();
        let start = "key = 'secret'\n";
        let work = "{ name = 'Work', from = [38.8895, -77.0353], to = [39.2904, -76.6122] }";
        let one = format!("{start}routes = [{work}]\n");
        assert_eq!(try_build(&one), None);
        for (bad, says) in [
            (start.to_owned(), "routes"),
            (format!("{start}routes = []"), "routes is empty"),
            (one.replace("secret", "my secret"), "TomTom gave you"),
            (one.replace("38.8895", "98.8895"), "routes"),
            (one.replace("name = 'Work', ", ""), "name"),
            (format!("{one}every = '30s'"), "\"1m\""),
        ] {
            let error = try_build(&bad).unwrap();
            let hides = !error.contains("secret") && !error.contains("98.8895");
            assert!(error.contains(says) && hides, "{error}");
        }
    }
}
