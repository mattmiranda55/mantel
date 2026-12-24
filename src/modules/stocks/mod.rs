//! `[stocks]`: the prices of stocks and funds.

mod finnhub;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, Poll, Update, color, every_ms, key, problem, settings, white, yes,
};
use finnhub::{Price, Source};
use rune::{Align, Color, El, TextStyle, col, el, row, text};
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "stocks",
    private: &["key", "symbols"],
    build,
};

const UP: u32 = 0x4ade80;
const DOWN: u32 = 0xff6b6b;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// From Finnhub.
    key: String,
    /// Like "AAPL" or "SPY".
    symbols: Vec<String>,
    /// How often to look.
    #[serde(default = "quarter_hour")]
    every: String,
    #[serde(default = "yes")]
    change: bool,
    #[serde(default = "white")]
    color: String,
}

fn quarter_hour() -> String {
    "15m".into()
}

struct Stocks {
    source: Option<Source>,
    fetch: Option<Fetch<Vec<Option<Price>>>>,
    symbols: Vec<String>,
    every_ms: i64,
    change: bool,
    color: Color,
    old: bool,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let key = key(&s.key, "Finnhub")?;
    let every = every_ms(&s.every)?;
    if every < 60_000 {
        return Err(format!("every is {:?}, but can't be under \"1m\"", s.every));
    }
    if s.symbols.is_empty() {
        return Err("symbols is empty".into());
    }
    let bad = |c: char| c == ',' || c.is_whitespace() || c.is_control();
    if s.symbols.iter().any(|s| s.is_empty() || s.contains(bad)) {
        return Err("each of symbols has to look like \"AAPL\" or \"BRK.B\"".into());
    }
    let different: HashSet<_> = s.symbols.iter().collect();
    if different.len() < s.symbols.len() {
        return Err("symbols has one of them twice".into());
    }
    Ok(Box::new(Stocks {
        source: Some(Source::new(&key, s.symbols.clone())),
        fetch: None,
        symbols: s.symbols,
        every_ms: every,
        change: s.change,
        color: color(&s.color)?,
        old: false,
    }))
}

fn say(price: f64) -> String {
    match price {
        10_000.0.. => format!("${price:.0}"),
        1.0.. => format!("${price:.2}"),
        _ => format!("${price:.4}"),
    }
}

/// Writes a change in percent, and gives its color. There is none for one that rounds to nothing.
fn say_change(change: f64) -> (String, Option<Color>) {
    let change = (change * 100.0).round() / 100.0;
    // Adding zero turns -0 into 0.
    let text = format!("{:+.2}%", change + 0.0);
    if change == 0.0 {
        return ("0.00%".into(), None);
    }
    (
        text,
        Some(Color::srgb(if change > 0.0 { UP } else { DOWN })),
    )
}

impl Module for Stocks {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let mut source = self.source.take().expect("this only starts once");
            let every = Duration::from_millis(self.every_ms as u64);
            let name = cx.name.to_owned();
            Fetch::start(cx.name, cx.waker, every, move |_| source.fetch(&name))
        });
        fetch.update(&mut self.old, self.every_ms, cx.now)
    }

    fn view(&self, look: &Look) -> El {
        let Some(fetch) = &self.fetch else {
            return el();
        };
        let Some(prices) = &fetch.value else {
            let why = fetch.problem.as_ref();
            return el().children(why.map(|why| problem(look.name, why, look)));
        };
        let h = look.size;
        let write = |what: &str, color: Color| {
            text(what)
                .font(TextStyle::new(h, 500.0).family(look.font))
                .color(color)
                .truncate()
        };
        let lines = self.symbols.iter().zip(prices).map(|(symbol, price)| {
            let worth = price.map_or("–".into(), |price| say(price.price));
            let change = self.change.then(|| {
                let change = price.and_then(|price| price.change);
                let (change, color) = change.map_or(("–".into(), None), say_change);
                let faint = self.color.alpha(0.6);
                write(&change, color.unwrap_or(faint))
                    .w(h * 4.4)
                    .align(Align::End)
            });
            row()
                .items_center()
                .gap(h * 0.6)
                .child(write(symbol, self.color).opacity(0.6).grow(1.0).min_w(0.0))
                .child(write(&worth, self.color))
                .children(change)
        });
        let lines = col()
            .w(look.width.unwrap_or(h * 16.0))
            .gap(h * 0.55)
            .children(lines);
        if self.old { lines.opacity(0.4) } else { lines }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_read_well() {
        let prices = [342.43, 9.5, 742_000.4, 0.0123].map(say);
        assert_eq!(prices, ["$342.43", "$9.50", "$742000", "$0.0123"]);
        let says = [1.234, -0.531, 0.001, -0.001].map(|change| say_change(change).0);
        assert_eq!(says, ["+1.23%", "-0.53%", "0.00%", "0.00%"]);
    }

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |text: &str| build(text.parse().unwrap()).err();
        let start = "key = 'secret'\n";
        let some = format!("{start}symbols = ['AAPL', 'BRK.B']\n");
        assert_eq!(try_build(&some), None);
        for (bad, says) in [
            (start.to_owned(), "symbols"),
            (format!("{start}symbols = []"), "symbols is empty"),
            (format!("{start}symbols = ['A,B']"), "BRK.B"),
            (format!("{start}symbols = ['A', 'A']"), "twice"),
            (some.replace("secret", ""), "Finnhub gave you"),
            (format!("{some}every = '30s'"), "\"1m\""),
        ] {
            let error = try_build(&bad).unwrap();
            assert!(error.contains(says) && !error.contains("secret"), "{error}");
        }
    }
}
