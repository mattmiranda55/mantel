//! What mantel can show. Each module has a folder here and a section in the config.
//!
//! To add one, make its folder, export a `KIND` from it and list that in `KINDS`.

pub mod date;
pub mod flip_clock;

use rune::{El, Tx, Waker};
use serde::de::DeserializeOwned;
use toml::Table;

pub const KINDS: &[Kind] = &[flip_clock::KIND, date::KIND];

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

    /// Draws the module at `size` points high, on a display with `scale` pixels to a point.
    fn view(&self, size: f32, scale: f32) -> El;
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
