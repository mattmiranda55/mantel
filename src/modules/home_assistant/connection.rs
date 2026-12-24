//! Talks to Home Assistant. Neither the token nor the link shows up in a message.

use crate::modules::fetch::{self, host};
use serde::de::DeserializeOwned;
use serde_json::json;
use ureq::Agent;
use ureq::http::{HeaderValue, Uri};

pub struct Connection {
    agent: Agent,
    link: String,
    token: HeaderValue,
}

impl Connection {
    pub fn new(link: &str, token: &str) -> Result<Self, String> {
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
        Ok(Self {
            agent: fetch::agent(),
            link: link.trim_end_matches('/').to_owned(),
            token: header,
        })
    }

    /// The state of something, or none if Home Assistant doesn't have it.
    pub fn state<T: DeserializeOwned>(&self, id: &str) -> Result<Option<T>, String> {
        let request = self.agent.get(format!("{}/api/states/{id}", self.link));
        let reply = request
            .header("Authorization", self.token.clone())
            // The token isn't sent along to where a link leads.
            .config()
            .max_redirects(0)
            .build()
            .call()
            .and_then(read);
        match reply {
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            reply => {
                let text = self.check(&format!("read {id} from"), reply)?;
                serde_json::from_str(&text).map(Some).map_err(|_| {
                    let host = host(&self.link);
                    format!("{host} doesn't answer like Home Assistant")
                })
            }
        }
    }

    /// Does something with a thing, such as "toggle".
    pub fn act(&self, id: &str, action: &str) -> Result<(), String> {
        let (domain, _) = id.split_once('.').expect("ids were checked");
        let link = format!("{}/api/services/{domain}/{action}", self.link);
        let reply = self
            .agent
            .post(link)
            .header("Authorization", self.token.clone())
            .header("Content-Type", "application/json")
            .config()
            .max_redirects(0)
            .build()
            .send(json!({ "entity_id": id }).to_string())
            .and_then(read);
        self.check(&format!("switch {id} at"), reply).map(|_| ())
    }

    /// A picture that a thing has. Its path holds a key.
    pub fn picture(&self, path: &str) -> Result<Vec<u8>, String> {
        let (link, ours) = if path.starts_with('/') {
            (format!("{}{path}", self.link), true)
        } else {
            (path.to_owned(), false)
        };
        let mut request = self.agent.get(&link);
        if ours {
            request = request.header("Authorization", self.token.clone());
        }
        let reply = request
            .config()
            .max_redirects(if ours { 0 } else { 5 })
            .build()
            .call()
            .and_then(|mut reply| reply.body_mut().read_to_vec());
        reply.map_err(|e| format!("cannot get the cover from {}: {e}", host(&link)))
    }

    fn check(
        &self,
        what: &str,
        reply: Result<(u16, String), ureq::Error>,
    ) -> Result<String, String> {
        match reply {
            Ok((300..=399, _)) => Err("link leads to another address. Set link to that one".into()),
            Ok((_, text)) => Ok(text),
            Err(ureq::Error::StatusCode(401)) => {
                Err("Home Assistant refused the token. Make a new one on your profile page".into())
            }
            Err(e) => Err(format!("cannot {what} {}: {e}", host(&self.link))),
        }
    }
}

fn read(mut reply: ureq::http::Response<ureq::Body>) -> Result<(u16, String), ureq::Error> {
    let status = reply.status().as_u16();
    Ok((status, reply.body_mut().read_to_string()?))
}

/// Whether it looks like "light.kitchen".
pub fn is_id(id: &str) -> bool {
    let word = |part: &str| {
        let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        !part.is_empty() && part.chars().all(fits)
    };
    id.split_once('.')
        .is_some_and(|(domain, name)| word(domain) && word(name))
}
