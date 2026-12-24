//! Finds out from Home Assistant what a player plays.

use crate::modules::home_assistant::connection::{Connection, is_id};
use crate::modules::home_assistant::remote::Source;
use serde::Deserialize;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Playing {
    /// Which of the players it is.
    pub player: usize,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub paused: bool,
    pub cover: Option<Arc<[u8]>>,
}

#[derive(Deserialize)]
struct Reply {
    state: String,
    #[serde(default)]
    attributes: Attributes,
}

#[derive(Default, Deserialize)]
struct Attributes {
    media_title: Option<String>,
    media_artist: Option<String>,
    media_series_title: Option<String>,
    media_album_name: Option<String>,
    entity_picture: Option<String>,
}

pub struct Players {
    home: Connection,
    ids: Vec<String>,
    covers: bool,
    /// The last cover and its path.
    cover: Option<(String, Arc<[u8]>)>,
    /// The path of a cover that failed, to say so once.
    failed: Option<String>,
    /// Players that Home Assistant didn't have the last time, to say so once.
    missing: Vec<String>,
}

impl Players {
    pub fn new(link: &str, token: &str, ids: Vec<String>, covers: bool) -> Result<Self, String> {
        let home = Connection::new(link, token)?;
        if ids.is_empty() {
            return Err("players is empty".into());
        }
        if ids
            .iter()
            .any(|id| !is_id(id) || !id.starts_with("media_player."))
        {
            return Err("each of players has to look like \"media_player.kitchen\"".into());
        }
        Ok(Self {
            home,
            ids,
            covers,
            cover: None,
            failed: None,
            missing: Vec::new(),
        })
    }

    fn cover(&mut self, path: String, name: &str) -> Option<Arc<[u8]>> {
        if let Some((had, cover)) = &self.cover
            && *had == path
        {
            return Some(cover.clone());
        }
        match self.home.picture(&path) {
            Ok(cover) => {
                let cover: Arc<[u8]> = cover.into();
                self.cover = Some((path, cover.clone()));
                Some(cover)
            }
            Err(e) => {
                if self.failed.as_ref() != Some(&path) {
                    eprintln!("mantel: [{name}] {e}");
                }
                self.failed = Some(path);
                None
            }
        }
    }
}

impl Source for Players {
    type Seen = Option<Playing>;

    fn fetch(&mut self, name: &str) -> Result<Option<Playing>, String> {
        let mut found = None;
        for (player, id) in self.ids.iter().enumerate() {
            let Some(reply) = self.home.state::<Reply>(id)? else {
                if !self.missing.contains(id) {
                    eprintln!("mantel: [{name}] Home Assistant has no {id}");
                    self.missing.push(id.clone());
                }
                continue;
            };
            self.missing.retain(|missing| missing != id);
            let Some((playing, path)) = playing(player, reply) else {
                continue;
            };
            let is_on = !playing.paused;
            if is_on || found.is_none() {
                found = Some((playing, path));
            }
            if is_on {
                break;
            }
        }
        let Some((mut playing, path)) = found else {
            return Ok(None);
        };
        playing.cover = path
            .filter(|_| self.covers)
            .and_then(|path| self.cover(path, name));
        Ok(Some(playing))
    }

    fn tap(&self, player: usize) -> Result<(), String> {
        self.home.act(&self.ids[player], "media_play_pause")
    }
}

/// What a player plays, and the path of its cover. There is none if it is off, or doesn't say what it plays.
fn playing(player: usize, reply: Reply) -> Option<(Playing, Option<String>)> {
    let paused = match &*reply.state {
        "playing" | "buffering" => false,
        "paused" => true,
        _ => return None,
    };
    let some = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
    let about = reply.attributes;
    let playing = Playing {
        player,
        title: some(about.media_title)?,
        artist: some(about.media_artist).or(some(about.media_series_title)),
        album: some(about.media_album_name),
        paused,
        cover: None,
    };
    Some((playing, some(about.entity_picture)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::fetch::tests::serve;
    use std::sync::Mutex;

    #[test]
    fn the_first_that_plays_is_shown() {
        let ids = ["media_player.tv", "media_player.a", "media_player.b"];
        // What each player answers, and the requests that came.
        let answers = Arc::new(Mutex::new([String::new(), String::new(), String::new()]));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let link = serve({
            let (answers, asked) = (answers.clone(), asked.clone());
            move |head| {
                let mut words = head.split(' ');
                let (method, path) = (words.next().unwrap(), words.next().unwrap());
                asked.lock().unwrap().push(format!("{method} {path}"));
                assert!(head.contains("Bearer token"));
                if path == "/cover?token=secret" {
                    return (200, "picture".to_owned());
                }
                let player = ids.iter().position(|id| path.ends_with(id));
                match player.map(|player| answers.lock().unwrap()[player].clone()) {
                    Some(answer) if !answer.is_empty() => (200, answer),
                    _ if path.starts_with("/api/services/") => (200, "[]".to_owned()),
                    _ => (404, "secret".to_owned()),
                }
            }
        });
        let set = |player: usize, state: &str, about: &str| {
            answers.lock().unwrap()[player] =
                format!(r#"{{"state": "{state}", "attributes": {{{about}}}}}"#);
        };
        let ids = ids.map(String::from).to_vec();
        let mut players = Players::new(&link, "token", ids, true).unwrap();
        let mut look = || players.fetch("test").unwrap();
        assert_eq!(look(), None);

        let song = r#""media_title": "Song", "media_artist": "Band", "media_album_name": "",
            "entity_picture": "/cover?token=secret""#;
        set(
            0,
            "paused",
            r#""media_title": "Film", "media_series_title": "Series""#,
        );
        set(1, "idle", song);
        set(2, "on", "");
        let film = look().unwrap();
        assert_eq!((film.player, &*film.title, film.paused), (0, "Film", true));
        assert_eq!(
            (film.artist.as_deref(), &film.cover),
            (Some("Series"), &None)
        );

        // One that plays goes before one that is paused, and its cover is only fetched once.
        set(1, "playing", song);
        set(2, "playing", r#""media_title": "Other""#);
        for _ in 0..2 {
            let song = look().unwrap();
            assert_eq!((song.player, &*song.title, song.paused), (1, "Song", false));
            assert_eq!((song.artist.as_deref(), song.album), (Some("Band"), None));
            assert_eq!(song.cover.as_deref(), Some(&b"picture"[..]));
        }
        let covers = |asked: &Vec<String>| asked.iter().filter(|a| a.contains("cover")).count();
        assert_eq!(covers(&asked.lock().unwrap()), 1);

        // Nothing says what this one plays. A cover that is gone doesn't hide the title.
        set(1, "playing", r#""media_title": " ""#);
        set(
            2,
            "buffering",
            r#""media_title": "Other", "entity_picture": "/gone?token=secret""#,
        );
        let other = look().unwrap();
        assert_eq!((other.player, other.cover), (2, None));
        assert!(
            !players
                .home
                .picture("/gone?token=secret")
                .unwrap_err()
                .contains("secret")
        );

        players.tap(2).unwrap();
        let last = asked.lock().unwrap().last().cloned();
        assert_eq!(
            last.unwrap(),
            "POST /api/services/media_player/media_play_pause"
        );
    }

    #[test]
    fn a_cover_from_elsewhere_gets_no_token() {
        let link = serve(|head| {
            assert!(!head.to_lowercase().contains("authorization"), "{head}");
            (200, "picture")
        });
        let home = Connection::new("http://127.0.0.1:1", "token").unwrap();
        assert_eq!(home.picture(&format!("{link}/a.jpg")).unwrap(), b"picture");
    }
}
