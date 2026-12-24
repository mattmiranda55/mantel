//! Reads the air quality from Open-Meteo, which has it from Europe's Copernicus program.

use crate::modules::fetch;
use jiff::Timestamp;
use serde::Deserialize;
use ureq::Agent;

pub struct Source {
    agent: Agent,
    link: String,
}

#[derive(Debug, PartialEq)]
pub struct Air {
    pub at: Timestamp,
    /// On the scale that was asked for.
    pub index: f64,
}

#[derive(Deserialize)]
struct Reply {
    current: Current,
}

#[derive(Deserialize)]
struct Current {
    time: i64,
    #[serde(alias = "us_aqi", alias = "european_aqi")]
    index: Option<f64>,
}

fn read(text: &str) -> Result<Air, String> {
    let nonsense = |e: &dyn std::fmt::Display| {
        format!("Open-Meteo sent an air quality that makes no sense: {e}")
    };
    let reply: Reply = serde_json::from_str(text).map_err(|e| nonsense(&e))?;
    let index = reply.current.index;
    Ok(Air {
        at: Timestamp::from_second(reply.current.time).map_err(|e| nonsense(&e))?,
        index: index.ok_or("Open-Meteo has no air quality for this place")?,
    })
}

impl Source {
    /// `index` is what Open-Meteo calls the scale.
    pub fn new(latitude: f64, longitude: f64, index: &str) -> Self {
        Self {
            agent: fetch::agent(),
            link: format!(
                "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={latitude:.4}\
                 &longitude={longitude:.4}&timeformat=unixtime&current={index}"
            ),
        }
    }

    pub fn fetch(&self) -> Result<Air, String> {
        let reply = self.agent.get(&self.link).call();
        let text = reply
            .and_then(|mut reply| reply.body_mut().read_to_string())
            .map_err(|e| format!("cannot get the air quality from Open-Meteo: {e}"))?;
        read(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_scale_is_read() {
        for name in ["us_aqi", "european_aqi"] {
            let reply = |index: &str| {
                read(&format!(
                    r#"{{"current_units": {{"{name}": "AQI"}}, "current": {{"time": 1766534400, "interval": 3600,
                    "{name}": {index}}}}}"#
                ))
            };
            let at = "2025-12-24T00:00:00Z".parse().unwrap();
            assert_eq!(reply("53"), Ok(Air { at, index: 53.0 }));
            assert!(reply("null").unwrap_err().contains("no air quality"));
        }
        assert!(read("{}").unwrap_err().contains("no sense"));
    }
}
