//! `[qr]`: a code for phones to scan, to join the WiFi or to open a link.

use super::{Kind, Look, Module, Poll, Update, Wake, settings};
use qrcodegen::{QrCode, QrCodeEcc};
use rune::{Color, El, Image, ImageCache, el};
use serde::Deserialize;
use std::cell::RefCell;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "qr",
    private: &["wifi", "password", "text"],
    build,
};

/// The empty squares that scanners need around a code.
const EDGE: i32 = 4;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// The name of a network.
    wifi: Option<String>,
    password: Option<String>,
    /// A link, or anything else.
    text: Option<String>,
}

struct Qr {
    code: QrCode,
    cache: Option<ImageCache>,
    /// The picture for the last size, as the pixels in a square.
    drawn: RefCell<Option<(u32, Image)>>,
}

/// What phones read as an invitation to a network.
fn invitation(name: &str, password: Option<&str>) -> Result<String, String> {
    let escape = |text: &str| {
        let mut escaped = String::new();
        for c in text.chars() {
            if "\\;,:\"".contains(c) {
                escaped.push('\\');
            }
            escaped.push(c);
        }
        escaped
    };
    if !(1..=32).contains(&name.len()) {
        return Err("wifi has to be a name of 1 to 32 characters".into());
    }
    let name = escape(name);
    let Some(password) = password else {
        return Ok(format!("WIFI:T:nopass;S:{name};;"));
    };
    if !(8..=64).contains(&password.len()) {
        return Err(
            "password has to have 8 to 64 characters. Leave it out for an open network".into(),
        );
    }
    Ok(format!("WIFI:T:WPA;S:{name};P:{};;", escape(password)))
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let text = match (s.wifi, s.password, s.text) {
        (Some(name), password, None) => invitation(&name, password.as_deref())?,
        (None, None, Some(text)) if !text.is_empty() => text,
        (None, Some(_), _) => return Err("password also needs wifi".into()),
        _ => return Err("needs either wifi or text".into()),
    };
    let code = QrCode::encode_text(&text, QrCodeEcc::Medium);
    Ok(Box::new(Qr {
        code: code.map_err(|_| "text is too long for a code")?,
        cache: None,
        drawn: RefCell::default(),
    }))
}

/// Draws a code with that many pixels to a square, and returns its width too.
fn picture(code: &QrCode, square: u32) -> (u32, Vec<u8>) {
    let width = (code.size() + 2 * EDGE) as u32 * square;
    let at = |pixel: u32| (pixel / square) as i32 - EDGE;
    let pixels = (0..width).flat_map(|y| (0..width).map(move |x| (x, y)));
    let bytes = pixels.flat_map(|(x, y)| {
        let dark = code.get_module(at(x), at(y));
        let shade = if dark { 0 } else { 255 };
        [shade, shade, shade, 255]
    });
    (width, bytes.collect())
}

impl Module for Qr {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let changed = self.cache.is_none();
        self.cache
            .get_or_insert_with(|| ImageCache::new(cx.waker.clone()));
        Update {
            changed,
            wake: Wake::Never,
        }
    }

    fn view(&self, look: &Look) -> El {
        let cache = self.cache.as_ref().expect("the first poll makes the cache");
        let squares = (self.code.size() + 2 * EDGE) as f32;
        // Whole pixels, because half ones blur the edges.
        let square = (look.size * look.scale / squares).floor().max(1.0) as u32;
        let mut drawn = self.drawn.borrow_mut();
        if drawn.as_ref().is_none_or(|(size, _)| *size != square) {
            let (width, bytes) = picture(&self.code, square);
            *drawn = Some((square, cache.rgba(width, width, bytes)));
        }
        let image = drawn.as_ref().map(|(_, image)| image.pixels());
        let width = squares * square as f32 / look.scale;
        el().size(width, width)
            .fill(Color::WHITE)
            .pixels(image.expect("it was just drawn"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, square: u32) -> String {
        let code = QrCode::encode_text(text, QrCodeEcc::Medium).unwrap();
        let (width, bytes) = picture(&code, square);
        let width = width as usize;
        assert_eq!(bytes.len(), width * width * 4);
        let shade = |x, y| bytes[(y * width + x) * 4];
        let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, width, shade);
        let codes = image.detect_grids();
        assert_eq!(codes.len(), 1);
        codes[0].decode().unwrap().1
    }

    #[test]
    fn a_scanner_reads_the_code() {
        for text in [
            "https://example.com/menu?a=1",
            "0123456789",
            "Grüße, 你好 🙂",
        ] {
            assert_eq!(read(text, 3), text);
        }
        let long = "a".repeat(1_000);
        assert_eq!(read(&long, 4), long);
        let wifi = invitation("Guests", Some("correct horse")).unwrap();
        assert_eq!(read(&wifi, 5), "WIFI:T:WPA;S:Guests;P:correct horse;;");
    }

    #[test]
    fn invitations_escape_what_has_a_meaning() {
        assert_eq!(
            invitation(r#"Bob's; "Net""#, Some(r"a\b,c:d;e")).unwrap(),
            r#"WIFI:T:WPA;S:Bob's\; \"Net\";P:a\\b\,c\:d\;e;;"#
        );
        assert_eq!(invitation("Café", None).unwrap(), "WIFI:T:nopass;S:Café;;");
    }

    #[test]
    fn bad_settings_are_refused_without_their_values() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        assert_eq!(try_build("wifi = 'Guests'\npassword = '12345678'"), None);
        assert_eq!(try_build("wifi = 'Guests'"), None);
        assert_eq!(try_build("text = 'https://example.com'"), None);
        let long = format!("text = '{}'", "secret".repeat(1_000));
        for (bad, says) in [
            ("", "either"),
            ("text = ''", "either"),
            ("wifi = 'secret'\ntext = 'secret'", "either"),
            ("password = 'secret12'", "needs wifi"),
            ("text = 'a'\npassword = 'secret12'", "needs wifi"),
            ("wifi = ''", "1 to 32"),
            ("wifi = 'Guests'\npassword = 'secret'", "8 to 64"),
            ("wifi = 'Guests'\npassword = 12345678", "expected a string"),
            (&long, "too long"),
        ] {
            let error = try_build(bad).unwrap();
            assert!(error.contains(says), "{error}");
            assert!(
                !error.contains("secret") && !error.contains("1234"),
                "{error}"
            );
        }
    }
}
