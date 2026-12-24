//! What mantel can show. Each module has a folder here and a section in the config.
//!
//! To add one, make its folder, export a `KIND` from it and list that in `KINDS`.

pub mod air;
pub mod calendar;
pub mod clock;
pub mod countdown;
pub mod date;
mod fetch;
pub mod flip_clock;
pub mod home_assistant;
pub mod images;
pub mod news;
pub mod script;
pub mod sports;
pub mod todo;
pub mod weather;

use crate::words::Words;
use jiff::civil::Date;
use jiff::{SignedDuration, ToSpan};
use rune::{Align, Color, El, Family, TextStyle, Tx, Waker, text};
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use toml::Table;

pub const KINDS: &[Kind] = &[
    clock::KIND,
    flip_clock::KIND,
    date::KIND,
    weather::KIND,
    news::KIND,
    calendar::KIND,
    sports::KIND,
    images::KIND,
    script::KIND,
    home_assistant::KIND,
    countdown::KIND,
    todo::KIND,
    air::KIND,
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

    /// Whether it has nothing to say right now, so that its card and title go too.
    fn is_empty(&self) -> bool {
        false
    }

    /// Called when the module goes off the screen, because its page turned.
    fn hide(&mut self) {}

    /// Whether it needs time to get ready before its page shows. It is then drawn to nowhere and
    /// polled from five seconds before.
    fn loads_ahead(&self) -> bool {
        false
    }
}

/// How to draw a module.
pub struct Look<'a> {
    /// What the config calls the module, like "date" or "date.paris".
    pub name: &'a str,
    /// Height in points.
    pub size: f32,
    /// Pixels to a point on this display.
    pub scale: f32,
    pub font: Family,
    /// The side that text lines up on, from the module's anchor.
    pub align: Align,
    /// How wide the module has to be, if its section says.
    pub width: Option<f32>,
    pub screen_w: f32,
    /// In the language of the screen.
    pub words: &'static Words,
}

pub struct Poll<'a> {
    /// What the config calls the module, like "date" or "date.paris".
    pub name: &'a str,
    pub now: &'a jiff::ZonedDateTime,
    /// Seconds on Rune's clock, for animations.
    pub clock: f64,
    pub tx: &'a mut Tx,
    pub waker: &'a Waker,
    /// In the language of the screen.
    pub words: &'static Words,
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
    /// Not until something arrives, which wakes the app itself.
    Never,
}

/// Reads a module's own settings.
fn settings<T: DeserializeOwned>(section: Table) -> Result<T, String> {
    section
        .try_into()
        .map_err(|e: toml::de::Error| e.message().to_owned())
}

// Defaults that several modules share.

fn white() -> String {
    "#ffffff".into()
}

fn yes() -> bool {
    true
}

fn twelve() -> u8 {
    12
}

fn color(hex: &str) -> Result<Color, String> {
    rune::color::hex(hex).ok_or(format!("color {hex:?} is not like \"#ffffff\""))
}

/// Checks a place.
fn on_earth(latitude: f64, longitude: f64) -> Result<(), String> {
    if (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude) {
        Ok(())
    } else {
        Err("latitude goes from -90 to 90 and longitude from -180 to 180".into())
    }
}

/// Reads a path that starts with `/` or `~/`. Any other gives `None`.
pub fn whole_path(path: &str) -> Result<Option<PathBuf>, String> {
    if let Some(rest) = path.strip_prefix("~/") {
        let home = std::env::var("HOME").map_err(|e| format!("HOME: {e}"))?;
        return Ok(Some(Path::new(&home).join(rest)));
    }
    Ok(path.starts_with('/').then(|| path.into()))
}

/// Reads a time like "30s" or "10m".
fn duration(key: &str, time: &str) -> Result<SignedDuration, String> {
    time.parse()
        .map_err(|_| format!("{key} is {time:?}, but has to look like \"30s\" or \"10m\""))
}

/// Reads how often something changes.
pub fn every_ms(every: &str) -> Result<i64, String> {
    let time = duration("every", every)?;
    if time < SignedDuration::from_secs(1) {
        return Err(format!("every is {every:?}, but can't be under a second"));
    }
    if time > SignedDuration::from_hours(365 * 24) {
        return Err(format!("every is {every:?}, but can't be over a year"));
    }
    Ok(time.as_millis() as i64)
}

/// Things change this long after a round time, so that they stay clear of the clock's flip.
pub const OFFSET_MS: i64 = 2_000;

pub fn next_change(now_ms: i64, every_ms: i64) -> i64 {
    let at = ((now_ms - OFFSET_MS).div_euclid(every_ms) + 1) * every_ms + OFFSET_MS;
    match at.rem_euclid(60_000) {
        into @ 59_500.. => at - into + 60_000 + OFFSET_MS,
        into if into < OFFSET_MS => at - into + OFFSET_MS,
        _ => at,
    }
}

/// How to write a time of day on a 12 or 24-hour clock.
fn clock_format(hours: u8) -> Result<&'static str, String> {
    match hours {
        12 => Ok("%-I:%M %p"),
        24 => Ok("%H:%M"),
        _ => Err(format!("hours is {hours}, but can only be 12 or 24")),
    }
}

/// Names a day from today on, like "Today", "Fri" or "Jan 5".
fn day_name(date: Date, today: Date, words: &Words) -> String {
    if date == today {
        words.today.into()
    } else if date == today.saturating_add(1.day()) {
        words.tomorrow.into()
    } else {
        short_day(date, today, words)
    }
}

/// Names a day like "Fri" if it is in the next week, or else like "Jan 5".
fn short_day(date: Date, today: Date, words: &Words) -> String {
    if today < date && date < today.saturating_add(7.days()) {
        words.weekday(date).into()
    } else {
        words.short_date(date)
    }
}

/// Text with a soft shadow, to stay readable over a bright picture.
fn shadowed(text: El, size: f32) -> El {
    text.text_shadow(0.0, 0.0, size * 0.25, Color::BLACK.alpha(0.7))
}

/// Says why a module has nothing to show.
fn problem(name: &str, why: &str, look: &Look) -> El {
    text(format!("[{name}] {why}"))
        .wrap()
        .w(look.width.unwrap_or(look.screen_w * 0.4))
        .align(look.align)
        .font(TextStyle::new((look.screen_w * 0.01).max(13.0), 500.0))
        .color(Color::WHITE.alpha(0.6))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::EN;

    #[test]
    fn days_have_short_names() {
        let today = jiff::civil::date(2026, 12, 29);
        let name = |days: i64| day_name(today.saturating_add(days.days()), today, &EN);
        assert_eq!([name(0), name(1)], ["Today", "Tomorrow"]);
        assert_eq!([name(2), name(6)], ["Thu", "Mon"]);
        assert_eq!([name(7), name(-1)], ["Jan 5", "Dec 28"]);
    }

    #[test]
    fn nothing_changes_as_a_minute_turns() {
        for every_ms in [10_000, 15_000, 30_000, 60_000, 3_600_000] {
            let at = next_change(1_766_534_400_000, every_ms);
            assert_eq!(at, 1_766_534_400_000 + OFFSET_MS);
            assert_eq!(next_change(at, every_ms), at + every_ms);
        }
        for every_ms in [1_000, 1_700, 7_000, 11_000, 61_000] {
            let mut at = 1_766_534_400_000;
            for _ in 0..200 {
                let next = next_change(at, every_ms);
                assert!(next > at);
                assert!((OFFSET_MS..59_500).contains(&(next % 60_000)), "{next}");
                at = next;
            }
        }
    }
}
