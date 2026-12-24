//! Reads the states of things from Home Assistant.

use crate::modules::fetch::{self, host};
use serde::Deserialize;
use std::collections::HashSet;
use ureq::Agent;
use ureq::http::{HeaderValue, Uri};

/// Something in Home Assistant, by its id.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    id: String,
    /// What to call it, instead of the name it has there.
    name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub name: String,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// A number with its unit, or a word that isn't listed here.
    Text(String),
    Open,
    Closed,
    Detected,
    Clear,
    Fine,
    Locked,
    Unlocked,
    On,
    Off,
    Home,
    Away,
    Unknown,
    /// Home Assistant has nothing with this id.
    Missing,
}

#[derive(Deserialize)]
struct Reply {
    state: String,
    #[serde(default)]
    attributes: Attributes,
}

#[derive(Default, Deserialize)]
struct Attributes {
    friendly_name: Option<String>,
    unit_of_measurement: Option<String>,
    device_class: Option<String>,
}

pub struct Api {
    agent: Agent,
    link: String,
    token: HeaderValue,
    entities: Vec<Entity>,
    /// What was missing the last time, to say so once.
    missing: HashSet<String>,
}

impl Api {
    pub fn new(link: &str, token: &str, entities: Vec<Entity>) -> Result<Self, String> {
        let web = link.starts_with("http://") || link.starts_with("https://");
        if !web || link.parse::<Uri>().is_err() || link.contains('?') {
            return Err("link has to look like http://homeassistant.local:8123".into());
        }
        let token = token.trim();
        let mut header = HeaderValue::from_str(&format!("Bearer {token}"))
            .ok()
            .filter(|_| !token.is_empty() && !token.contains(char::is_whitespace))
            .ok_or("token has to be a long-lived access token from Home Assistant")?;
        header.set_sensitive(true);
        if entities.is_empty() {
            return Err("entities is empty".into());
        }
        if entities.iter().any(|entity| !is_id(&entity.id)) {
            return Err(
                "each id in entities has to look like \"light.kitchen\", in small letters".into(),
            );
        }
        Ok(Self {
            agent: fetch::agent(),
            link: link.trim_end_matches('/').to_owned(),
            token: header,
            entities,
            missing: HashSet::new(),
        })
    }

    /// Logs what is missing with the `name` of the section.
    pub fn fetch(&mut self, name: &str) -> Result<Vec<Thing>, String> {
        let mut things = Vec::new();
        for entity in &self.entities {
            let id = &entity.id;
            let reply = self.get(id)?;
            if reply.is_some() {
                self.missing.remove(id);
            } else if self.missing.insert(id.clone()) {
                eprintln!("mantel: [{name}] Home Assistant has no {id}");
            }
            let state = reply.as_ref().map_or(State::Missing, |r| state(id, r));
            let theirs = reply.and_then(|reply| reply.attributes.friendly_name);
            let name = entity.name.clone().or(theirs);
            let name = name.unwrap_or_else(|| id.clone());
            things.push(Thing { name, state });
        }
        Ok(things)
    }

    fn get(&self, id: &str) -> Result<Option<Reply>, String> {
        let host = host(&self.link);
        let reply = self
            .agent
            .get(format!("{}/api/states/{id}", self.link))
            .header("Authorization", self.token.clone())
            // The token isn't sent along to where a link leads.
            .config()
            .max_redirects(0)
            .build()
            .call()
            .and_then(|mut reply| {
                let status = reply.status().as_u16();
                Ok((status, reply.body_mut().read_to_string()?))
            });
        match reply {
            Ok((300..=399, _)) => Err("link leads to another address. Set link to that one".into()),
            Ok((_, text)) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|_| format!("{host} doesn't answer like Home Assistant")),
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            Err(ureq::Error::StatusCode(401)) => {
                Err("Home Assistant refused the token. Make a new one on your profile page".into())
            }
            Err(e) => Err(format!("cannot read {id} from {host}: {e}")),
        }
    }
}

fn is_id(id: &str) -> bool {
    let word = |part: &str| {
        let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        !part.is_empty() && part.chars().all(fits)
    };
    id.split_once('.')
        .is_some_and(|(domain, name)| word(domain) && word(name))
}

fn state(id: &str, reply: &Reply) -> State {
    let about = &reply.attributes;
    let state = reply.state.trim();
    if let Some(unit) = &about.unit_of_measurement
        && let Some(number) = state.parse().ok().filter(|n: &f64| n.is_finite())
    {
        return State::Text(with_unit(number, unit));
    }
    if id.starts_with("binary_sensor.") && (state == "on" || state == "off") {
        let (on, off) = match about.device_class.as_deref().unwrap_or_default() {
            "door" | "window" | "garage_door" | "opening" => (State::Open, State::Closed),
            "motion" | "occupancy" | "presence" => (State::Detected, State::Clear),
            "lock" => (State::Unlocked, State::Locked),
            "moisture" | "smoke" | "gas" | "problem" => (State::Detected, State::Fine),
            _ => (State::On, State::Off),
        };
        return if state == "on" { on } else { off };
    }
    match state {
        "unavailable" | "unknown" | "" => State::Unknown,
        "on" => State::On,
        "off" => State::Off,
        "open" => State::Open,
        "closed" => State::Closed,
        "locked" => State::Locked,
        "unlocked" => State::Unlocked,
        "home" => State::Home,
        "not_home" => State::Away,
        other => State::Text(with_capital(&other.replace('_', " "))),
    }
}

/// Rounds to one decimal, and leaves out ".0".
fn with_unit(number: f64, unit: &str) -> String {
    // Adding zero turns -0 into 0.
    let number = (number * 10.0).round() / 10.0 + 0.0;
    let space = if unit.starts_with(['%', '°']) && unit.chars().count() == 1 {
        ""
    } else {
        " "
    };
    format!("{number}{space}{unit}")
}

fn with_capital(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::fetch::tests::serve;

    const TOKEN: &str = "secret-token";

    fn entity(id: &str, name: Option<&str>) -> Entity {
        Entity {
            id: id.into(),
            name: name.map(Into::into),
        }
    }

    fn api(link: &str, token: &str, ids: &[&str]) -> Result<Api, String> {
        let entities = ids.iter().map(|id| entity(id, None)).collect();
        Api::new(link, token, entities)
    }

    #[test]
    fn states_read_like_words() {
        let read = |id: &str, state: &str, about: &str| {
            let reply = format!(r#"{{"state": "{state}", "attributes": {{{about}}}}}"#);
            super::state(id, &serde_json::from_str(&reply).unwrap())
        };
        let number = |state: &str, unit: &str| {
            let about = format!(r#""unit_of_measurement": "{unit}""#);
            read("sensor.a", state, &about)
        };
        for (state, unit, shown) in [
            ("21.44", "°C", "21.4 °C"),
            ("48.0", "%", "48%"),
            ("-0.04", "°C", "0 °C"),
            ("-3.25", "°", "-3.3°"),
            ("1013", "hPa", "1013 hPa"),
            ("nan", "W", "Nan"),
        ] {
            assert_eq!(number(state, unit), State::Text(shown.into()));
        }
        assert_eq!(number("unavailable", "°C"), State::Unknown);

        for (kinds, on, off) in [
            (
                "door window garage_door opening",
                State::Open,
                State::Closed,
            ),
            ("motion occupancy presence", State::Detected, State::Clear),
            ("lock", State::Unlocked, State::Locked),
            ("moisture smoke gas problem", State::Detected, State::Fine),
            ("battery", State::On, State::Off),
        ] {
            for kind in kinds.split(' ') {
                let about = format!(r#""device_class": "{kind}""#);
                assert_eq!(read("binary_sensor.a", "on", &about), on, "{kind}");
                assert_eq!(read("binary_sensor.a", "off", &about), off, "{kind}");
                let gone = read("binary_sensor.a", "unavailable", &about);
                assert_eq!(gone, State::Unknown);
            }
        }
        for (id, state, shown) in [
            ("binary_sensor.a", "on", State::On),
            ("light.a", "off", State::Off),
            ("switch.a", "on", State::On),
            ("lock.a", "locked", State::Locked),
            ("cover.a", "open", State::Open),
            ("person.a", "home", State::Home),
            ("person.a", "not_home", State::Away),
            ("person.a", "school", State::Text("School".into())),
            ("climate.a", "heat_cool", State::Text("Heat cool".into())),
            ("sensor.a", "élevé", State::Text("Élevé".into())),
            ("sensor.a", "12", State::Text("12".into())),
            ("sensor.a", "unknown", State::Unknown),
            ("sensor.a", "", State::Unknown),
        ] {
            assert_eq!(read(id, state, ""), shown, "{id} {state}");
        }
        let bare: Reply = serde_json::from_str(r#"{"state": "off"}"#).unwrap();
        assert_eq!(super::state("fan.a", &bare), State::Off);
    }

    #[test]
    fn one_missing_thing_leaves_the_others() {
        let link = serve(|head| {
            assert!(head.to_lowercase().contains("authorization: bearer "));
            if !head.contains(TOKEN) {
                return (401, "401: Unauthorized");
            }
            match head.split(' ').nth(1).unwrap() {
                "/ha/api/states/light.kitchen" => (
                    200,
                    r#"{"state": "on", "attributes": {"friendly_name": "Kitchen", "x": [1]}}"#,
                ),
                "/ha/api/states/switch.plain" => (200, r#"{"state": "off"}"#),
                "/ha/api/states/sensor.page" => (200, "<html>secret"),
                "/ha/api/states/sensor.down" => (500, "secret"),
                _ => (404, r#"{"message": "Entity not found."}"#),
            }
        });
        let link = format!("{link}/ha/");
        let mut entities = ["light.kitchen", "light.gone", "switch.plain"]
            .map(|id| entity(id, None))
            .to_vec();
        entities.push(entity("light.kitchen", Some("Mine")));
        let mut home = Api::new(&link, TOKEN, entities).unwrap();
        for _ in 0..2 {
            let things = home.fetch("test").unwrap();
            let things: Vec<_> = things.iter().map(|t| (&*t.name, &t.state)).collect();
            assert_eq!(
                things,
                [
                    ("Kitchen", &State::On),
                    ("light.gone", &State::Missing),
                    ("switch.plain", &State::Off),
                    ("Mine", &State::On)
                ]
            );
            assert_eq!(home.missing.len(), 1);
        }

        // Neither the token nor the link shows up in a message.
        let unused = "http://me:secret@127.0.0.1:1/secret";
        for (link, token, id, says) in [
            (&*link, "wrong-secret", "light.kitchen", "refused the token"),
            (&link, TOKEN, "sensor.page", "doesn't answer like"),
            (&link, TOKEN, "sensor.down", "sensor.down from 127.0.0.1"),
            (unused, TOKEN, "light.kitchen", "from 127.0.0.1:1"),
        ] {
            let error = api(link, token, &[id]).unwrap().fetch("test");
            let error = error.unwrap_err();
            assert!(error.contains(says), "{error}");
            assert!(
                !error.contains("secret") && !error.contains("/ha"),
                "{error}"
            );
        }
    }

    #[test]
    fn the_token_does_not_follow_a_link() {
        let link = serve(|_| (302, "moved"));
        let mut api = api(&link, TOKEN, &["light.a"]).unwrap();
        let error = api.fetch("home-assistant").unwrap_err();
        assert!(error.contains("another address"), "{error}");
    }

    #[test]
    fn mistakes_are_refused() {
        let good = "http://homeassistant.local:8123";
        assert!(api(good, " token\n", &["light.kitchen_2"]).is_ok());
        for link in [
            "",
            "homeassistant.local:8123",
            "http://",
            "http://secret/?a=b",
        ] {
            let error = api(link, TOKEN, &["light.a"]).err().unwrap();
            assert!(
                error.contains("link") && !error.contains("secret"),
                "{error}"
            );
        }
        for token in ["", " ", "secret\u{1}", "two secrets"] {
            let error = api(good, token, &["light.a"]).err().unwrap();
            assert!(
                error.contains("token") && !error.contains("secret"),
                "{error}"
            );
        }
        assert!(api(good, TOKEN, &[]).err().unwrap().contains("empty"));
        for id in [
            "kitchen",
            "light.",
            ".kitchen",
            "light.a.b",
            "light/../x.a",
            "Light.a",
        ] {
            let error = api(good, TOKEN, &[id]).err().unwrap();
            assert!(
                error.contains("entities") && !error.contains(&format!("{id:?}")),
                "{error}"
            );
        }
    }
}
