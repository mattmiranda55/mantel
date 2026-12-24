//! `[radar]`: a map of the rain and snow around a place.

mod area;
mod frames;
mod rainviewer;
mod weather_gov;
mod world;

use super::drawing::Drawing;
use super::fetch::Fetch;
use super::images::ratio;
use super::{
    Kind, Look, Module, Poll, Update, Wake, calm, clock_format, problem, settings, shadowed,
    twelve, yes,
};
use crate::sun::Place;
use area::Area;
use frames::{Frame, Radar};
use jiff::{Timestamp, ZonedDateTime};
use rune::{Color, El, TextStyle, el, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;
use world::{Map, Town};

pub const KIND: Kind = Kind {
    name: "radar",
    private: &["latitude", "longitude"],
    build,
};

const EVERY: Duration = Duration::from_secs(5 * 60);

/// How long each picture of the last hour stays, and the newest.
const STAY_MS: i64 = 1_000;
const NEWEST_STAYS_MS: i64 = 5_000;

/// The rain fades once it is this old, because it is somewhere else by now.
const OLD_AFTER_MS: i64 = 30 * 60_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    source: Source,
    /// How far it is from the left side of the map to the right.
    #[serde(default = "a_region")]
    across: String,
    #[serde(default = "square")]
    shape: String,
    /// Goes through the last hour, again and again.
    #[serde(default, rename = "loop")]
    loops: bool,
    #[serde(default = "yes")]
    towns: bool,
    /// Shows when the picture is from.
    #[serde(default = "yes")]
    time: bool,
    #[serde(default = "twelve")]
    hours: u8,
}

fn a_region() -> String {
    "300 km".into()
}

fn square() -> String {
    "1:1".into()
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
enum Source {
    #[default]
    #[serde(rename = "weather.gov")]
    WeatherGov,
    #[serde(rename = "rainviewer")]
    RainViewer,
}

struct Shown {
    at: Timestamp,
    parts: Vec<(Area, Drawing)>,
}

struct RainMap {
    radar: Option<Box<dyn Radar>>,
    fetch: Option<Fetch<Vec<Frame>>>,
    area: Area,
    shape: f32,
    /// The drawings of the map, which are made at the first poll.
    map: Option<Map>,
    land: Option<[Drawing; 2]>,
    frames: Vec<Shown>,
    /// Which of them is on the screen.
    shown: usize,
    turns_at: i64,
    old: bool,
    loops: bool,
    towns: bool,
    time_format: Option<&'static str>,
    credit: Option<&'static str>,
    now: ZonedDateTime,
}

/// Reads a distance like "300 km" or "200 miles" in kilometers.
fn kilometers(distance: &str) -> Option<f64> {
    let distance = distance.trim();
    let end = distance.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let (number, unit) = distance.split_at(end);
    let unit = match unit.trim() {
        "km" => 1.0,
        "mi" | "miles" => 1.609_344,
        _ => return None,
    };
    let distance = number.parse::<f64>().ok()? * unit;
    (50.0..=3000.0).contains(&distance).then_some(distance)
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    Place::new(s.latitude, s.longitude)?;
    if s.latitude.abs() > 80.0 {
        return Err("latitude is too close to a pole for a map".into());
    }
    let across = kilometers(&s.across).ok_or(format!(
        "across is {:?}, but has to look like \"300 km\" or \"200 miles\", from 50 to 3000 km",
        s.across
    ))?;
    let shape = ratio(&s.shape)
        .filter(|shape| (0.25..=4.0).contains(shape))
        .ok_or(format!(
            "shape is {:?}, but has to look like \"16:9\"",
            s.shape
        ))?;
    let area = Area::around(s.latitude, s.longitude, across, shape.into());
    let radar: Box<dyn Radar> = match s.source {
        Source::WeatherGov => Box::new(weather_gov::Source::new(
            s.latitude,
            s.longitude,
            across,
            area,
        )?),
        Source::RainViewer => Box::new(rainviewer::Source::new(&area)),
    };
    let time_format = clock_format(s.hours)?;
    Ok(Box::new(RainMap {
        radar: Some(radar),
        fetch: None,
        area,
        shape,
        map: Some(world::draw(&area)),
        land: None,
        frames: Vec::new(),
        shown: 0,
        turns_at: 0,
        old: false,
        loops: s.loops,
        towns: s.towns,
        time_format: s.time.then_some(time_format),
        credit: (s.source == Source::RainViewer).then_some("RainViewer.com"),
        now: ZonedDateTime::default(),
    }))
}

impl RainMap {
    /// Takes over new pictures, and keeps the ones it already drew.
    fn take(&mut self, cx: &Poll) {
        let fetch = self.fetch.as_ref().expect("the first poll starts it");
        let new = fetch.value.as_deref().unwrap_or_default();
        let mut old = std::mem::take(&mut self.frames);
        self.frames = new
            .iter()
            .map(|frame| {
                if let Some(index) = old.iter().position(|old| old.at == frame.at) {
                    return old.swap_remove(index);
                }
                let parts = frame.parts.iter();
                let draw =
                    |part: &frames::Part| (part.area, Drawing::new(part.picture.clone(), cx.waker));
                Shown {
                    at: frame.at,
                    parts: parts.map(draw).collect(),
                }
            })
            .collect();
        self.shown = self.frames.len().saturating_sub(1);
        self.turns_at = 0;
    }

    /// Goes to the next picture if it is time. Returns whether it did.
    fn turn(&mut self, now_ms: i64) -> bool {
        if !self.loops || self.frames.len() < 2 || now_ms < self.turns_at {
            return false;
        }
        let starts = self.turns_at == 0;
        if !starts {
            self.shown = (self.shown + 1) % self.frames.len();
        }
        let newest = self.shown + 1 == self.frames.len();
        let stays = if newest { NEWEST_STAYS_MS } else { STAY_MS };
        self.turns_at = calm(now_ms + stays);
        !starts
    }
}

/// Chooses the towns to name, so that their names have room. The map is `w` wide and `h` high.
fn choose(towns: &[Town], [w, h]: [f32; 2], letters: f32) -> Vec<&Town> {
    let mut chosen: Vec<(&Town, [f32; 4])> = Vec::new();
    for town in towns {
        let [x, y] = town.at.map(|part| part as f32);
        let half = (town.name.chars().count() as f32 * letters * 0.3).max(letters);
        let edges = [
            x * w - half,
            y * h - letters * 1.6,
            x * w + half,
            y * h + letters * 0.8,
        ];
        let [left, top, right, bottom] = edges;
        // The bottom has the time and whose radar it is.
        let fits = left > 0.0 && top > 0.0 && right < w && bottom < h - letters * 1.8;
        let free = chosen.iter().all(|(_, other)| {
            right < other[0] || other[2] < left || bottom < other[1] || other[3] < top
        });
        if fits && free {
            chosen.push((town, edges));
        }
        if chosen.len() == 12 {
            break;
        }
    }
    chosen.into_iter().map(|(town, _)| town).collect()
}

impl Module for RainMap {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let radar = self.radar.take().expect("this only starts once");
            let (loops, mut before) = (self.loops, Vec::new());
            Fetch::start(cx.name, cx.waker, EVERY, move |_| {
                before = frames::look(&*radar, loops, &before)?;
                Ok(before.clone())
            })
        });
        let heard = fetch.listen();
        self.now = cx.now.clone();
        let now_ms = cx.now.timestamp().as_millisecond();
        if heard {
            self.take(cx);
        }
        let turned = self.turn(now_ms);
        let map = self.map.as_ref().expect("build draws it");
        self.land.get_or_insert_with(|| {
            [&map.land, &map.lines].map(|svg| Drawing::new(svg.clone().into_bytes(), cx.waker))
        });
        let newest = self.frames.last().map(|frame| frame.at.as_millisecond());
        let old_at = newest.map(|at| calm(at + OLD_AFTER_MS));
        let old = old_at.is_some_and(|at| at <= now_ms);
        let aged = std::mem::replace(&mut self.old, old) != old;
        let turns_at = (self.turns_at > 0).then_some(self.turns_at);
        let wake = [old_at.filter(|_| !old), turns_at]
            .into_iter()
            .flatten()
            .min();
        Update {
            changed: heard || turned || aged,
            wake: wake.map_or(Wake::Never, Wake::At),
        }
    }

    /// It starts with the newest again.
    fn hide(&mut self) {
        self.shown = self.frames.len().saturating_sub(1);
        self.turns_at = 0;
    }

    fn view(&self, look: &Look) -> El {
        let h = look.size;
        let size @ [w, _] = [h * self.shape, h];
        let Some([land, lines]) = &self.land else {
            return el().size(w, h);
        };
        let map = || {
            el().size(w, h)
                .clip_rounded(h * 0.03)
                .child(land.view(size, look.scale).absolute(0.0, 0.0))
        };
        let why = self.fetch.as_ref().and_then(|fetch| fetch.problem.as_ref());
        if let Some(why) = why.filter(|_| self.frames.is_empty()) {
            let why = problem(look.name, why, look).w(w * 0.8);
            return map().center().child(why);
        }
        let letters = (h * 0.032).max(look.screen_w * 0.008);
        let write = |what: String| {
            let words = text(what)
                .nowrap()
                .font(TextStyle::new(letters, 500.0).family(look.font))
                .color(Color::WHITE);
            shadowed(words, letters * 2.0)
        };
        let draw = |(area, picture): &(Area, Drawing)| {
            let [left, top] = self
                .area
                .place([area.left, area.top])
                .map(|part| part as f32);
            let wide = (area.width() / self.area.width()) as f32;
            let high = (area.height() / self.area.height()) as f32;
            picture
                .view([w * wide, h * high], look.scale)
                .absolute(w * left, h * top)
        };
        // Each picture starts to load the first time that it is asked for.
        let mut frames = self
            .frames
            .iter()
            .map(|frame| frame.parts.iter().map(draw).collect());
        let rain: Vec<El> = frames.by_ref().nth(self.shown).unwrap_or_default();
        frames.for_each(drop);
        let shown = self.frames.get(self.shown);
        let rain = el()
            .absolute(0.0, 0.0)
            .size(w, h)
            .opacity(if self.old { 0.25 } else { 0.75 })
            .children(rain);
        let towns = if self.towns {
            let map = self.map.as_ref().expect("build draws it");
            choose(&map.towns, size, letters)
        } else {
            Vec::new()
        };
        let towns = towns.into_iter().flat_map(|town| {
            let [x, y] = town.at.map(|part| part as f32);
            let dot = letters * 0.25;
            [
                el().absolute(w * x - dot / 2.0, h * y - dot / 2.0)
                    .size(dot, dot)
                    .radius(dot / 2.0)
                    .fill(Color::WHITE),
                el().absolute(w * x, h * y - letters * 0.85)
                    .size(0.0, 0.0)
                    .center()
                    .child(write(town.name.into())),
            ]
        });
        let dot = letters * 0.7;
        let here = el()
            .absolute((w - dot) / 2.0, (h - dot) / 2.0)
            .size(dot, dot)
            .radius(dot / 2.0)
            .fill(Color::srgb(0xff453a))
            .border(letters * 0.12, Color::WHITE);
        let at = shown.zip(self.time_format).map(|(frame, format)| {
            let at = frame.at.to_zoned_datetime(self.now.time_zone().clone());
            write(look.words.time(format, &at)).absolute(letters, h - letters * 2.2)
        });
        let credit = self.credit.map(|credit| {
            el().absolute(0.0, h - letters * 2.2)
                .w(w - letters)
                .justify_end()
                .child(write(credit.into()).opacity(0.7))
        });
        map()
            .child(rain)
            .child(lines.view(size, look.scale).absolute(0.0, 0.0))
            .children(towns)
            .child(here)
            .children(at)
            .children(credit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_are_read() {
        for (text, km) in [
            ("300 km", 300.0),
            ("300km", 300.0),
            (" 100 miles", 160.934_4),
            ("50.5 km", 50.5),
        ] {
            assert_eq!(kilometers(text), Some(km), "{text}");
        }
        for bad in [
            "", "300", "km", "-300 km", "49 km", "3001 km", "3 m", "1.2.3 km", "300 kmh",
        ] {
            assert_eq!(kilometers(bad), None, "{bad}");
        }
    }

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |more: &str| build(more.parse().unwrap()).err();
        let washington = "latitude = 38.8895\nlongitude = -77.0353\n";
        let paris = "latitude = 48.8584\nlongitude = 2.2945\n";
        assert_eq!(try_build(washington), None);
        assert_eq!(try_build(&format!("{paris}source = 'rainviewer'")), None);
        for (bad, says) in [
            (paris, "rainviewer"),
            (&format!("{washington}across = '5 km'"), "across"),
            (&format!("{washington}shape = '9:1'"), "shape"),
            (&format!("{washington}hours = 13"), "hours"),
            ("latitude = 85\nlongitude = 0", "pole"),
            ("latitude = 95\nlongitude = 0", "latitude goes"),
        ] {
            let error = try_build(bad).unwrap();
            assert!(error.contains(says), "{error}");
        }
    }

    #[test]
    fn names_have_room() {
        let town = |name, x, y| Town { name, at: [x, y] };
        let towns = [
            town("Big", 0.5, 0.5),
            town("Suburb", 0.52, 0.5),
            town("Far", 0.2, 0.2),
            town("At the edge", 0.99, 0.5),
            town("Under the time", 0.3, 0.98),
        ];
        let names: Vec<_> = choose(&towns, [500.0, 500.0], 16.0)
            .iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, ["Big", "Far"]);
    }
}
