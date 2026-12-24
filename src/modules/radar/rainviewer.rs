//! The radar of RainViewer, which needs no key and covers the places in the world that have one. It is free for
//! personal and educational use, and asks for its name on the screen.

use super::area::Area;
use super::frames::{Moment, Part, Radar, picture};
use crate::modules::fetch;
use jiff::Timestamp;
use serde::Deserialize;
use ureq::Agent;

const LIST: &str = "https://api.rainviewer.com/public/weather-maps.json";
const HOST: &str = "rainviewer.com";

/// The closest that its tiles go.
const CLOSEST: u32 = 7;

pub struct Source {
    agent: Agent,
    tiles: Vec<Tile>,
}

struct Tile {
    zoom: u32,
    x: i64,
    y: i64,
    area: Area,
}

#[derive(Deserialize)]
struct Reply {
    host: String,
    radar: Pictures,
}

#[derive(Deserialize)]
struct Pictures {
    past: Vec<Past>,
}

#[derive(Deserialize)]
struct Past {
    time: i64,
    path: String,
}

impl Source {
    pub fn new(area: &Area) -> Self {
        Self {
            agent: fetch::agent(),
            tiles: tiles(area),
        }
    }
}

impl Radar for Source {
    fn moments(&self) -> Result<Vec<Moment>, String> {
        let text = fetch::text(&self.agent, LIST)
            .map_err(|e| format!("cannot get the radar from {HOST}: {e}"))?;
        moments(&text).ok_or(format!(
            "{HOST} doesn't say when its radar pictures are from"
        ))
    }

    fn parts(&self, moment: &Moment) -> Result<Vec<Part>, String> {
        let parts = self.tiles.iter().map(|tile| {
            let Tile { zoom, x, y, area } = tile;
            // In its only colors, smooth, and with snow in colors of its own.
            let link = format!("{}/512/{zoom}/{x}/{y}/2/1_1.png", moment.name);
            Ok(Part {
                area: *area,
                picture: picture(&self.agent, &link, HOST)?,
            })
        });
        parts.collect()
    }
}

fn moments(text: &str) -> Option<Vec<Moment>> {
    let reply: Reply = serde_json::from_str(text).ok()?;
    if !reply.host.starts_with("https://") {
        return None;
    }
    let moments = reply.radar.past.iter().map(|past| {
        Some(Moment {
            at: Timestamp::from_second(past.time).ok()?,
            name: format!("{}{}", reply.host, past.path),
        })
    });
    let moments: Vec<_> = moments.collect::<Option<_>>()?;
    (!moments.is_empty()).then_some(moments)
}

/// The tiles that cover the area, about two next to each other.
fn tiles(area: &Area) -> Vec<Tile> {
    let zoom = (1.0 / area.width()).log2().floor() + 1.0;
    let zoom = (zoom.max(0.0) as u32).min(CLOSEST);
    let count = 1_i64 << zoom;
    let wide = 1.0 / count as f64;
    let first = |edge: f64| (edge / wide).floor() as i64;
    let last = |edge: f64| (edge / wide).ceil() as i64;
    let rows = first(area.top).max(0)..last(area.bottom).min(count);
    let tiles = rows.flat_map(|y| {
        (first(area.left)..last(area.right)).map(move |x| Tile {
            zoom,
            // The world goes on past its edges in the Pacific.
            x: x.rem_euclid(count),
            y,
            area: Area {
                left: x as f64 * wide,
                top: y as f64 * wide,
                right: (x + 1) as f64 * wide,
                bottom: (y + 1) as f64 * wide,
            },
        })
    });
    tiles.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_has_the_times() {
        let list = |host: &str| {
            format!(
                r#"{{"host": "{host}", "radar": {{"past": [{{"time": 1798112400, "path": "/v2/radar/a"}}]}}}}"#
            )
        };
        let found = moments(&list("https://tiles.test")).unwrap();
        assert_eq!(found[0].name, "https://tiles.test/v2/radar/a");
        assert_eq!(found[0].at.as_second(), 1_798_112_400);
        for bad in [
            "",
            "{}",
            &list("http://tiles.test"),
            r#"{"host": "https://a", "radar": {"past": []}}"#,
        ] {
            assert!(moments(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn tiles_cover_the_area() {
        for (latitude, longitude) in [(48.8584, 2.2945), (-17.5, 179.9), (0.0, 0.0), (70.0, 25.0)] {
            for (across, shape) in [(50.0, 1.0), (300.0, 1.0), (300.0, 3.0), (3000.0, 0.5)] {
                let area = Area::around(latitude, longitude, across, shape);
                let tiles = tiles(&area);
                assert!(
                    (1..=16).contains(&tiles.len()),
                    "{} at {across}",
                    tiles.len()
                );
                let edge = |get: fn(&Area) -> f64, pick: fn(f64, f64) -> f64| {
                    tiles
                        .iter()
                        .map(|tile| get(&tile.area))
                        .reduce(pick)
                        .unwrap()
                };
                assert!(edge(|a| a.left, f64::min) <= area.left);
                assert!(edge(|a| a.top, f64::min) <= area.top);
                assert!(edge(|a| a.right, f64::max) >= area.right);
                assert!(edge(|a| a.bottom, f64::max) >= area.bottom);
                assert!(
                    tiles
                        .iter()
                        .all(|t| t.zoom <= CLOSEST && (0..1 << t.zoom).contains(&t.x))
                );
            }
        }
        let paris = tiles(&Area::around(48.8584, 2.2945, 50.0, 1.0));
        assert_eq!((paris[0].zoom, paris[0].x, paris[0].y), (7, 64, 43));
    }
}
