//! Reads prices from Finnhub. The key goes in a header, and never in a message.

use crate::modules::fetch;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use ureq::Agent;
use ureq::http::HeaderValue;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    /// In dollars, because Finnhub only gives away what trades in the United States.
    pub price: f64,
    /// Since the last close, in percent.
    pub change: Option<f64>,
}

pub struct Source {
    agent: Agent,
    key: HeaderValue,
    symbols: Vec<String>,
    /// The symbols that it didn't have the last time, to say so once.
    missing: Vec<String>,
}

#[derive(Deserialize)]
struct Quote {
    c: f64,
    dp: Option<f64>,
}

impl Source {
    pub fn new(key: &str, symbols: Vec<String>) -> Self {
        let mut key = HeaderValue::from_str(key).expect("the key has no spaces or accents");
        key.set_sensitive(true);
        Self {
            agent: fetch::agent(),
            key,
            symbols,
            missing: Vec::new(),
        }
    }

    /// The price of each symbol, or none if Finnhub doesn't have it. Logs that with the `name` of the section.
    pub fn fetch(&mut self, name: &str) -> Result<Vec<Option<Price>>, String> {
        let mut prices = Vec::new();
        for symbol in &self.symbols {
            let price = self.price(symbol)?;
            let was_missing = self.missing.contains(symbol);
            if price.is_none() && !was_missing {
                eprintln!("mantel: [{name}] Finnhub has no price for {symbol} with your key");
                self.missing.push(symbol.clone());
            } else if price.is_some() {
                self.missing.retain(|missing| missing != symbol);
            }
            prices.push(price);
        }
        Ok(prices)
    }

    fn price(&self, symbol: &str) -> Result<Option<Price>, String> {
        let symbol = utf8_percent_encode(symbol, NON_ALPHANUMERIC);
        let reply = self
            .agent
            .get(format!("https://finnhub.io/api/v1/quote?symbol={symbol}"))
            .header("X-Finnhub-Token", self.key.clone())
            .config()
            .http_status_as_error(false)
            // The key must not follow one to another server.
            .max_redirects(0)
            .build()
            .call()
            .and_then(|mut reply| {
                let status = reply.status().as_u16();
                Ok((status, reply.body_mut().read_to_string()?))
            });
        let (status, text) = reply.map_err(|e| format!("cannot reach Finnhub: {e}"))?;
        read(status, &text)
    }
}

fn read(status: u16, text: &str) -> Result<Option<Price>, String> {
    match status {
        200 => {}
        401 => return Err("Finnhub refused the key".into()),
        // The key works, but its plan doesn't have this symbol.
        403 => return Ok(None),
        429 => return Err("Finnhub allows no more requests for now. Set every to more".into()),
        _ => return Err(format!("Finnhub answered with status {status}")),
    }
    let quote: Quote =
        serde_json::from_str(text).map_err(|_| "Finnhub's answer makes no sense".to_owned())?;
    // It sends zeros for a symbol that it doesn't know.
    Ok((quote.c != 0.0).then_some(Price {
        price: quote.c,
        change: quote.dp,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read() {
        let apple = r#"{"c": 342.43, "d": 0.89, "dp": 0.2606, "h": 343.11, "l": 340.38, "o": 342.47, "pc": 341.54, "t": 1}"#;
        let price = Price {
            price: 342.43,
            change: Some(0.2606),
        };
        assert_eq!(read(200, apple), Ok(Some(price)));
        let unknown = r#"{"c": 0, "d": null, "dp": null, "h": 0, "l": 0, "o": 0, "pc": 0, "t": 0}"#;
        assert_eq!(read(200, unknown), Ok(None));
        assert_eq!(read(403, "secret"), Ok(None));
        for (status, text, says) in [
            (200, "{\"secret\"", "no sense"),
            (200, "{}", "no sense"),
            (401, "secret", "refused the key"),
            (429, "secret", "every"),
            (302, "secret", "status 302"),
        ] {
            let error = read(status, text).unwrap_err();
            assert!(error.contains(says) && !error.contains("secret"), "{error}");
        }
    }
}
