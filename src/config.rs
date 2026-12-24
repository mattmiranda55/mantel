//! Reads `mantel.toml`: which modules are on, and a section for each.

use crate::hours::Hours;
use crate::modules::{KINDS, Kind, every_ms, whole_path};
use crate::night::Light;
use crate::sun;
use crate::words::{self, Words};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use toml::{Table, Value};

/// What `mantel init` writes.
pub const STARTER: &str = include_str!("starter.toml");

const HIDDEN: &str = "<hidden>";

pub struct Config {
    pub screen: Screen,
    /// Every module that is used, once.
    pub modules: Vec<Entry>,
    /// In the order of the file. Without any, all modules show.
    pub pages: Vec<Page>,
    /// How long a page stays, in milliseconds.
    pub every_ms: i64,
    pub night: Option<Night>,
    /// The language of the screen.
    pub words: &'static Words,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Night {
    pub hours: Hours,
    /// What it does to the screen.
    pub light: Light,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub name: String,
    /// What is only on some pages, this one included.
    pub modules: Vec<String>,
    pub hours: Option<Hours>,
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Screen {
    pub background: String,
    /// A font file for every module that doesn't set its own.
    pub font: Option<String>,
    /// The background and edge of the modules that set `card`.
    pub card: String,
    pub card_border: String,
    pub language: String,
    /// Shows frame rate, CPU, memory and temperature, and logs them once a minute.
    pub stats: bool,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            background: "#000000".into(),
            font: None,
            card: "#141618".into(),
            card_border: "#24272b".into(),
            language: "en".into(),
            stats: false,
        }
    }
}

/// An enabled module.
pub struct Entry {
    /// What `enabled` calls it, like "date" or "date.paris".
    pub name: String,
    pub kind: &'static Kind,
    pub place: Place,
    /// Its section without the settings in `Place`.
    pub settings: Table,
}

/// Where a module goes and what is around it. Every module's section can have these.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub x: Length,
    pub y: Length,
    /// Height, where a percentage is of the screen's height.
    pub size: Length,
    /// Which point of the module sits at `x` and `y`.
    #[serde(default)]
    pub anchor: Anchor,
    /// Higher layers are drawn over lower ones.
    #[serde(default)]
    pub layer: i32,
    pub font: Option<String>,
    /// Modules that don't need a width are as wide as what they show.
    pub width: Option<Length>,
    /// Draws a rounded box behind the module.
    #[serde(default)]
    pub card: bool,
    /// A heading over the module.
    pub title: Option<String>,
}

const PLACE_KEYS: [&str; 9] = [
    "x", "y", "size", "anchor", "layer", "font", "width", "card", "title",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

/// Pixels as a number, or part of the screen as `"50%"`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(try_from = "Value")]
pub enum Length {
    Px(f32),
    Percent(f32),
}

impl Length {
    pub fn of(self, whole: f32) -> f32 {
        match self {
            Length::Px(px) => px,
            Length::Percent(percent) => whole * percent / 100.0,
        }
    }
}

impl TryFrom<Value> for Length {
    type Error = String;

    fn try_from(value: Value) -> Result<Self, String> {
        let length = match &value {
            Value::Integer(px) => Some(Length::Px(*px as f32)),
            Value::Float(px) => Some(Length::Px(*px as f32)),
            Value::String(s) => s
                .strip_suffix('%')
                .and_then(|n| n.trim().parse().ok())
                .map(Length::Percent),
            _ => None,
        };
        length.ok_or(format!(
            "{value} is not a number of pixels or a percentage like \"50%\""
        ))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Modules {
    enabled: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageSettings {
    enabled: Vec<String>,
    from: Option<String>,
    to: Option<String>,
}

fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| kind.name == name)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NightSettings {
    from: String,
    to: String,
    #[serde(default)]
    screen: NightScreen,
    /// In percent, for a dim screen.
    brightness: Option<f32>,
    /// For hours that start or end with the sun.
    latitude: Option<f64>,
    longitude: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum NightScreen {
    #[default]
    Off,
    Dim,
}

/// Whether a name can be a label or a page.
fn is_name(name: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    !name.is_empty() && name.chars().all(allowed)
}

/// Finds the kind in "date" or "date.paris".
fn enabled_kind(name: &str) -> Result<&'static Kind, String> {
    let (kind_name, label) = match name.split_once('.') {
        Some((kind_name, label)) => (kind_name, Some(label)),
        None => (name, None),
    };
    let kind = kind(kind_name).ok_or(format!(
        "there is no module called {kind_name:?}. The modules are: {}",
        known()
    ))?;
    if label.is_some_and(|label| !is_name(label)) {
        return Err(format!(
            "{name:?} needs a label after the dot, made of letters, digits, - and _"
        ));
    }
    Ok(kind)
}

/// Takes the labelled sections out of the plain ones, because TOML puts `[date.paris]` inside
/// `[date]`. A table that is not enabled and has no place on the screen stays, as a setting.
fn take_labelled(file: &mut Table, enabled: &[String]) -> Table {
    let mut labelled = Table::new();
    for kind in KINDS {
        let Some(Value::Table(plain)) = file.get_mut(kind.name) else {
            continue;
        };
        let (sections, settings): (Table, Table) =
            std::mem::take(plain)
                .into_iter()
                .partition(|(label, value)| {
                    let name = format!("{}.{label}", kind.name);
                    value.as_table().is_some_and(|table| {
                        enabled.contains(&name)
                            || ["x", "y", "size"]
                                .iter()
                                .any(|key| table.contains_key(*key))
                    })
                });
        *plain = settings;
        if plain.is_empty() && !sections.is_empty() {
            file.remove(kind.name);
        }
        for (label, section) in sections {
            labelled.insert(format!("{}.{label}", kind.name), section);
        }
    }
    labelled
}

fn known() -> String {
    KINDS.iter().map(|k| k.name).collect::<Vec<_>>().join(", ")
}

fn section<T: serde::de::DeserializeOwned>(name: &str, table: Table) -> Result<T, String> {
    table
        .try_into()
        .map_err(|e: toml::de::Error| format!("[{name}] {}", without_value(&e)))
}

fn take(file: &mut Table, name: &str) -> Result<Option<Table>, String> {
    match file.remove(name) {
        None => Ok(None),
        Some(Value::Table(table)) => Ok(Some(table)),
        Some(_) => Err(format!("{name} has to be a section: [{name}]")),
    }
}

/// Reads how long each page stays, and the pages.
/// Says where a mistake in the file is. It leaves out the line itself, because that can hold a key.
fn mistake(text: &str, e: &toml::de::Error) -> String {
    let at = e.span().map_or(0, |span| span.start);
    let line = text.bytes().take(at).filter(|byte| *byte == b'\n').count() + 1;
    format!("line {line}: {}", e.message())
}

/// What is wrong with a setting, without its value, because that can be a key or a location.
pub fn without_value(e: &toml::de::Error) -> String {
    let message = e.message();
    let what = message.strip_prefix("invalid type: ");
    let Some((found, expected)) = what.and_then(|what| what.rsplit_once(", expected ")) else {
        return message.to_owned();
    };
    let found = found.split(['`', '"']).next().unwrap_or(found).trim_end();
    format!("invalid type: {found}, expected {expected}")
}

fn pages(mut section: Table) -> Result<(i64, Vec<Page>), String> {
    let every = match section.remove("every") {
        None => "1m".into(),
        Some(Value::String(every)) => every,
        Some(other) => other.to_string(),
    };
    let every_ms = every_ms(&every).map_err(|e| format!("[pages] {e}"))?;
    if every_ms < 5_000 {
        return Err(format!(
            "[pages] every is {every:?}, but can't be under \"5s\""
        ));
    }
    let pages = section.into_iter().map(|(name, page)| {
        let Value::Table(page) = page else {
            return Err(format!(
                "[pages] there is no setting {name:?}, only every. A page is a section: [pages.{name}]"
            ));
        };
        if !is_name(&name) {
            return Err(format!(
                "[pages] {name:?} has to be made of letters, digits, - and _"
            ));
        }
        if name == "next" || name == "previous" {
            return Err(format!("[pages] {name:?} can't be a name, because `mantel page {name}` turns the page"));
        }
        let at = format!("pages.{name}");
        let PageSettings { enabled, from, to } = self::section(&at, page)?;
        let hours = match (from, to) {
            (None, None) => None,
            (Some(from), Some(to)) => {
                Some(Hours::new(&from, &to).map_err(|e| format!("[{at}] {e}"))?)
            }
            (Some(_), None) => return Err(format!("[{at}] from also needs to")),
            (None, Some(_)) => return Err(format!("[{at}] to also needs from")),
        };
        Ok(Page {
            name,
            modules: enabled,
            hours,
        })
    });
    Ok((every_ms, pages.collect::<Result<_, _>>()?))
}

fn night(section: Table) -> Result<Night, String> {
    let s: NightSettings = self::section("night", section)?;
    let light = match (s.screen, s.brightness) {
        (NightScreen::Off, None) => Light::Off,
        (NightScreen::Off, Some(_)) => {
            return Err("[night] brightness also needs screen = \"dim\"".into());
        }
        (NightScreen::Dim, brightness) => {
            let brightness = brightness.unwrap_or(30.0);
            if !(5.0..=95.0).contains(&brightness) {
                return Err(format!(
                    "[night] brightness is {brightness}, but goes from 5 to 95"
                ));
            }
            Light::Dim(1.0 - brightness / 100.0)
        }
    };
    let by_sun = [&s.from, &s.to].into_iter().find(|edge| {
        let edge = edge.as_str();
        edge == "sunrise" || edge == "sunset"
    });
    let hours = match (by_sun, s.latitude, s.longitude) {
        (Some(_), Some(latitude), Some(longitude)) => sun::Place::new(latitude, longitude)
            .and_then(|place| Hours::with_sun(&s.from, &s.to, place)),
        (Some(edge), ..) => Err(format!("{edge:?} also needs latitude and longitude")),
        (None, None, None) => Hours::new(&s.from, &s.to),
        (None, ..) => Err("latitude and longitude are only for \"sunrise\" and \"sunset\"".into()),
    };
    let hours = hours.map_err(|e| format!("[night] {e}"))?;
    Ok(Night { hours, light })
}

/// Every module that is used, once, each after the section that enables it.
fn used(everywhere: Vec<String>, pages: &[Page]) -> Result<Vec<(String, String)>, String> {
    let pages = pages
        .iter()
        .map(|page| (format!("pages.{}", page.name), page.modules.clone()));
    let mut used: Vec<(String, String)> = Vec::new();
    for (at, names) in std::iter::once(("modules".into(), everywhere)).chain(pages) {
        for (index, name) in names.iter().enumerate() {
            if names[..index].contains(name) {
                return Err(format!("[{at}] {name:?} is enabled twice"));
            }
            match used.iter().find(|(_, other)| other == name) {
                None => used.push((at.clone(), name.clone())),
                Some((first, _)) if first == "modules" => {
                    return Err(format!(
                        "[{at}] {name:?} is in [modules], so it is already on every page"
                    ));
                }
                Some(_) => {}
            }
        }
    }
    Ok(used)
}

pub fn parse(text: &str) -> Result<Config, String> {
    let mut file: Table = text.parse().map_err(|e| mistake(text, &e))?;
    let screen: Screen = match take(&mut file, "screen")? {
        Some(table) => section("screen", table)?,
        None => Screen::default(),
    };
    for (key, color) in [
        ("background", &screen.background),
        ("card", &screen.card),
        ("card_border", &screen.card_border),
    ] {
        if rune::color::hex(color).is_none() {
            return Err(format!("[screen] {key} {color:?} is not like \"#000000\""));
        }
    }
    let words = words::find(&screen.language).map_err(|e| format!("[screen] {e}"))?;
    let night = take(&mut file, "night")?.map(night).transpose()?;
    let (every_ms, pages) = pages(take(&mut file, "pages")?.unwrap_or_default())?;
    let everywhere = match take(&mut file, "modules")? {
        Some(modules) => section::<Modules>("modules", modules)?.enabled,
        None if pages.is_empty() => return Err("there is no [modules] section".into()),
        None => None,
    };
    let everywhere = match everywhere {
        Some(names) => names,
        None if pages.is_empty() => return Err("[modules] missing field `enabled`".into()),
        None => Vec::new(),
    };

    let used = used(everywhere, &pages)?;
    let names: Vec<_> = used.iter().map(|(_, name)| name.clone()).collect();
    let mut labelled = take_labelled(&mut file, &names);

    let mut entries: Vec<Entry> = Vec::new();
    for (at, name) in &used {
        let kind = enabled_kind(name).map_err(|e| format!("[{at}] {e}"))?;
        let from = if name.contains('.') {
            &mut labelled
        } else {
            &mut file
        };
        let mut settings =
            take(from, name)?.ok_or(format!("{name:?} is enabled but has no [{name}] section"))?;
        let place = PLACE_KEYS
            .iter()
            .filter_map(|key| settings.remove_entry(*key))
            .collect();
        entries.push(Entry {
            name: name.clone(),
            kind,
            place: section(name, place)?,
            settings,
        });
    }
    if let Some(name) = file.keys().find(|name| kind(name).is_none()) {
        return Err(format!(
            "there is no module called {name:?}. The modules are: {}",
            known()
        ));
    }
    Ok(Config {
        screen,
        words,
        modules: entries,
        pages,
        every_ms,
        night,
    })
}

/// Reads the config at `path` and makes sure that its fonts load and that every enabled module
/// accepts its settings.
pub fn check(text: &str, path: &Path) -> Result<Config, String> {
    let config = parse(text)?;
    config.fonts(path)?;
    for entry in &config.modules {
        entry.build()?;
    }
    Ok(config)
}

/// A font file that the config names.
pub struct Font {
    /// As it is written in the config.
    pub name: String,
    pub bytes: Vec<u8>,
}

impl Config {
    /// Reads the font files. Their paths start from the config at `path` or from `~`.
    pub fn fonts(&self, path: &Path) -> Result<Vec<Font>, String> {
        let mut fonts: Vec<Font> = Vec::new();
        let screen = ("screen", &self.screen.font);
        let modules = self
            .modules
            .iter()
            .map(|m| (m.name.as_str(), &m.place.font));
        for (section, name) in std::iter::once(screen).chain(modules) {
            let Some(name) = name else { continue };
            if fonts.iter().any(|font| font.name == *name) {
                continue;
            }
            let file = font_file(name, path).map_err(|e| format!("[{section}] {e}"))?;
            let bytes = std::fs::read(&file)
                .map_err(|e| format!("[{section}] cannot read {}: {e}", file.display()))?;
            if !is_font(&bytes) {
                return Err(format!(
                    "[{section}] {} is not a TTF or OTF font",
                    file.display()
                ));
            }
            fonts.push(Font {
                name: name.clone(),
                bytes,
            });
        }
        Ok(fonts)
    }
}

fn font_file(name: &str, config: &Path) -> Result<PathBuf, String> {
    let beside = || config.parent().expect("the config is a file").join(name);
    Ok(whole_path(name)?.unwrap_or_else(beside))
}

fn is_font(bytes: &[u8]) -> bool {
    [&[0, 1, 0, 0], b"OTTO", b"true", b"ttcf"]
        .iter()
        .any(|start| bytes.starts_with(*start))
}

impl Entry {
    pub fn build(&self) -> Result<Box<dyn crate::modules::Module>, String> {
        (self.kind.build)(self.settings.clone()).map_err(|e| format!("[{}] {e}", self.name))
    }
}

/// The config without links, private settings or comments, to show to other people. A section with a
/// mistake can have a private setting under a misspelled name, so it only keeps its place.
pub fn export(text: &str) -> Result<String, String> {
    let enabled: Vec<_> = parse(text)?.modules.into_iter().map(|m| m.name).collect();
    let mut file: Table = text.parse().map_err(|e| mistake(text, &e))?;
    let mut plain = file.clone();
    let labelled = take_labelled(&mut plain, &enabled);
    for (name, value) in &mut file {
        match (kind(name), value) {
            // `[night]` can have a place.
            (None, value) => hide(value, &["latitude", "longitude"]),
            (Some(kind), Value::Table(section)) => {
                let works = plain.get(name).is_some_and(|plain| builds(kind, plain));
                for (key, value) in section.iter_mut() {
                    if let Some(whole) = labelled.get(&format!("{name}.{key}")) {
                        let works = builds(kind, whole);
                        let section = value.as_table_mut().expect("a labelled section is a table");
                        for (key, value) in section.iter_mut() {
                            hide_setting(key, value, kind, works);
                        }
                    } else {
                        hide_setting(key, value, kind, works);
                    }
                }
            }
            (Some(_), value) => hide_all(value),
        }
    }
    toml::to_string(&file).map_err(|e| e.to_string())
}

fn builds(kind: &Kind, section: &Value) -> bool {
    section.as_table().is_some_and(|section| {
        let mut settings = section.clone();
        settings.retain(|key, _| !PLACE_KEYS.contains(&key));
        (kind.build)(settings).is_ok()
    })
}

/// `works` is whether the module accepts the section that the setting is in.
fn hide_setting(key: &str, value: &mut Value, kind: &Kind, works: bool) {
    if kind.private.contains(&key) {
        *value = Value::String(HIDDEN.into());
    } else if works || PLACE_KEYS.contains(&key) {
        hide(value, kind.private);
    } else {
        hide_all(value);
    }
}

/// Only leaves the names of settings, and what is true or false.
fn hide_all(value: &mut Value) {
    match value {
        Value::Boolean(_) => {}
        Value::Array(values) => values.iter_mut().for_each(hide_all),
        Value::Table(table) => table.iter_mut().for_each(|(_, value)| hide_all(value)),
        _ => *value = Value::String(HIDDEN.into()),
    }
}

fn hide(value: &mut Value, private: &[&str]) {
    match value {
        Value::String(s) if s.contains("://") => *s = HIDDEN.into(),
        Value::Array(values) => values.iter_mut().for_each(|v| hide(v, private)),
        Value::Table(table) => {
            for (key, value) in table.iter_mut() {
                if private.contains(&key.as_str()) {
                    *value = Value::String(HIDDEN.into());
                } else {
                    hide(value, private);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATE: &str = "[date]\nx = 10\ny = '50%'\nsize = 20\n";

    fn error(text: &str) -> String {
        check(text, Path::new("mantel.toml")).err().unwrap()
    }

    #[test]
    fn the_starter_config_works() {
        let config = check(STARTER, Path::new("mantel.toml")).unwrap();
        let names: Vec<_> = config.modules.iter().map(|m| m.kind.name).collect();
        assert_eq!(names, ["clock", "date"]);
    }

    #[test]
    fn sections_split_into_place_and_settings() {
        let text =
            format!("[modules]\nenabled = ['date']\n{DATE}format = '%A'\nanchor = 'top-left'");
        let config = parse(&text).unwrap();
        let entry = &config.modules[0];
        assert_eq!(entry.place.x, Length::Px(10.0));
        assert_eq!(entry.place.y.of(1080.0), 540.0);
        assert_eq!(entry.place.anchor, Anchor::TopLeft);
        assert_eq!(entry.settings.keys().collect::<Vec<_>>(), ["format"]);
    }

    #[test]
    fn a_module_that_is_off_keeps_its_section() {
        assert!(
            parse(&format!("[modules]\nenabled = []\n{DATE}"))
                .unwrap()
                .modules
                .is_empty()
        );
    }

    #[test]
    fn mistakes_are_named() {
        let on = "[modules]\nenabled = ['date']\n";
        assert!(error("").contains("[modules]"));
        assert!(error("[modules]\nenabled = ['dat']").contains("clock, flip-clock, date, weather"));
        assert!(
            error("[modules]\nenabled = ['date', 'date']\n[date]\nx=1\ny=1\nsize=1")
                .contains("twice")
        );
        assert!(error(on).contains("[date] section"));
        assert!(
            error(&format!("{on}[date]\nx = 1\nsize = 1")).contains("[date] missing field `y`")
        );
        assert!(error(&format!("{on}[date]\nx = '5'\ny = 1\nsize = 1")).contains("50%"));
        assert!(error(&format!("{on}{DATE}colour = '#fff'")).contains("[date] unknown field"));
        assert!(error(&format!("{on}{DATE}[wether]")).contains("wether"));
        assert!(error("[modules\n").contains("line 1"));
    }

    #[test]
    fn a_module_can_be_used_more_than_once() {
        let text = "[modules]\nenabled = ['date.paris', 'date', 'date.format']\n\
            [date.paris]\nx = 1\ny = 1\nsize = 1\nformat = '%A'\n\
            [date]\nx = 2\ny = 2\nsize = 2\ncolor = '#fff'\n\
            [date.format]\nx = 3\ny = 3\nsize = 3\n\
            [date.off]\nx = 4";
        let config = check(text, Path::new("mantel.toml")).unwrap();
        let entries = config.modules.iter().map(|m| {
            let settings: Vec<_> = m.settings.keys().map(String::as_str).collect();
            (m.name.as_str(), m.kind.name, m.place.x, settings)
        });
        assert_eq!(
            entries.collect::<Vec<_>>(),
            [
                ("date.paris", "date", Length::Px(1.0), vec!["format"]),
                ("date", "date", Length::Px(2.0), vec!["color"]),
                ("date.format", "date", Length::Px(3.0), vec![]),
            ]
        );
    }

    #[test]
    fn mistakes_in_labelled_sections_are_named() {
        let says = |text: &str, says: &str| {
            let error = error(text);
            assert!(error.contains(says), "{error}");
        };
        let on = "[modules]\nenabled = ['date.a']\n";
        says(on, "no [date.a] section");
        says(&format!("{on}{DATE}"), "no [date.a] section");
        says(&format!("{on}{DATE}a = 'text'"), "no [date.a] section");
        says(
            &format!("{on}[date.a]\ny = 1"),
            "[date.a] missing field `x`",
        );
        let section = "[date.a]\nx = 1\ny = 1\nsize = 1\n";
        says(
            &format!("{on}{section}colour = 1"),
            "[date.a] unknown field",
        );
        says(
            &format!("{on}{section}[date.a.b]\nx = 1"),
            "[date.a] unknown field `b`",
        );
        says(&format!("{on}{section}[wether.a]\nx = 1"), "\"wether\"");
        let plain = "[modules]\nenabled = ['date']\n";
        says(&format!("{plain}{section}"), "no [date] section");
        says(
            &format!("{plain}{DATE}[date.colour]\nred = 1"),
            "[date] unknown field `colour`",
        );
        says(
            &format!("{plain}{DATE}[date.format]\na = 1"),
            "[date] invalid type",
        );
        for (name, why) in [
            ("dat.a", "called \"dat\""),
            ("date.", "label"),
            ("date.a.b", "label"),
            ("date.a b", "label"),
            ("date.a', 'date.a", "twice"),
        ] {
            says(&format!("[modules]\nenabled = ['{name}']\n{section}"), why);
        }
    }

    const PLACE: &str = "x = 1\ny = 1\nsize = 1\n";

    #[test]
    fn mistakes_leave_out_values() {
        let quote = "[home-assistant]\nurl = 'x'\ntoken = \"secret\nx = 1\n";
        let error_text = error(quote);
        assert!(error_text.starts_with("line 3: "), "{error_text}");
        assert!(!error_text.contains("secret"), "{error_text}");
        assert!(!export(quote).unwrap_err().contains("secret"));
        for value in ["'12.345, expected `x'", "[12.345]", "true"] {
            let place = "x = 1\ny = 1\nsize = 1\nlongitude = 1";
            let weather =
                format!("[modules]\nenabled = ['weather']\n[weather]\n{place}\nlatitude = {value}");
            let error = error(&weather);
            assert!(
                error.contains("expected f64") && !error.contains("12.345"),
                "{error}"
            );
        }
        let night = "[modules]\nenabled = []\n[night]\nfrom = 'sunset'\nto = 'sunrise'\nlatitude = '12.345'";
        assert!(!error(night).contains("12.345"));
    }

    #[test]
    fn pages_are_read_in_order() {
        let text = format!(
            "[pages]\nzoo = {{ enabled = ['clock', 'date.a'], from = '20:00', to = '08:00' }}\n\
            every = '30s'\nart = {{ enabled = ['clock'] }}\nempty = {{ enabled = [] }}\n\
            [modules]\nenabled = ['news']\n[news]\n{PLACE}feeds = ['https://x.test']\n\
            [clock]\n{PLACE}[date.a]\n{PLACE}"
        );
        let config = check(&text, Path::new("mantel.toml")).unwrap();
        let names: Vec<_> = config.modules.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["news", "clock", "date.a"]);
        let page = |name: &str, modules: &[&str], hours| Page {
            name: name.into(),
            modules: modules.iter().map(|m| m.to_string()).collect(),
            hours,
        };
        let evening = Hours::new("20:00", "08:00").ok();
        assert_eq!(
            config.pages,
            [
                page("zoo", &["clock", "date.a"], evening),
                page("art", &["clock"], None),
                page("empty", &[], None),
            ]
        );
        assert_eq!(config.every_ms, 30_000);
        assert!(export(&text).unwrap().contains("[pages.zoo]"));

        let without_modules = format!("[pages.a]\nenabled = ['date']\n{DATE}");
        let config = check(&without_modules, Path::new("mantel.toml")).unwrap();
        assert_eq!((config.pages.len(), config.every_ms), (1, 60_000));
        check(&format!("[modules]\n{without_modules}"), Path::new("m")).unwrap();
        // A label that forgot its place is still a section of its own.
        let forgot = "[pages.a]\nenabled = ['date.b']\n[date.b]\ncolor = '#fff'";
        assert!(error(forgot).contains("[date.b] missing field `x`"));
    }

    #[test]
    fn mistakes_in_pages_are_named() {
        let on = format!("[modules]\nenabled = ['date']\n{DATE}[clock]\n{PLACE}");
        for (pages, says) in [
            ("every = '4s'", "[pages] every is \"4s\""),
            ("every = '-1m'", "[pages] every"),
            (
                "every = 30",
                "[pages] every is \"30\", but has to look like",
            ),
            ("every = '99999999h'", "a year"),
            ("evry = '1m'", "no setting \"evry\""),
            ("[pages.a]", "[pages.a] missing field `enabled`"),
            (
                "[pages.a]\nenabled = ['date']",
                "[pages.a] \"date\" is in [modules]",
            ),
            (
                "[pages.a]\nenabled = ['clock', 'clock']",
                "[pages.a] \"clock\" is enabled twice",
            ),
            (
                "[pages.a]\nenabled = ['cloc']",
                "[pages.a] there is no module called \"cloc\"",
            ),
            (
                "[pages.a]\nenabled = ['clock.']",
                "[pages.a] \"clock.\" needs a label",
            ),
            (
                "[pages.a]\nenabled = []\nfrom = '08:00'",
                "[pages.a] from also needs to",
            ),
            (
                "[pages.a]\nenabled = []\nto = '08:00'",
                "[pages.a] to also needs from",
            ),
            (
                "[pages.a]\nenabled = []\nfrom = '8'\nto = '09:00'",
                "[pages.a] from is \"8\"",
            ),
            (
                "[pages.a]\nenabled = []\nfrom = '08:00'\nto = '08:00'",
                "[pages.a] from and to",
            ),
            (
                "[pages.a]\nenabled = []\nstay = '5s'",
                "[pages.a] unknown field `stay`",
            ),
            ("[pages.'a b']\nenabled = []", "\"a b\" has to be made of"),
        ] {
            let error = error(&format!("{on}[pages]\n{pages}"));
            assert!(error.contains(says), "{error}");
        }
        assert!(error("[pages]\nevery = '1m'").contains("no [modules] section"));
        assert!(error("[modules]").contains("missing field `enabled`"));
        assert!(error("pages = 1").contains("[pages]"));
    }

    #[test]
    fn languages_are_known() {
        let language = |code: &str| {
            let text = format!("[modules]\nenabled = []\n[screen]\nlanguage = '{code}'");
            parse(&text).map(|config| config.words.code)
        };
        assert_eq!(language("en"), Ok("en"));
        let error = language("xx").unwrap_err();
        assert!(
            error.starts_with("[screen] ") && error.contains("en"),
            "{error}"
        );
        let none = parse("[modules]\nenabled = []").unwrap();
        assert_eq!(none.words.code, "en");
    }

    #[test]
    fn a_night_has_hours_and_a_light() {
        let read = |settings: &str| {
            let text = format!("[modules]\nenabled = []\n[night]\n{settings}");
            assert!(parse(&text).is_err() || export(&text).unwrap().contains("[night]"));
            parse(&text).map(|config| config.night.unwrap().light)
        };
        let hours = "from = '23:00'\nto = '07:00'\n";
        let with = |more: &str| read(&format!("{hours}{more}"));
        assert_eq!(with(""), Ok(Light::Off));
        assert_eq!(with("screen = 'dim'"), Ok(Light::Dim(0.7)));
        assert_eq!(
            with("screen = 'dim'\nbrightness = 75"),
            Ok(Light::Dim(0.25))
        );
        for (settings, says) in [
            (with("brightness = 30"), "needs screen = \"dim\""),
            (with("screen = 'dim'\nbrightness = 4"), "from 5 to 95"),
            (with("screen = 'dim'\nbrightness = nan"), "from 5 to 95"),
            (with("screen = 'dark'"), "unknown variant `dark`"),
            (read("from = '23:00'"), "missing field `to`"),
            (read("from = '23'\nto = '07:00'"), "from is \"23\""),
            (
                read("from = 'sunset'\nto = '07:00'"),
                "\"sunset\" also needs",
            ),
            (
                read("from = 'sunset'\nto = 'sunrise'\nlatitude = 10"),
                "also needs latitude",
            ),
            (
                with("latitude = 38.8895\nlongitude = -77.0353"),
                "are only for",
            ),
            (
                read("from = '22:00'\nto = 'sunrise'\nlatitude = 99\nlongitude = 0"),
                "from -90 to 90",
            ),
        ] {
            let error = settings.unwrap_err();
            assert!(
                error.starts_with("[night] ") && error.contains(says),
                "{error}"
            );
        }
        assert!(error("night = 5").contains("[night]"));

        let sun = "from = 'sunset'\nto = 'sunrise'\nlatitude = 12.5\nlongitude = -33.5";
        assert_eq!(read(sun), Ok(Light::Off));
        let shown = export(&format!("[modules]\nenabled = []\n[night]\n{sun}")).unwrap();
        assert!(shown.contains("sunset") && !shown.contains("12.5") && !shown.contains("33.5"));
    }

    #[test]
    fn fonts_are_found_next_to_the_config() {
        let folder = std::env::temp_dir().join(format!("mantel-font-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.ttf"), [0, 1, 0, 0, 9]).unwrap();
        std::fs::write(folder.join("b.ttf"), "text").unwrap();
        let path = folder.join("mantel.toml");
        let with = |font: &str| {
            let text = format!(
                "[screen]\nfont = 'a.ttf'\n[modules]\nenabled = ['date']\n{DATE}font = '{font}'"
            );
            parse(&text).unwrap().fonts(&path)
        };
        assert_eq!(with("a.ttf").unwrap().len(), 1);
        assert!(with("b.ttf").err().unwrap().contains("[date]"));
        assert!(with("c.ttf").err().unwrap().contains("cannot read"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn export_hides_what_is_private_in_labelled_sections() {
        let place = "x = 1\ny = 1\nsize = 1\n";
        for enabled in ["", "'weather', 'weather.a', 'images.a', 'script.a'"] {
            let text = format!(
                "[modules]\nenabled = [{enabled}]\n\
                [weather]\n{place}latitude = 11.5\nlongitude = 22.5\n\
                [weather.a]\n{place}latitude = 33.5\nlongitude = 44.5\nunits = 'metric'\n\
                [images.a]\n{place}key_id = 'secret1'\nsecret_key = 'secret2'\n\
                link = 'https://secret3.test/b'\n\
                [images.unplaced]\nkey_id = 'secret4'\n\
                [script.a]\n{place}command = 'curl -u me:secret5 x.test'\n\
                [script.b]\ncommand = 'secret6'"
            );
            let shown = export(&text).unwrap();
            for private in ["11.5", "22.5", "33.5", "44.5", "secret"] {
                assert!(
                    !shown.replace("secret_key", "").contains(private),
                    "{shown}"
                );
            }
            assert_eq!(shown.matches(HIDDEN).count(), 10, "{shown}");
            assert!(shown.contains("[weather.a]") && shown.contains("metric"));
        }
    }

    #[test]
    fn export_hides_what_it_does_not_recognize() {
        let place = "x = 111\ny = 1\nsize = 1\ntitle = 'Kept'\n";
        for name in ["script", "script.a"] {
            for enabled in ["'date'", &format!("'date', '{name}'")] {
                let text = format!(
                    "[modules]\nenabled = [{enabled}]\n{DATE}color = '#abc'\n[{name}]\n{place}\
                    comand = 'curl -u me:secret'\ntokn = 'secret'\nlatitud = 12.5\ncard = true\n\
                    born = 1999-01-02\nlist = ['secret', 7777]\nshow = false\n\
                    more = {{ key = 'secret', deep = 8888 }}"
                );
                let shown = export(&text).unwrap();
                for private in ["secret", "12.5", "1999", "7777", "8888"] {
                    assert!(!shown.contains(private), "{shown}");
                }
                for kept in [
                    "111",
                    "Kept",
                    "comand",
                    "card = true",
                    "show = false",
                    "#abc",
                ] {
                    assert!(shown.contains(kept), "{kept}: {shown}");
                }
            }
        }
        let shown = export("script = 'secret'\n[modules]\nenabled = []").unwrap();
        assert!(!shown.contains("secret"));
    }

    #[test]
    fn a_mistake_hides_only_its_own_section() {
        let place = "x = 1\ny = 1\nsize = 1\n";
        let text = format!(
            "[modules]\nenabled = []\n[date]\n{place}format = '%A'\n\
            [date.a]\n{place}format = '%B'\ncolour = 'red'\n[date.b]\n{place}format = '%Y'"
        );
        let shown = export(&text).unwrap();
        assert!(shown.contains("%A") && shown.contains("%Y"), "{shown}");
        assert!(!shown.contains("%B") && !shown.contains("red"), "{shown}");
    }

    #[test]
    fn export_changes_nothing_in_a_public_config() {
        let text = "[modules]\nenabled = [\"date.a\"]\n\n[date.a]\nx = 1\ny = \"5%\"\nsize = 1\n\
            format = \"%A\"\n\n[date]\nx = 1\ncolor = \"#fff\"\n\n[screen]\nstats = true\n";
        let exported: Table = export(text).unwrap().parse().unwrap();
        assert_eq!(exported, text.parse::<Table>().unwrap());
    }

    #[test]
    fn export_hides_what_is_private() {
        let mut value: Value =
            "a = 'https://x.test/k'\nb = ['webcal://y']\nkey = 5\nc = 'shown'\n[d]\nkey = 'k'"
                .parse::<Table>()
                .unwrap()
                .into();
        hide(&mut value, &["key"]);
        let shown = value.to_string();
        assert!(!shown.contains("://") && !shown.contains('5') && !shown.contains("'k'"));
        assert!(shown.contains("shown"));
        assert_eq!(shown.matches(HIDDEN).count(), 4);
        let exported = export(STARTER).unwrap();
        assert!(!exported.contains("# Every module"));
        parse(&exported).unwrap();
    }
}
