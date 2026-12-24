//! Reads what weather.gov warns about at a place.

use crate::modules::fetch;
use jiff::Timestamp;
use serde::Deserialize;
use ureq::Agent;

pub struct Source {
    agent: Agent,
    link: String,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Warning {
    // Warnings are in order of these, so the most severe come first.
    pub severity: Severity,
    starts: Option<Timestamp>,
    pub until: Timestamp,
    /// Such as "Winter Storm Warning".
    pub event: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum Severity {
    Extreme,
    Severe,
    Moderate,
    Minor,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
struct Reply {
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    properties: Alert,
}

#[derive(Deserialize)]
struct Alert {
    event: String,
    severity: Severity,
    status: String,
    onset: Option<Timestamp>,
    ends: Option<Timestamp>,
    expires: Timestamp,
}

fn read(text: &str) -> Result<Vec<Warning>, String> {
    let reply: Reply = serde_json::from_str(text)
        .map_err(|e| format!("weather.gov sent warnings that make no sense: {e}"))?;
    let alerts = reply.features.into_iter().map(|feature| feature.properties);
    let mut warnings: Vec<_> = alerts
        .filter(|alert| alert.status == "Actual")
        .map(|alert| Warning {
            severity: alert.severity,
            starts: alert.onset,
            until: alert.ends.unwrap_or(alert.expires),
            event: alert.event,
        })
        .collect();
    warnings.sort();
    // A place can be in two areas with the same warning.
    warnings.dedup();
    Ok(warnings)
}

impl Source {
    pub fn new(latitude: f64, longitude: f64) -> Self {
        Self {
            agent: fetch::agent(),
            link: format!(
                "https://api.weather.gov/alerts/active?point={latitude:.4},{longitude:.4}"
            ),
        }
    }

    pub fn fetch(&self) -> Result<Vec<Warning>, String> {
        let reply = self.agent.get(&self.link).call();
        let text = reply
            .and_then(|mut reply| reply.body_mut().read_to_string())
            .map_err(|e| format!("cannot get the warnings from weather.gov: {e}"))?;
        read(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(event: &str, severity: &str, status: &str, onset: &str, ends: &str) -> String {
        format!(
            r#"{{"type": "Feature", "properties": {{"event": "{event}", "severity": "{severity}",
            "status": "{status}", "onset": {onset}, "ends": {ends},
            "expires": "2026-12-24T08:00:00-05:00", "headline": null}}}}"#
        )
    }

    #[test]
    fn the_most_severe_come_first() {
        let late = r#""2026-12-24T09:00:00-05:00""#;
        let early = r#""2026-12-24T01:00:00-05:00""#;
        let ends = r#""2026-12-25T18:00:00-05:00""#;
        let alerts = [
            alert("Statement", "Unknown", "Actual", "null", "null"),
            alert("Snow", "Severe", "Actual", late, ends),
            alert("Wind", "Moderate", "Actual", early, "null"),
            alert("Test", "Extreme", "Test", early, ends),
            alert("Flood", "Severe", "Actual", early, ends),
            alert("Snow", "Severe", "Actual", late, ends),
        ];
        let text = format!(r#"{{"features": [{}]}}"#, alerts.join(","));
        let warnings = read(&text).unwrap();
        let shown: Vec<_> = warnings
            .iter()
            .map(|warning| (warning.event.as_str(), warning.until.to_string()))
            .collect();
        let ends = "2026-12-25T23:00:00Z".to_owned();
        let expires = "2026-12-24T13:00:00Z".to_owned();
        assert_eq!(
            shown,
            [
                ("Flood", ends.clone()),
                ("Snow", ends),
                ("Wind", expires.clone()),
                ("Statement", expires),
            ]
        );
    }

    #[test]
    fn no_warnings_are_fine_but_nonsense_is_not() {
        assert_eq!(read(r#"{"features": []}"#), Ok(Vec::new()));
        assert!(read("<html>").unwrap_err().contains("no sense"));
    }
}
