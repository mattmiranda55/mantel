//! The coasts, lakes, borders and towns of the world, made by `scripts/world.py`, which says how `world.bin` works.

use super::area::{Area, flat};
use std::fmt::Write;

static WORLD: &[u8] = include_bytes!("world.bin");

/// Parts of a degree in the file.
const STEPS: f64 = 400.0;

/// How wide the drawing is in its own units. Its lines are drawn in those.
const WIDTH: f64 = 1000.0;

pub struct Town {
    pub name: &'static str,
    /// From 0 to 1 on both sides of the map.
    pub at: [f64; 2],
}

pub struct Map {
    /// What goes under the rain.
    pub land: String,
    /// What goes over it.
    pub lines: String,
    /// The biggest first.
    pub towns: Vec<Town>,
}

struct Reader(&'static [u8]);

impl Reader {
    fn number(&mut self) -> u32 {
        let mut number = 0;
        for shift in (0..).step_by(7) {
            let (&byte, rest) = self.0.split_first().expect("the file is whole");
            self.0 = rest;
            number |= u32::from(byte & 127) << shift;
            if byte < 128 {
                break;
            }
        }
        number
    }

    fn step(&mut self) -> i32 {
        let number = self.number();
        (number >> 1) as i32 ^ -((number & 1) as i32)
    }

    /// Reads one line into `points`, as longitude and latitude.
    fn line(&mut self, points: &mut Vec<[f64; 2]>) {
        points.clear();
        let (mut x, mut y) = (0, 0);
        for _ in 0..self.number() {
            x += self.step();
            y += self.step();
            points.push([f64::from(x) / STEPS, f64::from(y) / STEPS]);
        }
    }

    fn text(&mut self) -> &'static str {
        let length = self.number() as usize;
        let (text, rest) = self.0.split_at(length);
        self.0 = rest;
        std::str::from_utf8(text).expect("the file is whole")
    }
}

/// The rectangle around a line.
fn around(points: &[[f64; 2]]) -> Area {
    let nothing = Area {
        left: f64::MAX,
        top: f64::MAX,
        right: f64::MIN,
        bottom: f64::MIN,
    };
    points.iter().fold(nothing, |area, [x, y]| Area {
        left: area.left.min(*x),
        top: area.top.min(*y),
        right: area.right.max(*x),
        bottom: area.bottom.max(*y),
    })
}

/// Cuts off the part of a shape that is over one side of the area (Sutherland and Hodgman).
fn cut(shape: &[[f64; 2]], axis: usize, limit: f64, keeps_over: bool) -> Vec<[f64; 2]> {
    let stays = |point: &[f64; 2]| (point[axis] >= limit) == keeps_over;
    let mut kept = Vec::with_capacity(shape.len());
    let Some(mut before) = shape.last() else {
        return kept;
    };
    for point in shape {
        if stays(before) != stays(point) {
            let share = (limit - before[axis]) / (point[axis] - before[axis]);
            kept.push([0, 1].map(|i| before[i] + share * (point[i] - before[i])));
        }
        if stays(point) {
            kept.push(*point);
        }
        before = point;
    }
    kept
}

fn inside(shape: &[[f64; 2]], area: &Area) -> Vec<[f64; 2]> {
    let shape = cut(shape, 0, area.left, true);
    let shape = cut(&shape, 0, area.right, false);
    let shape = cut(&shape, 1, area.top, true);
    cut(&shape, 1, area.bottom, false)
}

/// Draws the part of the world that is in `area`.
pub fn draw(area: &Area) -> Map {
    let height = WIDTH * area.height() / area.width();
    // Shapes are cut where nobody can see their new edge.
    let near = area.wider(0.05);
    let mut file = Reader(WORLD);
    let mut paths: [String; 4] = Default::default();
    let mut line = Vec::new();
    for (layer, path) in paths.iter_mut().enumerate() {
        let mut point = |start: bool, at: [f64; 2]| {
            let [x, y] = area.place(at);
            let letter = if start { 'M' } else { 'L' };
            write!(path, "{letter}{:.1} {:.1}", x * WIDTH, y * height)
                .expect("a string takes everything");
        };
        for _ in 0..file.number() {
            file.line(&mut line);
            let flat: Vec<_> = {
                let ends = around(&line);
                let [left, top] = flat(ends.bottom, ends.left);
                let [right, bottom] = flat(ends.top, ends.right);
                let is_near = [-1.0, 0.0, 1.0].iter().any(|turn| {
                    near.touches(&Area {
                        left: left + turn,
                        top,
                        right: right + turn,
                        bottom,
                    })
                });
                if !is_near {
                    continue;
                }
                line.iter().map(|[x, y]| flat(*y, *x)).collect()
            };
            // The world goes on past its edges in the Pacific.
            for turn in [-1.0, 0.0, 1.0] {
                let turned: Vec<_> = flat.iter().map(|[x, y]| [x + turn, *y]).collect();
                if !near.touches(&around(&turned)) {
                    continue;
                }
                if layer < 2 {
                    for (i, at) in inside(&turned, &near).into_iter().enumerate() {
                        point(i == 0, at);
                    }
                } else {
                    let mut goes_on = false;
                    for pair in turned.windows(2) {
                        if !near.touches(&around(pair)) {
                            goes_on = false;
                            continue;
                        }
                        if !goes_on {
                            point(true, pair[0]);
                        }
                        point(false, pair[1]);
                        goes_on = true;
                    }
                }
            }
        }
    }
    let towns = (0..file.number()).filter_map(|_| {
        let [longitude, latitude] = [file.step(), file.step()].map(|part| f64::from(part) / STEPS);
        let name = file.text();
        let [x, y] = flat(latitude, longitude);
        [-1.0, 0.0, 1.0].iter().find_map(|turn| {
            let at = area.place([x + turn, y]);
            let shows = at.iter().all(|part| (0.0..1.0).contains(part));
            shows.then_some(Town { name, at })
        })
    });
    let towns = towns.collect();
    let [land, lakes, borders, states] = paths;
    let start =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {height:.1}">"#);
    Map {
        land: format!(
            r##"{start}<rect width="100%" height="100%" fill="#11151c"/><path fill="#2a2d33" fill-rule="evenodd" d="{land}"/><path fill="#11151c" fill-rule="evenodd" d="{lakes}"/></svg>"##
        ),
        lines: format!(
            r##"{start}<g fill="none" stroke="#fff" stroke-linejoin="round" stroke-width="2"><path stroke-opacity=".45" d="{land}{lakes}"/><path stroke-opacity=".6" stroke-width="3" d="{borders}"/><path stroke-opacity=".35" d="{states}"/></g></svg>"##
        ),
        towns,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn towns(latitude: f64, longitude: f64) -> Vec<&'static str> {
        let map = draw(&Area::around(latitude, longitude, 300.0, 1.0));
        map.towns.iter().map(|town| town.name).collect()
    }

    #[test]
    fn the_file_holds_the_world() {
        assert_eq!(
            towns(38.8895, -77.0353)[..2],
            ["Washington, D.C.", "Baltimore"]
        );
        assert_eq!(towns(48.8584, 2.2945)[0], "Paris");
        // On both sides of where the days change.
        for longitude in [179.9, -179.9] {
            assert!(towns(-16.5, longitude).contains(&"Labasa"), "{longitude}");
        }
        // Even the whole world can be drawn, and places without anything near.
        draw(&Area::around(0.0, 0.0, 40_000.0, 1.0));
        for latitude in [-60.0, -40.0, 79.0] {
            assert!(towns(latitude, -120.0).is_empty());
        }
    }

    #[test]
    fn shapes_are_cut_at_the_edge() {
        let area = Area {
            left: 0.0,
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
        };
        let shape = [[-1.0, 0.5], [0.5, 0.5], [0.5, 2.0], [-1.0, 2.0]];
        let cut = inside(&shape, &area);
        assert_eq!(cut.len(), 4);
        assert_eq!(
            around(&cut),
            Area {
                right: 0.5,
                top: 0.5,
                ..area
            }
        );
        assert!(inside(&shape, &area.wider(0.0)).len() == 4);
        // All around it, and nowhere near.
        let all = [[-1.0, -1.0], [2.0, -1.0], [2.0, 2.0], [-1.0, 2.0]];
        assert_eq!(around(&inside(&all, &area)), area);
        let far = all.map(|[x, y]| [x + 9.0, y]);
        assert!(inside(&far, &area).is_empty());
    }
}
