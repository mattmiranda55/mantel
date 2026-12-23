//! Reads `mantel.toml`: which modules are on, and a section for each.

use crate::modules::{KINDS, Kind};
use serde::Deserialize;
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
    /// Shows frame rate, CPU, memory and temperature, and logs them once a minute.
    pub stats: bool,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            background: "#000000".into(),
            stats: false,
        }
    }
}

/// An enabled module.
pub struct Entry {
    pub kind: &'static Kind,
    pub place: Place,
    /// Its section without the settings in `Place`.
    pub settings: Table,
}

/// Where a module goes. Every module's section has these.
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
}

const PLACE_KEYS: [&str; 5] = ["x", "y", "size", "anchor", "layer"];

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

fn known() -> String {
    KINDS.iter().map(|k| k.name).collect::<Vec<_>>().join(", ")
}

fn section<T: serde::de::DeserializeOwned>(name: &str, table: Table) -> Result<T, String> {
    table
        .try_into()
        .map_err(|e: toml::de::Error| format!("[{name}] {}", e.message()))
}

pub fn parse(text: &str) -> Result<Config, String> {
    let mut file: Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let mut take = |name: &str| match file.remove(name) {
        None => Ok(None),
        Some(Value::Table(table)) => Ok(Some(table)),
        Some(_) => Err(format!("{name} has to be a section: [{name}]")),
    };

    let screen: Screen = match take("screen")? {
        Some(table) => section("screen", table)?,
        None => Screen::default(),
    };
    if rune::color::hex(&screen.background).is_none() {
        return Err(format!(
            "[screen] background {:?} is not like \"#000000\"",
            screen.background
        ));
    }
    let modules = take("modules")?.ok_or("there is no [modules] section")?;
    let Modules { enabled } = section("modules", modules)?;

    let mut entries: Vec<Entry> = Vec::new();
    for name in &enabled {
        let kind = kind(name).ok_or(format!(
            "[modules] there is no module called {name:?}. The modules are: {}",
            known()
        ))?;
        if entries.iter().any(|entry| entry.kind.name == kind.name) {
            return Err(format!("[modules] {name:?} is enabled twice"));
        }
        let mut settings =
            take(name)?.ok_or(format!("{name:?} is enabled but has no [{name}] section"))?;
        let place = PLACE_KEYS
            .iter()
            .filter_map(|key| settings.remove_entry(*key))
            .collect();
        entries.push(Entry {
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

/// Reads the config and makes sure that every enabled module accepts its settings.
pub fn check(text: &str) -> Result<Config, String> {
    let config = parse(text)?;
    for entry in &config.modules {
        entry.build()?;
    }
    Ok(config)
}

impl Entry {
    pub fn build(&self) -> Result<Box<dyn crate::modules::Module>, String> {
        (self.kind.build)(self.settings.clone()).map_err(|e| format!("[{}] {e}", self.kind.name))
    }
}

/// The config without links, private settings or comments, to show to other people.
pub fn export(text: &str) -> Result<String, String> {
    parse(text)?;
    let mut file: Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    for (name, value) in &mut file {
        let private = kind(name).map_or(&[][..], |kind| kind.private);
        hide(value, private);
    }
    toml::to_string(&file).map_err(|e| e.to_string())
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
        check(text).err().unwrap()
    }

    #[test]
    fn the_starter_config_works() {
        let config = check(STARTER).unwrap();
        let names: Vec<_> = config.modules.iter().map(|m| m.kind.name).collect();
        assert_eq!(names, ["flip-clock", "date"]);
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
        assert!(error("[modules]\nenabled = ['dat']").contains("flip-clock, date"));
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
        check(&exported).unwrap();
    }
}
