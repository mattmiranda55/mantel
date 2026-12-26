//! What mantel can show. Each module has a folder here and a section in the config.
//!
//! To add one, make its folder, export a `KIND` from it and list that in `KINDS`.

pub mod air;
pub mod analog_clock;
pub mod assistant;
pub mod calendar;
pub mod clock;
pub mod countdown;
pub mod date;
mod drawing;
mod fetch;
pub mod flip_clock;
pub mod home_assistant;
pub mod images;
pub mod news;
pub mod now_playing;
pub mod qr;
pub mod radar;
pub mod script;
pub mod sports;
pub mod stocks;
pub mod sun;
pub mod system;
pub mod text;
pub mod todo;
pub mod traffic;
pub mod updates;
pub mod weather;

use crate::config::PLACE_KEYS;
use crate::mistakes::explain;
use crate::words::Words;
use jiff::ZonedDateTime;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, ToSpan};
use rune::{Align, Color, El, Family, TextStyle, Tx, Waker};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use toml::Table;

pub const KINDS: &[Kind] = &[
    clock::KIND,
    flip_clock::KIND,
    analog_clock::KIND,
    date::KIND,
    weather::KIND,
    news::KIND,
    calendar::KIND,
    sports::KIND,
    images::KIND,
    script::KIND,
    home_assistant::KIND,
    now_playing::KIND,
    countdown::KIND,
    todo::KIND,
    air::KIND,
    radar::KIND,
    traffic::KIND,
    stocks::KIND,
    sun::KIND,
    text::KIND,
    qr::KIND,
    system::KIND,
    updates::KIND,
    assistant::KIND,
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

    /// Takes a question from `mantel ask`. Only the assistant gets one.
    fn ask(&mut self, _question: &str) {}

    /// Whether its page has to stay, because somebody is using it.
    fn is_busy(&self, _now_ms: i64) -> bool {
        false
    }

    /// Called when a finger taps the module, or one of the parts it marked with `Look::part`. Returns whether that
    /// did anything.
    fn tap(&mut self, _part: Option<usize>) -> bool {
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
    /// Marks a part, if the screen can be touched. It gets the name of the module.
    pub mark: Option<fn(El, &str, usize) -> El>,
}

impl Look<'_> {
    /// Makes a tap on `el` reach `Module::tap` with this number.
    fn part(&self, el: El, part: usize) -> El {
        match self.mark {
            Some(mark) => mark(el, self.name, part),
            None => el,
        }
    }
}

pub struct Poll<'a> {
    /// What the config calls the module, like "date" or "date.paris".
    pub name: &'a str,
    pub now: &'a ZonedDateTime,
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
    section.try_into().map_err(|e| explain(&e, &PLACE_KEYS))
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

fn half_minute() -> String {
    "30s".into()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Units {
    #[default]
    Imperial,
    Metric,
}

/// Checks a key that goes to a service. The message leaves it out.
fn key(key: &str, from: &str) -> Result<String, String> {
    let key = key.trim();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err(format!("key has to be the one that {from} gave you"));
    }
    Ok(key.to_owned())
}

fn color(hex: &str) -> Result<Color, String> {
    rune::color::hex(hex).ok_or(format!("color {hex:?} is not like \"#ffffff\""))
}

/// Words that keep something off the screen, such as the title of an event.
#[derive(Clone)]
struct Hidden(Vec<String>);

impl Hidden {
    fn new(words: &[String]) -> Result<Self, String> {
        let words: Vec<_> = words
            .iter()
            .map(|word| word.trim().to_lowercase())
            .collect();
        if words.iter().any(String::is_empty) {
            return Err("hide has an empty text".into());
        }
        Ok(Self(words))
    }

    /// Whether one of them is in there, not counting parts of longer words.
    fn is_in(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.0.iter().any(|word| {
            text.match_indices(word).any(|(at, _)| {
                let before = text[..at].chars().next_back();
                let after = text[at + word.len()..].chars().next();
                ![before, after]
                    .iter()
                    .flatten()
                    .any(|c| c.is_alphanumeric())
            })
        })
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
pub fn duration(key: &str, time: &str) -> Result<SignedDuration, String> {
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
    calm(((now_ms - OFFSET_MS).div_euclid(every_ms) + 1) * every_ms + OFFSET_MS)
}

/// The same time, or the end of the clock's flip if it is too close to one.
pub fn calm(ms: i64) -> i64 {
    match ms.rem_euclid(60_000) {
        into @ 59_500.. => ms - into + 60_000 + OFFSET_MS,
        into if into < OFFSET_MS => ms - into + OFFSET_MS,
        _ => ms,
    }
}

/// When the next day starts.
pub fn next_midnight(now: &ZonedDateTime) -> ZonedDateTime {
    let day = now.tomorrow().and_then(|day| day.start_of_day());
    day.expect("there is a tomorrow")
}

/// How to write a time of day on a 12 or 24-hour clock.
fn clock_format(hours: u8) -> Result<&'static str, String> {
    match hours {
        12 => Ok("%-I:%M %p"),
        24 => Ok("%H:%M"),
        _ => Err(format!("hours is {hours}, but can only be 12 or 24")),
    }
}

/// AM or PM next to a time. It is as wide for both, so that the time stays where it is.
fn half_day(half: &str, style: TextStyle, color: Color, words: &Words) -> El {
    let width = |half: &str| rune::text::measure(half, &[], style, None).0;
    let widest = width(words.am).max(width(words.pm));
    rune::text(half)
        .font(style)
        .color(color)
        .min_w(widest.ceil())
}

/// Finds a time zone by its name, like "Europe/Paris".
fn time_zone(name: Option<&str>) -> Result<Option<TimeZone>, String> {
    let find = |name: &str| {
        TimeZone::get(name).map_err(|_| {
            format!("timezone is {name:?}, but has to be a name like \"Europe/Paris\"")
        })
    };
    name.map(find).transpose()
}

/// The time in that zone, or in this machine's.
fn time_in(zone: &Option<TimeZone>, now: &ZonedDateTime) -> ZonedDateTime {
    match zone {
        Some(zone) => now.with_time_zone(zone.clone()),
        None => now.clone(),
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

/// A name and what it is now, for a list that is `width` wide.
fn labelled(name: &str, value: &str, faded: bool, color: Color, width: f32, look: &Look) -> El {
    let h = look.size;
    let line = |what: &str| {
        rune::text(what)
            .font(TextStyle::new(h, 500.0).family(look.font))
            .color(color)
            .truncate()
    };
    let value = line(value).max_w(width * 0.65);
    rune::row()
        .items_center()
        .gap(h * 0.6)
        .child(line(name).opacity(0.6).grow(1.0).min_w(0.0))
        .child(if faded { value.opacity(0.4) } else { value })
}

/// Text with a soft shadow, to stay readable over a bright picture.
fn shadowed(text: El, size: f32) -> El {
    text.text_shadow(0.0, 0.0, size * 0.25, Color::BLACK.alpha(0.7))
}

/// Says why a module has nothing to show.
fn problem(name: &str, why: &str, look: &Look) -> El {
    rune::text(format!("[{name}] {why}"))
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
    fn whole_words_hide_something() {
        let hidden = |words: &[&str], text| {
            let words: Vec<_> = words.iter().map(|word| word.to_string()).collect();
            Hidden::new(&words).unwrap().is_in(text)
        };
        assert!(!hidden(&[], "War"));
        assert!(hidden(&["war"], "Star War: the end") && hidden(&["war"], "WAR"));
        assert!(!hidden(&["war"], "An award for software"));
        assert!(hidden(&["war"], "An award for a war"));
        assert!(hidden(&["x", " Team Sync "], "Weekly team sync!"));
        assert!(hidden(&["école"], "L'École") && !hidden(&["cole"], "École"));
        assert!(hidden(&["🎂"], "🎂 Anna"));
        assert!(Hidden::new(&[" ".into()]).is_err());
    }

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
