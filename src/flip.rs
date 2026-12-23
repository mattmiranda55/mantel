//! Split-flap digits: two static halves, plus two hinged flaps while a digit is changing.

use rune::{Align, Color, El, Live, TextStyle, el, text};
use std::f32::consts::FRAC_PI_2;

/// How long one flip takes, in seconds.
pub const DURATION: f64 = 0.6;

const CARD: &str = "#1c1c1f";
const INK: &str = "#f2f2f2";
const SHADE: f32 = 0.6;

pub struct Digit {
    pub current: char,
    /// The digit being replaced, while a flip is running.
    pub previous: Option<char>,
}

/// Hinge angles shared by every digit that is flipping, updated each frame without a new layout.
pub struct Hinge {
    top: Live<f32>,
    bottom: Live<f32>,
    top_shade: Live<f32>,
    bottom_shade: Live<f32>,
}

impl Hinge {
    pub fn new() -> Self {
        Self {
            top: Live::new(0.0),
            bottom: Live::new(FRAC_PI_2),
            top_shade: Live::new(0.0),
            bottom_shade: Live::new(SHADE),
        }
    }

    /// Moves the flaps to `progress` (0 to 1) through the flip.
    pub fn set(&self, progress: f32) {
        let (top, bottom) = angles(progress);
        self.top.set(top);
        self.bottom.set(bottom);
        self.top_shade.set(shade(top));
        self.bottom_shade.set(shade(bottom));
    }
}

/// The top flap falls toward the viewer for the first half, then the bottom flap lands.
fn angles(progress: f32) -> (f32, f32) {
    let p = progress.clamp(0.0, 1.0);
    let fall = (p * 2.0).min(1.0);
    let land = (p * 2.0 - 1.0).max(0.0);
    (
        -FRAC_PI_2 * fall * fall,
        FRAC_PI_2 * (1.0 - land) * (1.0 - land),
    )
}

/// Flaps darken as they turn edge-on, which separates them from the card behind.
fn shade(angle: f32) -> f32 {
    SHADE * angle.abs() / FRAC_PI_2
}

fn shadow(w: f32, h: f32, opacity: &Live<f32>) -> El {
    el().absolute(0.0, 0.0)
        .size(w, h)
        .fill(Color::BLACK)
        .live_opacity(opacity)
}

#[derive(Clone, Copy)]
enum Half {
    Top,
    Bottom,
}

fn color(hex: &str) -> Color {
    rune::color::hex(hex).unwrap_or(Color::WHITE)
}

fn half(ch: char, which: Half, w: f32, h: f32) -> El {
    let r = h * 0.07;
    let (offset, radii) = match which {
        Half::Top => (0.0, [r, r, 0.0, 0.0]),
        Half::Bottom => (-h / 2.0, [0.0, 0.0, r, r]),
    };
    let glyph = text(ch.to_string())
        .font(TextStyle::new(h * 0.82, 600.0).features("'tnum' 1"))
        .color(color(INK))
        .align(Align::Center)
        .align_y(Align::Center)
        .absolute(0.0, offset)
        .size(w, h);
    el().size(w, h / 2.0)
        .fill(color(CARD))
        .clip_corners(radii)
        .child(glyph)
}

pub fn card(key: &str, digit: &Digit, hinge: &Hinge, shaded: bool, w: f32, h: f32) -> El {
    let below = digit.previous.unwrap_or(digit.current);
    let mut card = el()
        .key(key.to_owned())
        .size(w, h)
        .child(half(digit.current, Half::Top, w, h).absolute(0.0, 0.0))
        .child(half(below, Half::Bottom, w, h).absolute(0.0, h / 2.0));
    if let Some(previous) = digit.previous {
        card = card
            .child(
                half(previous, Half::Top, w, h)
                    .key(format!("{key}/top"))
                    .absolute(0.0, 0.0)
                    .origin(0.5, 1.0)
                    .perspective(h * 3.0)
                    .live_rotate_x(&hinge.top)
                    .children(shaded.then(|| shadow(w, h / 2.0, &hinge.top_shade))),
            )
            .child(
                half(digit.current, Half::Bottom, w, h)
                    .key(format!("{key}/bottom"))
                    .absolute(0.0, h / 2.0)
                    .origin(0.5, 0.0)
                    .perspective(h * 3.0)
                    .live_rotate_x(&hinge.bottom)
                    .children(shaded.then(|| shadow(w, h / 2.0, &hinge.bottom_shade))),
            );
    }
    let seam = (h * 0.008).max(1.0);
    card.child(
        el().absolute(0.0, (h - seam) / 2.0)
            .size(w, seam)
            .fill(Color::BLACK),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flaps_hand_over_at_the_halfway_point() {
        assert_eq!(angles(0.0), (0.0, FRAC_PI_2));
        assert_eq!(angles(0.5), (-FRAC_PI_2, FRAC_PI_2));
        assert_eq!(angles(1.0), (-FRAC_PI_2, 0.0));
        assert_eq!(angles(7.0), angles(1.0));
    }
}
