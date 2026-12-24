//! `[updates]`: a line that only shows while there is a newer version of mantel.

mod releases;

use super::fetch::{self, Fetch};
use super::{Kind, Look, Module, Poll, Update, Wake, color, settings};
use crate::words::fill;
use rune::{Color, El, TextStyle, el, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "updates",
    private: &[],
    build,
};

const LOOK_AGAIN: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    color: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            color: "#999999".into(),
        }
    }
}

struct Updates {
    /// The newer version, if there is one.
    fetch: Option<Fetch<Option<String>>>,
    color: Color,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    Ok(Box::new(Updates {
        fetch: None,
        color: color(&s.color)?,
    }))
}

impl Updates {
    fn newer(&self) -> Option<&String> {
        self.fetch.as_ref()?.value.as_ref()?.as_ref()
    }
}

impl Module for Updates {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let agent = fetch::agent();
            let look = move |_: &dyn Fn(_)| releases::fetch(&agent);
            Fetch::start(cx.name, cx.waker, LOOK_AGAIN, look)
        });
        Update {
            changed: fetch.listen(),
            wake: Wake::Never,
        }
    }

    fn is_empty(&self) -> bool {
        self.newer().is_none()
    }

    fn view(&self, look: &Look) -> El {
        let Some(version) = self.newer() else {
            return el();
        };
        text(fill(look.words.new_version, version))
            .font(TextStyle::new(look.size, 500.0).family(look.font))
            .color(self.color)
            .align(look.align)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        assert_eq!(try_build(""), None);
        assert_eq!(try_build("color = '#fff'"), None);
        assert!(try_build("every = '1h'").unwrap().contains("every"));
    }
}
