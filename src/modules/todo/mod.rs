//! `[todo]`: a to-do list from a file.

mod list;

use super::fetch::Fetch;
use super::{Kind, Look, Module, Poll, Update, Wake, color, problem, settings, white, whole_path};
use crate::words::fill;
use list::Item;
use rune::{Color, El, TextStyle, col, el, row, text};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "todo",
    private: &["file"],
    build,
};

const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// What a look at the file found. Nothing yet, if the first one failed.
type Found = Option<Result<Vec<Item>, String>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    file: String,
    /// How many to show at most.
    #[serde(default = "eight")]
    items: usize,
    /// Also shows what is done.
    #[serde(default)]
    done: bool,
    #[serde(default = "white")]
    color: String,
}

fn eight() -> usize {
    8
}

struct Todo {
    path: PathBuf,
    fetch: Option<Fetch<Found>>,
    count: usize,
    done: bool,
    color: Color,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if s.items == 0 {
        return Err("items has to be at least 1".into());
    }
    let file = &s.file;
    let path = whole_path(file)?.ok_or(format!(
        "file is {file:?}, but has to start with \"/\" or \"~/\""
    ))?;
    Ok(Box::new(Todo {
        path,
        fetch: None,
        count: s.items,
        done: s.done,
        color: color(&s.color)?,
    }))
}

/// Editors replace a file in steps, so it only fails if it did so twice in a row.
fn look_at(path: &Path, before: &mut Found, failed: &mut bool) -> Found {
    let found = list::read(path);
    let failed_before = std::mem::replace(failed, found.is_err());
    if found.is_ok() || failed_before {
        *before = Some(found);
    }
    before.clone()
}

impl Module for Todo {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let path = self.path.clone();
            let (mut before, mut failed) = (None, false);
            // A failure is a value here, because `Fetch` would wait a minute after it.
            Fetch::start(cx.name, cx.waker, LOOK_AGAIN, move |_| {
                Ok(look_at(&path, &mut before, &mut failed))
            })
        });
        let changed = fetch.listen();
        if changed && let Some(Some(Err(why))) = &fetch.value {
            eprintln!("mantel: [{}] {why}", cx.name);
        }
        Update {
            changed,
            wake: Wake::Never,
        }
    }

    fn view(&self, look: &Look) -> El {
        let h = look.size;
        let items = match self.fetch.as_ref().and_then(|fetch| fetch.value.as_ref()) {
            None | Some(None) => return el(),
            Some(Some(Err(why))) => return problem(look.name, why, look),
            Some(Some(Ok(items))) => items,
        };
        let line = |what: String| {
            text(what)
                .font(TextStyle::new(h, 500.0).family(look.font))
                .color(self.color)
        };
        let items: Vec<_> = items
            .iter()
            .filter(|item| self.done || !item.done)
            .collect();
        let more = items.len().saturating_sub(self.count);
        let last = match (items.len(), more) {
            (0, _) => Some(look.words.nothing_to_do.into()),
            (_, 0) => None,
            (_, more) => Some(fill(look.words.more, &more.to_string())),
        };
        let shown = items.into_iter().take(self.count).map(|item| {
            let circle = el().size(h * 0.62, h * 0.62).radius(h * 0.31);
            let circle = if item.done {
                circle.fill(self.color)
            } else {
                circle.border(h * 0.07, self.color)
            };
            let item_row = row()
                .items_center()
                .gap(h * 0.6)
                .child(circle)
                .child(line(item.text.clone()).truncate().grow(1.0).min_w(0.0));
            if item.done {
                item_row.opacity(0.4)
            } else {
                item_row
            }
        });
        col()
            .w(look.width.unwrap_or(h * 16.0))
            .gap(h * 0.55)
            .children(shown)
            .children(last.map(|last| line(last).opacity(0.6)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        assert_eq!(try_build("file = '~/todo.md'"), None);
        let full = "file = '/a/todo.txt'\nitems = 3\ndone = true\ncolor = '#fff'";
        assert_eq!(try_build(full), None);
        assert!(try_build("").unwrap().contains("file"));
        assert!(try_build("file = 'todo.md'").unwrap().contains("~/"));
        let none = "file = '/a'\nitems = 0";
        assert!(try_build(none).unwrap().contains("items"));
    }

    #[test]
    fn a_file_that_is_being_replaced_is_no_problem() {
        let path = std::env::temp_dir().join(format!("mantel-todo-{}.md", std::process::id()));
        let (mut before, mut failed) = (None, false);
        let mut look = || look_at(&path, &mut before, &mut failed);
        let count = |found: Found| found.map(|found| found.map(|items| items.len()).ok());
        assert_eq!(count(look()), None);
        assert_eq!(count(look()), Some(None));
        std::fs::write(&path, "- [ ] Milk\n").unwrap();
        assert_eq!(count(look()), Some(Some(1)));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(count(look()), Some(Some(1)));
        std::fs::write(&path, "- [ ] Milk\n- [ ] Eggs").unwrap();
        assert_eq!(count(look()), Some(Some(2)));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(count(look()), Some(Some(2)));
        let gone = look().unwrap().unwrap_err();
        assert!(gone.starts_with("there is no file"), "{gone}");
    }
}
