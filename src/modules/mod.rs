//! What mantel can show. Each module has a folder here and a section in the config.
//!
//! To add one, make its folder, export a `KIND` from it and list that in `KINDS`.

pub mod date;
mod fetch;
pub mod flip_clock;
pub mod images;
pub mod news;
pub mod weather;

use jiff::SignedDuration;
use rune::{Align, Color, El, Family, TextStyle, Tx, Waker, text};
use serde::de::DeserializeOwned;
use toml::Table;

pub const KINDS: &[Kind] = &[
    flip_clock::KIND,
    date::KIND,
    weather::KIND,
    news::KIND,
    images::KIND,
];

pub struct Kind {
    /// Its name in `enabled`, and the name of its section.
    pub name: &'static str,
    /// Settings that `mantel config export` hides, such as keys and locations. Links are always hidden.
    pub private: &'static [&'static str],
    /// Makes one from its section, without the settings that place it on the screen.
    pub build: fn(Table) -> Result<Box<dyn Module>, String>,
}

pub trait Module {
    /// Updates what the module shows. It also runs when only another module needed it.
    fn poll(&mut self, cx: &mut Poll) -> Update;

    fn view(&self, look: &Look) -> El;
}

/// How to draw a module.
pub struct Look {
    /// Height in points.
    pub size: f32,
    /// Pixels to a point on this display.
    pub scale: f32,
    pub font: Family,
    /// The side that text lines up on, from the module's anchor.
    pub align: Align,
    pub screen_w: f32,
}

pub struct Poll<'a> {
    pub now: &'a jiff::Zoned,
    /// Seconds on Rune's clock, for animations.
    pub clock: f64,
    pub tx: &'a mut Tx,
    pub waker: &'a Waker,
}

pub struct Update {
    /// Whether the module has to be drawn again.
    pub changed: bool,
    pub wake: Wake,
}

/// When a module next needs to run, soonest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Wake {
    /// Next frame, because something is moving.
    Animating,
    /// Next frame, because something is about to move. See "Warm up" in CLAUDE.md.
    WarmingUp,
    /// At a Unix time in milliseconds.
    At(i64),
}

/// Reads a module's own settings.
fn settings<T: DeserializeOwned>(section: Table) -> Result<T, String> {
    section
        .try_into()
        .map_err(|e: toml::de::Error| e.message().to_owned())
}

fn color(hex: &str) -> Result<Color, String> {
    rune::color::hex(hex).ok_or(format!("color {hex:?} is not like \"#ffffff\""))
}

/// Reads how often something changes, like "30s" or "10m".
fn every_ms(every: &str) -> Result<i64, String> {
    let time: SignedDuration = every
        .parse()
        .map_err(|_| format!("every is {every:?}, but has to look like \"30s\" or \"10m\""))?;
    if time < SignedDuration::from_secs(1) {
        return Err(format!("every is {every:?}, but can't be under a second"));
    }
    Ok(time.as_millis() as i64)
}

/// Things change this long after a round time, so that they stay clear of the clock's flip.
const OFFSET_MS: i64 = 2_000;

fn next_change(now_ms: i64, every_ms: i64) -> i64 {
    ((now_ms - OFFSET_MS).div_euclid(every_ms) + 1) * every_ms + OFFSET_MS
}

/// Says why a module has nothing to show.
fn problem(name: &str, why: &str, look: &Look) -> El {
    text(format!("[{name}] {why}"))
        .wrap()
        .w(look.screen_w * 0.4)
        .align(look.align)
        .font(TextStyle::new((look.screen_w * 0.01).max(13.0), 500.0))
        .color(Color::WHITE.alpha(0.6))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_changes_as_a_minute_turns() {
        for every_ms in [10_000, 15_000, 30_000, 60_000, 3_600_000] {
            let at = next_change(1_766_534_400_000, every_ms);
            assert_eq!(at, 1_766_534_400_000 + OFFSET_MS);
            assert_eq!(next_change(at, every_ms), at + every_ms);
        }
    }
}
