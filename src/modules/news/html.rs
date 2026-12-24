//! Turns the HTML that feeds use in their texts into plain text.

use quick_xml::escape::resolve_html5_entity;

/// These can be in the middle of a word or before a comma.
const INLINE: [&str; 14] = [
    "a", "abbr", "b", "code", "em", "font", "i", "s", "small", "span", "strong", "sub", "sup", "u",
];

/// More than any start of an article needs, because odd text is slow to read.
const LONGEST: usize = 20_000;

/// The text on one line, without tags and with its entities as letters.
pub fn plain(html: &str) -> String {
    read(html, false)
}

/// The same for a title, which only loses tags like `<i>`, because `Vec<T>` can be a part of it.
pub fn title(html: &str) -> String {
    read(html, true)
}

fn read(html: &str, only_inline: bool) -> String {
    let mut text = String::new();
    let end = html
        .char_indices()
        .nth(LONGEST)
        .map_or(html.len(), |(at, _)| at);
    let mut rest = &html[..end];
    while let Some(at) = rest.find(['<', '&']) {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        let found = tag(rest, only_inline).or_else(|| entity(rest));
        // Without a match it is only a letter.
        let (letters, after) = found.unwrap_or_else(|| (rest[..1].into(), &rest[1..]));
        text.push_str(&letters);
        rest = after;
    }
    text.push_str(rest);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a tag at the start stands for, and what comes after it.
fn tag(text: &str, only_inline: bool) -> Option<(String, &str)> {
    let inside = text.strip_prefix('<')?;
    if let Some(comment) = inside.strip_prefix("!--").filter(|_| !only_inline) {
        return Some((String::new(), comment.split_once("-->")?.1));
    }
    if !inside.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
        return None;
    }
    let (inside, after) = inside.split_once('>')?;
    let name = inside.trim_start_matches('/');
    let name = name.split(|c: char| !c.is_ascii_alphanumeric()).next()?;
    if INLINE.iter().any(|each| each.eq_ignore_ascii_case(name)) {
        return Some((String::new(), after));
    }
    if only_inline {
        return None;
    }
    let after = match name.to_ascii_lowercase().as_str() {
        "script" if !inside.starts_with('/') => after.split_once("</script")?.1,
        "style" if !inside.starts_with('/') => after.split_once("</style")?.1,
        _ => return Some((" ".into(), after)),
    };
    Some((String::new(), after.split_once('>')?.1))
}

fn entity(text: &str) -> Option<(String, &str)> {
    let (name, after) = text.strip_prefix('&')?.split_once(';')?;
    let letters = match name.strip_prefix('#') {
        Some(number) => {
            let number = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(number.ok()?)?.to_string()
        }
        None => resolve_html5_entity(name)?.to_owned(),
    };
    Some((letters, after))
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, plain, title};

    #[test]
    fn html_becomes_plain_text() {
        for (html, text) in [
            ("Just text", "Just text"),
            (
                "<p>One.</p><p>Two <b>big</b>, <a href=\"https://x.test/?a>\">",
                "One. Two big, \">",
            ),
            ("<img src='x.png'/>One<br/>two<br>three", "One two three"),
            (
                "Ben&#8217;s &amp; Jerry&#x2019;s&nbsp;&hellip;",
                "Ben’s & Jerry’s …",
            ),
            ("H<sub>2</sub>O<!-- <p>no</p> -->", "H2O"),
            ("5 < 6 & 7 > 6", "5 < 6 & 7 > 6"),
            (
                "AT&T; <3 &nosuch; &#xFFFFFFFF; &#0x;",
                "AT&T; <3 &nosuch; &#xFFFFFFFF; &#0x;",
            ),
            ("cut in the <mid", "cut in the <mid"),
            ("&lt;b&gt;", "<b>"),
            (" \n\t ", ""),
            ("é<i>é</i>&", "éé&"),
        ] {
            assert_eq!(plain(html), text);
        }
        let style = "<style>p { color: red }</style>Hi<script src='x'>a < b</script >!";
        assert_eq!(plain(style), "Hi!");
        assert_eq!(plain(&"é&".repeat(100_000)).chars().count(), LONGEST);
    }

    #[test]
    fn titles_keep_what_only_looks_like_a_tag() {
        for (html, text) in [
            ("Vec<T> &amp; <i>more</i>", "Vec<T> & more"),
            ("Using <dialog> in <b>2026</b>", "Using <dialog> in 2026"),
            ("A <!-- B", "A <!-- B"),
        ] {
            assert_eq!(title(html), text);
        }
    }
}
