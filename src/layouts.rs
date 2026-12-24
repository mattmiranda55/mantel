//! The example layouts that `mantel init <layout>` writes.

use crate::mistakes::unknown;

const LAYOUTS: [(&str, &str); 8] = [
    ("family", include_str!("layouts/family.toml")),
    ("desk", include_str!("layouts/desk.toml")),
    ("agenda", include_str!("layouts/agenda.toml")),
    ("photos", include_str!("layouts/photos.toml")),
    ("pages", include_str!("layouts/pages.toml")),
    ("kitchen", include_str!("layouts/kitchen.toml")),
    ("hallway", include_str!("layouts/hallway.toml")),
    ("night", include_str!("layouts/night.toml")),
];

/// The list that a layout with a to-do list starts with, at the path that the layout names.
pub const TODO: (&str, &str) = ("~/todo.md", include_str!("layouts/todo.md"));

pub fn find(name: &str) -> Result<&'static str, String> {
    let layout = LAYOUTS.iter().find(|(known, _)| *known == name);
    layout
        .map(|(_, text)| *text)
        .ok_or_else(|| unknown("layout", name, &LAYOUTS.map(|(known, _)| known)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cli, config};
    use std::path::Path;

    #[test]
    fn every_layout_works_and_is_in_the_help() {
        for (name, text) in LAYOUTS {
            let checked = config::check(text, Path::new("mantel.toml"));
            assert_eq!(checked.err(), None, "{name}");
            assert!(cli::HELP.contains(&format!("\n  {name} ")), "{name}");
        }
    }

    #[test]
    fn an_unknown_layout_lists_the_others() {
        assert!(find("desk").unwrap().contains("[clock]"));
        assert!(
            find("office")
                .unwrap_err()
                .contains("family, desk, agenda, photos, pages, kitchen")
        );
    }
}
