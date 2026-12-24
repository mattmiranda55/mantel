//! The example layouts that `mantel init <layout>` writes.

const LAYOUTS: [(&str, &str); 5] = [
    ("family", include_str!("layouts/family.toml")),
    ("desk", include_str!("layouts/desk.toml")),
    ("agenda", include_str!("layouts/agenda.toml")),
    ("photos", include_str!("layouts/photos.toml")),
    ("pages", include_str!("layouts/pages.toml")),
];

pub fn find(name: &str) -> Result<&'static str, String> {
    let layout = LAYOUTS.iter().find(|(known, _)| *known == name);
    layout.map(|(_, text)| *text).ok_or_else(|| {
        let names = LAYOUTS.map(|(known, _)| known).join(", ");
        format!("there is no layout called {name:?}. The layouts are: {names}")
    })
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
                .contains("family, desk, agenda, photos, pages")
        );
    }
}
