//! Says what is wrong with a config, where that is, and what was probably meant.

use toml::Value;
use toml::de::{DeTable, Error};

/// How many letters have to change to turn one word into another. Two that swapped places count once.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut cost = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            cost[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let swap = usize::from(a[i - 1] != b[j - 1]);
                let changed = cost[i - 1][j - 1] + swap;
                changed.min(cost[i - 1][j] + 1).min(cost[i][j - 1] + 1)
            };
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cost[i][j] = cost[i][j].min(cost[i - 2][j - 2] + 1);
            }
        }
    }
    cost[a.len()][b.len()]
}

/// The name that was probably meant, if one is clearly closer than the others.
pub fn closest<'a>(name: &str, known: &[&'a str]) -> Option<&'a str> {
    let name = name.to_lowercase();
    let far = |known: &&str| distance(&name, known);
    let best = known.iter().copied().min_by_key(far)?;
    let same = known
        .iter()
        .filter(|known| far(known) == far(&best))
        .count();
    let close = far(&best) <= (name.chars().count() / 3).max(1);
    (close && same == 1).then_some(best)
}

/// `what` is "module" or "setting", for example.
pub fn unknown(what: &str, name: &str, known: &[&str]) -> String {
    let rest = match closest(name, known) {
        Some(meant) => format!("Did you mean {meant:?}?"),
        None => format!("The {what}s are: {}", known.join(", ")),
    };
    format!("there is no {what} called {name:?}. {rest}")
}

/// What is wrong with a setting. It leaves out most values, because one can be a key or a location. `more`
/// are settings that the section can have as well.
pub fn explain(e: &Error, more: &[&str]) -> String {
    let whole = e.to_string();
    let key = whole.trim_end().lines().last();
    let key = key.and_then(|line| line.strip_prefix("in `")?.strip_suffix('`'));
    let message = e.message();
    let quoted = |list: &'_ str| -> Vec<String> {
        let names = list.split('`').skip(1).step_by(2);
        names.map(str::to_owned).collect()
    };
    let subject = key.unwrap_or("it");
    let known = message.split_once("`, ").map_or("", |(_, known)| known);
    let named = quoted(message);
    let known = quoted(known);
    let mut known: Vec<_> = known.iter().map(String::as_str).collect();
    if message.starts_with("unknown field") {
        if key.is_none() {
            known.extend(more);
        }
        let problem = unknown("setting", &named[0], &known);
        return key.map_or(problem.clone(), |key| format!("{key}: {problem}"));
    }
    if message.starts_with("unknown variant") {
        let known: Vec<_> = known.iter().map(|known| format!("{known:?}")).collect();
        return format!(
            "{subject} is {:?}, but can only be {}",
            named[0],
            known.join(" or ")
        );
    }
    if message.starts_with("missing field") {
        let missing = format!("{} is missing", named[0]);
        return key.map_or(missing.clone(), |key| format!("{key}: {missing}"));
    }
    if let Some(what) = message.strip_prefix("invalid type: ") {
        let (found, wanted) = what.rsplit_once(", expected ").unwrap_or((what, ""));
        let wanted = wanted_kind(wanted);
        return match found_kind(found) {
            Some(found) => format!("{subject} is {found}, but has to be {wanted}"),
            None => format!("{subject} has to be {wanted}"),
        };
    }
    if message.starts_with("invalid value: ") {
        return format!("{subject} is too low or too high");
    }
    key.map_or(message.to_owned(), |key| format!("{key} {message}"))
}

fn found_kind(found: &str) -> Option<&'static str> {
    Some(match found.split(' ').next()? {
        "string" => "text",
        "integer" => "a number",
        "floating" => "a number with a point",
        "boolean" => "true or false",
        "sequence" => "a list",
        "map" => "a section",
        _ => return None,
    })
}

fn wanted_kind(wanted: &str) -> &str {
    match wanted {
        "a string" | "string only" => "text in quotes",
        "a boolean" => "true or false",
        "a sequence" => "a list",
        "f32" | "f64" => "a number",
        "u8" | "u16" | "u32" | "u64" | "usize" | "i32" | "i64" => "a whole number",
        wanted if wanted.starts_with("struct") => "a section",
        wanted => wanted,
    }
}

/// What can be a name in a message, where "when.from" is also "when".
pub fn words(message: &str) -> impl Iterator<Item = &str> {
    let in_name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.';
    message
        .split(move |c| !in_name(c))
        .filter(|word| !word.is_empty())
        .flat_map(|word| {
            let outer = word.split_once('.').map(|(outer, _)| outer);
            [Some(word), outer.filter(|outer| !outer.is_empty())]
        })
        .flatten()
}

fn line_at(text: &str, at: usize) -> usize {
    text.bytes().take(at).filter(|byte| *byte == b'\n').count() + 1
}

/// Finds the line that a message like "[date] color ..." is about.
fn find(text: &str, file: &DeTable, message: &str) -> Option<usize> {
    let (section, message) = message.strip_prefix('[')?.split_once(']')?;
    let mut table = file;
    let mut at = None;
    for name in section.split('.') {
        let (key, value) = table.get_key_value(name)?;
        at = Some(key.span().start);
        match value.get_ref().as_table() {
            Some(inner) => table = inner,
            None => break,
        }
    }
    let in_list = |word: &str| {
        let lists = table
            .values()
            .filter_map(|value| value.get_ref().as_array());
        let mut values = lists.flat_map(|list| list.iter());
        let found = values.find(|value| value.get_ref().as_str() == Some(word));
        found.map(|value| value.span().start)
    };
    let exact = words(message).find_map(|word| {
        let key = table.get_key_value(word).map(|(key, _)| key.span().start);
        key.or_else(|| in_list(word))
    });
    exact.or(at).map(|at| line_at(text, at))
}

/// Puts the number of its line before each mistake, and the first line first.
pub fn locate(text: &str, mistakes: Vec<String>) -> String {
    let (file, _) = DeTable::parse_recoverable(text);
    let found = mistakes
        .into_iter()
        .map(|mistake| (find(text, file.get_ref(), &mistake), mistake));
    let mut found: Vec<_> = found.collect();
    found.sort_by_key(|(line, _)| *line);
    let lines = found.into_iter().map(|(line, mistake)| match line {
        Some(line) => format!("line {line}: {mistake}"),
        None => mistake,
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// What isn't TOML. It leaves out the lines themselves, because they can hold a key.
pub fn syntax(text: &str) -> Option<String> {
    let (_, errors) = DeTable::parse_recoverable(text);
    let line = |e: &Error| e.span().map_or(1, |span| line_at(text, span.start));
    let mut lines: Vec<_> = errors.iter().map(|e| (line(e), e.message())).collect();
    lines.sort_by_key(|(line, _)| *line);
    // One mistake can lead to more of them on its line.
    lines.dedup_by_key(|(line, _)| *line);
    let lines = lines
        .iter()
        .map(|(line, message)| format!("line {line}: {message}"));
    let lines: Vec<_> = lines.collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Reads a section, and again without each setting that was wrong, so that `mistakes` gets all of them.
pub fn read_all<T>(
    name: &str,
    mut section: toml::Table,
    mistakes: &mut Vec<String>,
    read: impl Fn(toml::Table) -> Result<T, String>,
) -> Option<T> {
    let mut wrong: Vec<String> = Vec::new();
    loop {
        let problem = match read(section.clone()) {
            Ok(value) => return wrong.is_empty().then_some(value),
            Err(problem) => problem,
        };
        // This one only comes from what is left out.
        let about = problem.split(", but ").next().unwrap_or_default();
        let about = about.split(" has to ").next().unwrap_or_default();
        if words(about).any(|word| wrong.iter().any(|wrong| wrong == word)) {
            return None;
        }
        mistakes.push(format!("[{name}] {problem}"));
        let key = words(&problem).find(|word| section.contains_key(*word))?;
        let _: Option<Value> = section.remove(key);
        wrong.push(key.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_name_is_found() {
        let modules = [
            "clock",
            "flip-clock",
            "date",
            "weather",
            "news",
            "text",
            "qr",
        ];
        for (typed, meant) in [
            ("wether", Some("weather")),
            ("Weather", Some("weather")),
            ("wheater", Some("weather")),
            ("clok", Some("clock")),
            ("flipclock", Some("flip-clock")),
            ("dtae", Some("date")),
            ("tex", Some("text")),
            // Not clearly one of them.
            ("te", None),
            ("photos", None),
            ("", None),
            ("ä", None),
        ] {
            assert_eq!(closest(typed, &modules), meant, "{typed}");
        }
        assert_eq!(closest("z", &["x", "y"]), None);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("abcd", "acbd"), 1);
        assert!(
            unknown("module", "photos", &modules)
                .ends_with("The modules are: clock, flip-clock, date, weather, news, text, qr")
        );
    }
}
