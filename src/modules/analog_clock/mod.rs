//! `[analog-clock]`: a clock with hands.

use super::{
    Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, color, next_change, settings, time_in,
    time_zone, white, yes,
};
use jiff::tz::TimeZone;
use rune::shape::{LineCap, Shape};
use rune::{Align, Color, El, TextStyle, el, text};
use serde::Deserialize;
use std::f32::consts::TAU;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "analog-clock",
    private: &[],
    build,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// Shows the numbers 1 to 12.
    #[serde(default = "yes")]
    numbers: bool,
    /// Another time zone than this machine's, like "Europe/Paris".
    timezone: Option<String>,
    /// The color of the dial, if it has one.
    face: Option<String>,
    #[serde(default = "white")]
    color: String,
}

struct Clock {
    numbers: bool,
    zone: Option<TimeZone>,
    face: Option<Color>,
    color: Color,
    /// The hour and the minute.
    shown: Option<(i8, i8)>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let face = s.face.as_deref().map(color);
    Ok(Box::new(Clock {
        numbers: s.numbers,
        zone: time_zone(s.timezone.as_deref())?,
        face: face.transpose().map_err(|e| format!("face: {e}"))?,
        color: color(&s.color)?,
        shown: None,
    }))
}

/// Where the hands point, as parts of a turn from 12.
fn turns((hour, minute): (i8, i8)) -> (f32, f32) {
    let minute = f32::from(minute) / 60.0;
    ((f32::from(hour % 12) + minute) / 12.0, minute)
}

/// The point that far from the middle of a circle, in the direction of a part of a turn.
fn point(radius: f32, turn: f32, far: f32) -> [f32; 2] {
    let (sin, cos) = (turn * TAU).sin_cos();
    [radius + sin * far, radius - cos * far]
}

impl Clock {
    fn dial(&self, r: f32) -> Shape {
        (0..60).fold(Shape::new(), |shape, minute| {
            let turn = minute as f32 / 60.0;
            let (length, width, strength) = if minute % 5 == 0 {
                (0.09, 0.028, 0.9)
            } else {
                (0.045, 0.014, 0.45)
            };
            let ends = [0.95 - length, 0.95].map(|far| point(r, turn, r * far));
            let color = self.color.alpha(strength);
            shape.line(ends[0], ends[1], r * width, LineCap::Butt, color)
        })
    }

    fn hands(&self, r: f32) -> Shape {
        let (hour, minute) = turns(self.shown.unwrap_or_default());
        let hands = [(hour, 0.5, 0.075), (minute, 0.8, 0.045)];
        let shape = hands
            .iter()
            .fold(Shape::new(), |shape, (turn, length, width)| {
                let (from, to) = (point(r, *turn, r * -0.12), point(r, *turn, r * length));
                shape.line(from, to, r * width, LineCap::Round, self.color)
            });
        let dot = r * 0.065;
        shape.rounded_rect([r - dot, r - dot, dot * 2.0, dot * 2.0], dot, self.color)
    }
}

impl Module for Clock {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        // The hands move once a flip clock beside them is done.
        let now = time_in(&self.zone, cx.now) - Duration::from_millis(OFFSET_MS as u64);
        let shown = (now.hour(), now.minute());
        Update {
            changed: self.shown.replace(shown) != Some(shown),
            wake: Wake::At(next_change(cx.now.timestamp().as_millisecond(), 60_000)),
        }
    }

    fn view(&self, look: &Look) -> El {
        let side = look.size;
        let r = side / 2.0;
        let style = TextStyle::new(r * 0.2, 500.0).family(look.font);
        let numbers = (1..=12).filter(|_| self.numbers).map(|number| {
            let [x, y] = point(r, number as f32 / 12.0, r * 0.7);
            let (w, h) = (r * 0.4, r * 0.3);
            el().absolute(x - w / 2.0, y - h / 2.0)
                .size(w, h)
                .center()
                .child(
                    text(number.to_string())
                        .font(style)
                        .color(self.color)
                        .align(Align::Center),
                )
        });
        let place = || el().absolute(0.0, 0.0).size(side, side);
        let dial = place().shape(self.dial(r));
        let dial = match self.face {
            Some(face) => dial.radius(r).fill(face),
            None => dial,
        };
        el().size(side, side)
            .child(dial)
            .children(numbers)
            .child(place().shape(self.hands(r)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        assert_eq!(try_build(""), None);
        let full = "numbers = false\nface = '#222'\ncolor = '#abc'\ntimezone = 'Asia/Tokyo'";
        assert_eq!(try_build(full), None);
        assert!(try_build("face = 'blue'").unwrap().contains("face"));
        assert!(try_build("seconds = true").unwrap().contains("seconds"));
    }

    #[test]
    fn hands_point_at_the_time() {
        assert_eq!(turns((0, 0)), (0.0, 0.0));
        assert_eq!(turns((12, 0)), (0.0, 0.0));
        assert_eq!(turns((15, 0)), (0.25, 0.0));
        assert_eq!(turns((6, 30)), (6.5 / 12.0, 0.5));
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.001;
        assert!(near(point(100.0, 0.0, 50.0), [100.0, 50.0]));
        assert!(near(point(100.0, 0.25, 50.0), [150.0, 100.0]));
        assert!(near(point(100.0, 0.5, 50.0), [100.0, 150.0]));
    }
}
