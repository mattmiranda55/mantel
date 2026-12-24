//! Reads to-do lists: Markdown, and todo.txt.

use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub text: String,
    pub done: bool,
}

pub fn read(path: &Path) -> Result<Vec<Item>, String> {
    let text = std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("there is no file {}", path.display()),
        _ => format!("cannot read {}: {e}", path.display()),
    })?;
    let text = String::from_utf8_lossy(&text);
    let text = text.trim_start_matches('\u{feff}');
    let is_txt = path
        .extension()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("txt"));
    Ok(if is_txt {
        todo_txt(text)
    } else {
        text.lines().filter_map(markdown).collect()
    })
}

/// Reads a line like "- [x] Milk".
fn markdown(line: &str) -> Option<Item> {
    let rest = line.trim_start().strip_prefix(['-', '*'])?;
    let rest = rest.strip_prefix([' ', '\t'])?.trim_start();
    let (mark, text) = rest.strip_prefix('[')?.split_once(']')?;
    let done = match mark {
        " " => false,
        "x" | "X" => true,
        _ => return None,
    };
    let text = text.strip_prefix([' ', '\t'])?.trim();
    (!text.is_empty()).then(|| Item {
        text: text.into(),
        done,
    })
}

/// Sorts by priority, with what is done at the end.
fn todo_txt(text: &str) -> Vec<Item> {
    let mut items: Vec<_> = text.lines().filter_map(todo_txt_line).collect();
    items.sort_by_key(|(priority, item)| (item.done, *priority));
    items.into_iter().map(|(_, item)| item).collect()
}

/// Reads a line like "x 2026-12-24 Milk" or "(A) 2026-12-24 Milk +shopping". Without a priority it
/// comes after Z.
fn todo_txt_line(line: &str) -> Option<(char, Item)> {
    let line = line.trim();
    let open = line.strip_prefix("x ");
    let done = open.is_some();
    let mut rest = open.unwrap_or(line).trim_start();
    let mut priority = '~';
    if let Some((mark, after)) = rest.split_once(' ')
        && let Some(letter) = mark.strip_prefix('(').and_then(|m| m.strip_suffix(')'))
        && let Ok(letter @ 'A'..='Z') = letter.parse()
    {
        priority = letter;
        rest = after.trim_start();
    }
    // When it was done, and when it was written down.
    for _ in 0..=usize::from(done) {
        if let Some((day, after)) = rest.split_once(' ')
            && day.parse::<jiff::civil::Date>().is_ok()
        {
            rest = after.trim_start();
        }
    }
    let text = rest.to_owned();
    (!text.is_empty()).then_some((priority, Item { text, done }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(items: &[Item]) -> Vec<String> {
        let mark = |item: &Item| if item.done { "x" } else { "-" };
        items
            .iter()
            .map(|item| format!("{} {}", mark(item), item.text))
            .collect()
    }

    #[test]
    fn markdown_lists() {
        let text = "\
# Shopping
- [ ] Milk
- [x] Bread
* [X] Eggs  \r
\t- [ ] An [organic](https://x.test) one
  * [ ] Ünï [ ] brackets
- Not an item
- [] Not one
- [-] Not one
- [ ]
- [ ]Not one
-[ ] Not one
1. [ ] Not one
[ ] Not one
";
        let items: Vec<_> = text.lines().filter_map(markdown).collect();
        assert_eq!(
            show(&items),
            [
                "- Milk",
                "x Bread",
                "x Eggs",
                "- An [organic](https://x.test) one",
                "- Ünï [ ] brackets"
            ]
        );
    }

    #[test]
    fn todo_txt_lists() {
        let text = "\
Call home @phone

x 2026-12-24 2026-12-20 Done long ago +garden
(B) 2026-12-20 Second
(A) First
x (A) 2026-12-24 Done first
xylophone lesson
(b) Not a priority
2026-12-20 Written down
2026-12-20 2026-12-21 One date is the text
(A)
";
        assert_eq!(
            show(&todo_txt(text)),
            [
                "- First",
                "- Second",
                "- Call home @phone",
                "- xylophone lesson",
                "- (b) Not a priority",
                "- Written down",
                "- 2026-12-21 One date is the text",
                "- (A)",
                "x Done first",
                "x Done long ago +garden",
            ]
        );
        assert!(todo_txt("\n \r\n").is_empty());
    }
}
