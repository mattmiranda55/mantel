//! Reads `mantel.toml`: which modules are on, and a section for each.

use crate::modules::{KINDS, Kind};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use toml::{Table, Value};

/// What `mantel init` writes.
pub const STARTER: &str = include_str!("starter.toml");

const HIDDEN: &str = "<hidden>";

pub struct Config {
    pub screen: Screen,
    pub modules: Vec<Entry>,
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
    enabled: Vec<String>,
}

fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| kind.name == name)
}

/// Finds the kind in "date" or "date.paris".
fn enabled_kind(name: &str) -> Result<&'static Kind, String> {
    let (kind_name, label) = match name.split_once('.') {
        Some((kind_name, label)) => (kind_name, Some(label)),
        None => (name, None),
    };
    let kind = kind(kind_name).ok_or(format!(
        "[modules] there is no module called {kind_name:?}. The modules are: {}",
        known()
    ))?;
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if label.is_some_and(|label| label.is_empty() || !label.chars().all(allowed)) {
        return Err(format!(
            "[modules] {name:?} needs a label after the dot, made of letters, digits, - and _"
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
        .map_err(|e: toml::de::Error| format!("[{name}] {}", e.message()))
}

fn take(file: &mut Table, name: &str) -> Result<Option<Table>, String> {
    match file.remove(name) {
        None => Ok(None),
        Some(Value::Table(table)) => Ok(Some(table)),
        Some(_) => Err(format!("{name} has to be a section: [{name}]")),
    }
}

pub fn parse(text: &str) -> Result<Config, String> {
    let mut file: Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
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
    let modules = take(&mut file, "modules")?.ok_or("there is no [modules] section")?;
    let Modules { enabled } = section("modules", modules)?;

    let mut labelled = take_labelled(&mut file, &enabled);

    let mut entries: Vec<Entry> = Vec::new();
    for name in &enabled {
        let kind = enabled_kind(name)?;
        if entries.iter().any(|entry| entry.name == *name) {
            return Err(format!("[modules] {name:?} is enabled twice"));
        }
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
        modules: entries,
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
    if let Some(rest) = name.strip_prefix("~/") {
        let home = std::env::var("HOME").map_err(|e| format!("HOME: {e}"))?;
        return Ok(Path::new(&home).join(rest));
    }
    Ok(config.parent().expect("the config is a file").join(name))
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
    let mut file: Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let mut plain = file.clone();
    let labelled = take_labelled(&mut plain, &enabled);
    for (name, value) in &mut file {
        match (kind(name), value) {
            (None, value) => hide(value, &[]),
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
