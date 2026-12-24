//! Asks TomTom how long a drive takes now. The key is part of the link, so no link may show up in a message.

use crate::modules::fetch;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use std::fmt::Write;
use ureq::Agent;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trip {
    pub seconds: i64,
    /// How much of that is because of traffic.
    pub delay: i64,
}

#[derive(PartialEq)]
pub struct Answer {
    /// One for each route, or none if there is no road.
    pub trips: Vec<Option<Trip>>,
    /// What TomTom wants to have on the screen.
    pub credit: String,
}

pub struct Source {
    agent: Agent,
    credit_link: String,
    credit: Option<String>,
    links: Vec<String>,
    /// Which routes had no road the last time, to say so once.
    without_road: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Credit {
    copyrights_caption: String,
}

#[derive(Deserialize)]
struct Reply {
    routes: Vec<Route>,
}

#[derive(Deserialize)]
struct Route {
    summary: Summary,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    travel_time_in_seconds: i64,
    traffic_delay_in_seconds: i64,
}

impl Source {
    /// A route is a list of places with their latitude and longitude.
    pub fn new(key: &str, routes: &[Vec<[f64; 2]>]) -> Self {
        let key = utf8_percent_encode(key, NON_ALPHANUMERIC);
        let link = |route: &Vec<[f64; 2]>| {
            let mut places = String::new();
            for (i, [latitude, longitude]) in route.iter().enumerate() {
                let colon = if i == 0 { "" } else { ":" };
                write!(places, "{colon}{latitude:.5},{longitude:.5}")
                    .expect("a string takes everything");
            }
            format!(
                "https://api.tomtom.com/routing/1/calculateRoute/{places}/json\
                 ?traffic=true&routeRepresentation=summaryOnly&key={key}"
            )
        };
        Self {
            agent: fetch::agent(),
            credit_link: format!("https://api.tomtom.com/map/2/copyrights/caption.json?key={key}"),
            credit: None,
            links: routes.iter().map(link).collect(),
            without_road: Vec::new(),
        }
    }

    /// How long each route takes. Logs one without a road with the `name` of the section.
    pub fn fetch(&mut self, name: &str) -> Result<Answer, String> {
        let credit = match &self.credit {
            Some(credit) => credit.clone(),
            None => {
                let (status, text) = self.get(&self.credit_link)?;
                self.credit.insert(read_credit(status, &text)?).clone()
            }
        };
        let mut trips = Vec::new();
        for (route, link) in self.links.iter().enumerate() {
            let (status, text) = self.get(link)?;
            let trip = read(status, &text)?;
            let had_none = self.without_road.contains(&route);
            if trip.is_none() && !had_none {
                eprintln!(
                    "mantel: [{name}] TomTom knows no road for number {} of routes",
                    route + 1
                );
                self.without_road.push(route);
            } else if trip.is_some() {
                self.without_road.retain(|had| *had != route);
            }
            trips.push(trip);
        }
        Ok(Answer { trips, credit })
    }

    fn get(&self, link: &str) -> Result<(u16, String), String> {
        let reply = self
            .agent
            .get(link)
            .config()
            .http_status_as_error(false)
            .build()
            .call()
            .and_then(|mut reply| {
                let status = reply.status().as_u16();
                Ok((status, reply.body_mut().read_to_string()?))
            });
        reply.map_err(|e| format!("cannot reach TomTom: {e}"))
    }
}

fn why(status: u16) -> String {
    match status {
        401 | 403 => "TomTom refused the key".into(),
        429 => "TomTom allows no more requests for now. Set every to more".into(),
        _ => format!("TomTom answered with status {status}"),
    }
}

fn read_credit(status: u16, text: &str) -> Result<String, String> {
    if status != 200 {
        return Err(why(status));
    }
    let credit: Credit =
        serde_json::from_str(text).map_err(|_| "TomTom's answer makes no sense".to_owned())?;
    Ok(credit.copyrights_caption)
}

fn read(status: u16, text: &str) -> Result<Option<Trip>, String> {
    match status {
        200 => {}
        // There is no road near one of the places, or none between them.
        400 if ["MAP_MATCHING_FAILURE", "NO_ROUTE_FOUND"]
            .iter()
            .any(|code| text.contains(code)) =>
        {
            return Ok(None);
        }
        _ => return Err(why(status)),
    }
    let reply: Reply =
        serde_json::from_str(text).map_err(|_| "TomTom's answer makes no sense".to_owned())?;
    Ok(reply.routes.first().map(|route| Trip {
        seconds: route.summary.travel_time_in_seconds,
        delay: route.summary.traffic_delay_in_seconds.max(0),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read() {
        let summary = r#"{"lengthInMeters": 62000, "travelTimeInSeconds": 3120, "trafficDelayInSeconds": 540,
            "departureTime": "2026-12-24T08:00:00-05:00"}"#;
        let good =
            format!(r#"{{"formatVersion": "0.0.12", "routes": [{{"summary": {summary}}}]}}"#);
        let trip = Trip {
            seconds: 3120,
            delay: 540,
        };
        assert_eq!(read(200, &good), Ok(Some(trip)));
        let no_road = r#"{"formatVersion": "0.0.12", "detailedError": {"code": "MAP_MATCHING_FAILURE",
            "message": "Engine error while executing route request: MAP_MATCHING_FAILURE: Origin (54.3226, 3.11463)"}}"#;
        assert_eq!(read(400, no_road), Ok(None));
        for (status, text, says) in [
            (200, "{\"secret\"", "no sense"),
            (400, "secret BAD_INPUT", "status 400"),
            (403, "secret", "refused the key"),
            (429, "secret", "every"),
            (500, "secret", "500"),
        ] {
            let error = read(status, text).unwrap_err();
            assert!(error.contains(says) && !error.contains("secret"), "{error}");
        }
    }

    #[test]
    fn the_credit_is_read() {
        let caption = r#"{"formatVersion": "0.0.1", "copyrightsCaption": "©TomTom"}"#;
        assert_eq!(read_credit(200, caption).unwrap(), "©TomTom");
        assert!(read_credit(403, caption).unwrap_err().contains("the key"));
        assert!(read_credit(200, "{}").is_err());
    }

    #[test]
    fn a_link_has_every_place() {
        let route = vec![[38.8895, -77.0353], [39.0, -76.5], [39.2904, -76.6122]];
        let source = Source::new("a&b", &[route]);
        let places = "/38.88950,-77.03530:39.00000,-76.50000:39.29040,-76.61220/json?";
        assert!(source.links[0].contains(places), "{}", source.links[0]);
        assert!(source.links[0].ends_with("&key=a%26b"));
    }
}
