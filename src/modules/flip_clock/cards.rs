//! Split-flap digits, drawn as images so that a flip needs no offscreen layers.

use crate::modules::Look;
use rune::{
    Align, Color, El, Family, Image, ImageCache, Live, Pixels, TextStyle, Tx, Waker, el, row, text,
};
use std::cell::RefCell;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

/// How long one flip takes, in seconds.
pub const DURATION: f64 = 0.6;

/// Red, green and blue.
const CARD: [u8; 3] = [0x1c, 0x1c, 0x1f];
const INK: &str = "#f2f2f2";
const SHADE: f32 = 0.6;
/// Rune skips flaps with no height or shadow, and then redraws far more than the card when they come
/// back. This much of either can't be seen, because the seam covers a flap this short.
const LEAST: f32 = 0.004;

/// Names a clock's sheet of digits, which no two clocks can share.
fn sheet_key(name: &str) -> String {
    format!("{name}/faces")
}

pub struct Digit {
    pub current: char,
    /// The digit being replaced, while a flip is running.
    pub previous: Option<char>,
}

/// Flap heights and shading shared by every flipping digit, updated each frame without a new layout.
pub struct Hinge {
    top: Live<f32>,
    bottom: Live<f32>,
    /// Colours of the flaps, and of the shadows over the digits on them.
    top_card: Live<Color>,
    bottom_card: Live<Color>,
    top_shade: Live<Color>,
    bottom_shade: Live<Color>,
}

impl Hinge {
    pub fn new() -> Self {
        Self {
            top: Live::new(1.0),
            bottom: Live::new(0.0),
            top_card: Live::new(card_color(0.0)),
            bottom_card: Live::new(card_color(FRAC_PI_2)),
            top_shade: Live::new(shade(0.0)),
            bottom_shade: Live::new(shade(FRAC_PI_2)),
        }
    }

    /// Moves the flaps to `progress` (0 to 1) through the flip.
    pub fn set(&self, progress: f32) {
        let (top, bottom) = angles(progress);
        self.top.set(height(top));
        self.bottom.set(height(bottom));
        self.top_card.set(card_color(top));
        self.bottom_card.set(card_color(bottom));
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

/// How tall a flap turned to `angle` looks from the front, as a fraction of its full height.
fn height(angle: f32) -> f32 {
    angle.cos().max(LEAST)
}

/// Flaps darken as they turn edge-on, which separates them from the card behind.
fn darkness(angle: f32) -> f32 {
    (SHADE * angle.abs() / FRAC_PI_2).max(LEAST)
}

fn shade(angle: f32) -> Color {
    Color::BLACK.alpha(darkness(angle))
}

/// The card under the same shadow as `shade`, already mixed.
fn card_color(angle: f32) -> Color {
    let [r, g, b] = CARD.map(|c| (c as f32 * (1.0 - darkness(angle))).round() as u8);
    color(&format!("#{r:02x}{g:02x}{b:02x}"))
}

#[derive(Clone, Copy)]
enum Half {
    Top,
    Bottom,
}

fn color(hex: &str) -> Color {
    rune::color::hex(hex).unwrap_or(Color::WHITE)
}

fn radius(h: f32) -> f32 {
    h * 0.07
}

fn corners(which: Half, h: f32) -> [f32; 4] {
    let r = radius(h);
    match which {
        Half::Top => [r, r, 0.0, 0.0],
        Half::Bottom => [0.0, 0.0, r, r],
    }
}

/// The largest style whose digits all fit on a card.
fn digit_style(font: Family, w: f32, h: f32) -> TextStyle {
    let style = TextStyle::new(h * 0.82, 600.0)
        .features("'tnum' 1")
        .family(font);
    let widest = ('0'..='9')
        .map(|ch| rune::text::measure(&ch.to_string(), &[], style, None).0)
        .fold(0.0, f32::max);
    let fits = (w * 0.9 / widest).min(1.0);
    TextStyle {
        size: style.size * fits,
        ..style
    }
}

/// A digit drawn as text in the middle of a card.
fn glyph(ch: char, style: TextStyle, w: f32, h: f32) -> El {
    text(ch.to_string())
        .font(style)
        .color(color(INK))
        .align(Align::Center)
        .align_y(Align::Center)
        .size(w, h)
}

/// Rounds a card to whole device pixels, with an even height so that both halves are whole too.
pub fn card_size(w: f32, h: f32, scale: f32) -> (f32, f32) {
    let whole = |points: f32| (points * scale).round().max(1.0) / scale;
    (whole(w), whole(h / 2.0) * 2.0)
}

/// Pictures of both halves of every digit, captured from a sheet that is drawn once per card size.
///
/// The Pi draws pictures far more slowly than plain rectangles, so each one covers only its digit.
#[derive(Clone, Default)]
pub struct Faces(Rc<RefCell<Sheet>>);

#[derive(Default)]
struct Sheet {
    /// What the view last asked for.
    wanted: Option<Cards>,
    captured: Option<Cards>,
    capturing: bool,
    /// Top then bottom for each digit, 0 to 9.
    halves: Vec<Face>,
}

/// Card size in points, display scale and font.
type Cards = ([f32; 3], Family);

struct Face {
    picture: Image,
    /// Left, top, width and height in points, from the top left of its half of the card.
    area: [f32; 4],
}

impl Faces {
    /// The digits to capture, which the view has to include until `poll` has captured them.
    pub fn sheet(&self, look: &Look, w: f32, h: f32) -> Option<El> {
        let mut sheet = self.0.borrow_mut();
        sheet.wanted = Some(([w, h, look.scale], look.font));
        if sheet.captured == sheet.wanted {
            return None;
        }
        let style = digit_style(look.font, w, h);
        let digits = ('0'..='9').map(|ch| {
            el().size(w, h)
                .fill(card_color(0.0))
                .child(glyph(ch, style, w, h).absolute(0.0, 0.0))
        });
        // Far above any window: a capture ignores where its element is.
        Some(
            row()
                .key(sheet_key(look.name))
                .absolute(0.0, -10_000.0)
                .size(w * 10.0, h)
                .children(digits),
        )
    }

    /// Captures the sheet if the card size changed. Returns whether it is still waiting for one.
    pub fn poll(&self, name: &str, tx: &mut Tx, waker: &Waker) -> bool {
        let mut sheet = self.0.borrow_mut();
        if sheet.wanted.is_some() && sheet.captured == sheet.wanted {
            return false;
        }
        if let (Some(cards), false) = (sheet.wanted, sheet.capturing) {
            sheet.capturing = true;
            let faces = self.clone();
            let cache = ImageCache::new(waker.clone());
            tx.capture_subtree_erased(sheet_key(name), move |_, result, _| {
                let picture = match result {
                    Ok(picture) => picture,
                    // The clock left the screen. The next view asks again.
                    Err(e) if e.starts_with("no mounted element") => {
                        let mut sheet = faces.0.borrow_mut();
                        sheet.wanted = None;
                        sheet.capturing = false;
                        return;
                    }
                    Err(e) => crate::fail(&format!("digits: {e}")),
                };
                let Some((w, h, rgba)) = picture.to_rgba() else {
                    crate::fail("digits: the capture has no pixels");
                };
                let mut sheet = faces.0.borrow_mut();
                // Rune draws decoded images with a much cheaper shader than raw pixels.
                let decode = |(half, area): (Pixels, [u32; 4])| match half.to_png() {
                    Ok(png) => Face {
                        picture: cache.load(png),
                        area: area.map(|pixels| pixels as f32 / cards.0[2]),
                    },
                    Err(e) => crate::fail(&format!("digits: {e}")),
                };
                let halves = cut(w, h, &rgba).into_iter().map(decode).collect();
                sheet.halves = halves;
                sheet.captured = Some(cards);
                sheet.capturing = false;
            });
        }
        // Rune looks for a finished capture on this wake, but not on a timer.
        waker();
        true
    }

    /// Half a digit and an empty element that covers it, both placed on the card, or nothing until
    /// the first capture.
    fn face(&self, ch: char, which: Half, card_h: f32) -> Option<(El, El)> {
        let digit = ch.to_digit(10).expect("only digits flip") as usize;
        let (index, half_y) = match which {
            Half::Top => (digit * 2, 0.0),
            Half::Bottom => (digit * 2 + 1, card_h / 2.0),
        };
        let sheet = self.0.borrow();
        let face = sheet.halves.get(index)?;
        let [x, y, w, h] = face.area;
        let place = || el().absolute(x, half_y + y).size(w, h);
        Some((place().pixels(face.picture.pixels()), place()))
    }
}

/// Cuts a sheet of ten cards into the halves of each digit, in the order `Sheet::halves` holds
/// them, each with its area in its half of the card.
fn cut(width: u32, height: u32, rgba: &[u8]) -> Vec<(Pixels, [u32; 4])> {
    let (w, h) = (width / 10, height / 2);
    let raw = |x: u32, y: u32| {
        let start = ((y * width + x) * 4) as usize;
        &rgba[start..start + 4]
    };
    let paper = raw(0, 0);
    // Fonts place digits at different heights, so the hinge goes through the middle of the ink.
    let inked = |&y: &u32| (0..width).any(|x| raw(x, y) != paper);
    let top = (0..height).find(inked).unwrap_or(0);
    let bottom = (0..height).rfind(inked).map_or(height, |y| y + 1);
    let shift = (top + bottom) as i32 / 2 - h as i32;
    let pixel = |x: u32, y: u32| {
        y.checked_add_signed(shift)
            .filter(|y| *y < height)
            .map_or(paper, |y| raw(x, y))
    };
    let mut halves = Vec::with_capacity(20);
    for digit in 0..10 {
        let column = |x: u32| digit * w + x;
        for (half_y, which) in [(0, Half::Top), (h, Half::Bottom)] {
            let inked_column = |&x: &u32| (0..h).any(|y| pixel(column(x), half_y + y) != paper);
            let inked_row = |&y: &u32| (0..w).any(|x| pixel(column(x), half_y + y) != paper);
            let left = (0..w).find(inked_column).unwrap_or(0);
            let right = (0..w).rfind(inked_column).map_or(w, |x| x + 1);
            // Both halves reach the hinge, because the flaps squash toward it.
            let (top, bottom) = match which {
                Half::Top => ((0..h).find(inked_row).unwrap_or(0), h),
                Half::Bottom => (0, (0..h).rfind(inked_row).map_or(h, |y| y + 1)),
            };
            let picture = (top..bottom)
                .flat_map(|y| (left..right).map(move |x| (x, y)))
                .flat_map(|(x, y)| pixel(column(x), half_y + y))
                .copied()
                .collect();
            let area = [left, top, right - left, bottom - top];
            halves.push((Pixels::from_rgba(area[2], area[3], picture), area));
        }
    }
    halves
}

pub fn card(key: &str, digit: &Digit, hinge: &Hinge, faces: &Faces, w: f32, h: f32) -> El {
    let below = digit.previous.unwrap_or(digit.current);
    let mut card = el()
        .key(key.to_owned())
        .size(w, h)
        .radius(radius(h))
        .fill(card_color(0.0));
    for (ch, which) in [(digit.current, Half::Top), (below, Half::Bottom)] {
        card = card.children(faces.face(ch, which, h).map(|(face, _)| face));
    }
    if let Some(previous) = digit.previous {
        let top = (&hinge.top, &hinge.top_card, &hinge.top_shade);
        let bottom = (&hinge.bottom, &hinge.bottom_card, &hinge.bottom_shade);
        for (name, ch, which, (height, card_color, shade)) in [
            ("top", previous, Half::Top, top),
            ("bottom", digit.current, Half::Bottom, bottom),
        ] {
            let (y, hinge_y) = match which {
                Half::Top => (0.0, 1.0),
                Half::Bottom => (h / 2.0, 0.0),
            };
            // `live_h_frac` leaves children at full height, so every part of a flap has its own.
            let squash = |part: &str, piece: El| {
                piece
                    .key(format!("{key}/{name}/{part}"))
                    .origin(0.5, hinge_y)
                    .live_h_frac(height)
            };
            let flap = el()
                .absolute(0.0, y)
                .size(w, h / 2.0)
                .corners(corners(which, h))
                .live_fill(card_color);
            card = card.child(squash("card", flap));
            if let Some((face, cover)) = faces.face(ch, which, h) {
                card = card
                    .child(squash("digit", face))
                    .child(squash("shade", cover.live_fill(shade)));
            }
        }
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

    #[test]
    fn cards_land_on_whole_pixels() {
        let (w, h) = card_size(100.3, 145.7, 1.5);
        assert_eq!((w * 1.5, h * 1.5), (150.0, 218.0));
    }

    #[test]
    fn a_sheet_is_cut_down_to_the_ink_of_each_digit() {
        // Cards of 4x6 pixels, each with one column of ink four rows high, one row too low.
        let (width, height) = (40, 6);
        let ink = |x: u32, y: u32| x % 4 == 2 && y >= 2;
        let rgba: Vec<u8> = (0..width * height)
            .map(|i| (i % width, i / width))
            .flat_map(|(x, y)| [if ink(x, y) { 100 + (x / 4) as u8 } else { 0 }, 0, 0, 255])
            .collect();
        let halves = cut(width, height, &rgba);
        assert_eq!(halves.len(), 20);
        for (i, (picture, area)) in halves.iter().enumerate() {
            assert_eq!(
                *area,
                if i % 2 == 0 {
                    [2, 1, 1, 2]
                } else {
                    [2, 0, 1, 2]
                }
            );
            let expected = [100 + (i / 2) as u8, 0, 0, 255].repeat(2);
            assert_eq!(picture.to_rgba(), Some((1, 2, expected)));
        }
    }
}
