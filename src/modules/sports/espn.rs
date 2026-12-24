//! Reads games from ESPN. Its API is undocumented and can change, so nothing else knows about it.

use crate::modules::fetch;
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use ureq::Agent;

const SITE: &str = "https://site.api.espn.com/apis/site/v2/sports";

/// How long to keep a team's schedule. Scores of a game that is on come from the scoreboard.
const SCHEDULE_FOR: Duration = Duration::from_secs(3600);

/// A game that started longer ago than this is over, whatever ESPN says.
const LONGEST: SignedDuration = SignedDuration::from_hours(24);

/// Games this close to now are handed on, so that the right ones show after midnight without a new answer.
const NEAR: SignedDuration = SignedDuration::from_hours(36);

/// ESPN goes by the days on the East Coast.
const ZONE: &str = "America/New_York";

/// Short names for leagues, with ESPN's own and what its scoreboard needs to list every game.
const LEAGUES: &[(&str, &str, &str)] = &[
    ("nfl", "football/nfl", ""),
    ("nba", "basketball/nba", ""),
    ("wnba", "basketball/wnba", ""),
    ("mlb", "baseball/mlb", ""),
    ("nhl", "hockey/nhl", ""),
    ("mls", "soccer/usa.1", ""),
    ("epl", "soccer/eng.1", ""),
    ("ncaaf", "football/college-football", "&groups=80&limit=400"),
    (
        "ncaab",
        "basketball/mens-college-basketball",
        "&groups=50&limit=400",
    ),
    (
        "ncaaw",
        "basketball/womens-college-basketball",
        "&groups=50&limit=400",
    ),
];

pub struct Team {
    agent: Agent,
    league: &'static (&'static str, &'static str, &'static str),
    code: String,
    schedule: Option<(Instant, Vec<Game>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub id: String,
    pub league: &'static str,
    pub start: Timestamp,
    /// The day of a game that has no time yet.
    pub day: Option<Date>,
    pub state: State,
    /// ESPN's words for it, like "9:59 - 1st" or "Final/OT".
    pub detail: String,
    /// The visitors come first.
    pub sides: Vec<Side>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Before,
    On,
    Over,
    /// Postponed or cancelled.
    Off,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    id: String,
    pub name: String,
    pub score: Option<String>,
    pub won: bool,
    logo_link: Option<String>,
    pub logo: Option<PathBuf>,
}

#[derive(Deserialize)]
struct Events {
    events: Vec<RawEvent>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEvent {
    id: String,
    date: String,
    time_valid: Option<bool>,
    competitions: Vec<Competition>,
}

#[derive(Deserialize)]
struct Competition {
    status: Status,
    competitors: Vec<Competitor>,
}

#[derive(Deserialize)]
struct Status {
    r#type: StatusType,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusType {
    state: String,
    completed: bool,
    short_detail: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Competitor {
    id: String,
    home_away: String,
    score: Option<Score>,
    winner: Option<bool>,
    team: RawTeam,
}

/// Scoreboards write a score as text and schedules as an object.
#[derive(Deserialize)]
#[serde(untagged)]
enum Score {
    Text(String),
    Object {
        #[serde(rename = "displayValue")]
        display_value: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTeam {
    display_name: String,
    short_display_name: Option<String>,
    #[serde(default)]
    logos: Vec<Logo>,
}

#[derive(Deserialize)]
struct Logo {
    href: String,
    #[serde(default)]
    rel: Vec<String>,
}

impl RawTeam {
    /// The logo made for dark backgrounds, or the usual one.
    fn logo(&self) -> Option<String> {
        let dark = |logo: &&Logo| {
            let has = |word: &str| logo.rel.iter().any(|rel| rel == word);
            has("dark") && !has("scoreboard")
        };
        let logo = self.logos.iter().find(dark).or(self.logos.first())?;
        Some(logo.href.clone())
    }
}

impl RawEvent {
    fn read(self, league: &'static str) -> Result<Option<Game>, String> {
        let Some(game) = self.competitions.into_iter().next() else {
            return Ok(None);
        };
        let status = game.status.r#type;
        let state = match status.state.as_str() {
            "pre" => State::Before,
            "in" => State::On,
            "post" if status.completed => State::Over,
            "post" => State::Off,
            other => return Err(format!("ESPN sent a game with the state {other:?}")),
        };
        let mut competitors = game.competitors;
        competitors.sort_by_key(|side| side.home_away == "home");
        let sides = competitors.into_iter().map(|side| Side {
            id: side.id,
            logo_link: side.team.logo(),
            name: side
                .team
                .short_display_name
                .unwrap_or(side.team.display_name),
            score: side.score.map(|score| match score {
                Score::Text(score) => score,
                Score::Object { display_value } => display_value,
            }),
            won: side.winner == Some(true),
            logo: None,
        });
        let strange = |e| format!("ESPN sent a strange date: {e}");
        let start: Timestamp = self.date.parse().map_err(strange)?;
        // Such a game is listed at midnight.
        let day = match self.time_valid {
            Some(false) => Some(start.in_tz(ZONE).map_err(strange)?.date()),
            _ => None,
        };
        Ok(Some(Game {
            id: self.id,
            league,
            start,
            day,
            state,
            detail: status.short_detail,
            sides: sides.collect(),
        }))
    }
}

fn games(events: Events, league: &'static str) -> Result<Vec<Game>, String> {
    let games = events.events.into_iter().map(|event| event.read(league));
    games.filter_map(Result::transpose).collect()
}

impl Game {
    /// Whether it is on the day of `now`. One that goes on past midnight still counts.
    pub fn is_today(&self, now: &ZonedDateTime) -> bool {
        let start = self.start.to_zoned_datetime(now.time_zone().clone());
        let since = now.timestamp().duration_since(self.start);
        let on = self.state == State::On && !since.is_negative() && since < LONGEST;
        on || self.day.unwrap_or(start.date()) == now.date()
    }

    /// Whether the scoreboard knows more about it than a schedule from a while ago.
    fn may_be_on(&self, now: Timestamp) -> bool {
        let since = now.duration_since(self.start);
        let open = matches!(self.state, State::Before | State::On);
        open && !since.is_negative() && since < LONGEST
    }

    /// Takes the score from the scoreboard. Names and logos stay as the schedule has them.
    fn update(&mut self, newer: Game) {
        self.state = newer.state;
        self.detail = newer.detail;
        for side in &mut self.sides {
            if let Some(newer) = newer.sides.iter().find(|newer| newer.id == side.id) {
                side.score = newer.score.clone();
                side.won = newer.won;
            }
        }
    }
}

impl Team {
    /// `team` is a league and ESPN's code or number for the team, like "nba/ny".
    pub fn new(team: &str) -> Result<Self, String> {
        let (name, code) = team
            .split_once('/')
            .filter(|(_, code)| !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric()))
            .ok_or(format!("the team {team:?} has to look like \"nba/ny\""))?;
        let league = LEAGUES
            .iter()
            .find(|league| league.0 == name)
            .ok_or_else(|| {
                let known: Vec<_> = LEAGUES.iter().map(|league| league.0).collect();
                format!(
                    "there is no league {name:?}. The leagues are: {}",
                    known.join(", ")
                )
            })?;
        Ok(Self {
            agent: fetch::agent(),
            league,
            code: code.to_lowercase(),
            schedule: None,
        })
    }

    /// The games around now, in order. `name` is the section to name in messages.
    pub fn fetch(&mut self, name: &str) -> Result<Vec<Game>, String> {
        let now = Timestamp::now();
        let old = |(at, _): &(Instant, _)| at.elapsed() >= SCHEDULE_FOR;
        if self.schedule.as_ref().is_none_or(old) {
            self.schedule = Some((Instant::now(), self.season()?));
        }
        let (_, games) = self.schedule.as_ref().expect("it was read above");
        let near = |game: &&Game| now.duration_since(game.start).abs() < NEAR;
        let mut games: Vec<_> = games.iter().filter(near).cloned().collect();
        for game in games.iter_mut().filter(|game| game.may_be_on(now)) {
            if let Some(newer) = self.scoreboard(game)? {
                game.update(newer);
            }
        }
        for side in games.iter_mut().flat_map(|game| &mut game.sides) {
            let Some(link) = &side.logo_link else {
                continue;
            };
            match self.logo(link) {
                Ok(logo) => side.logo = Some(logo),
                Err(e) => eprintln!("mantel: [{name}] no logo for {}: {e}", side.name),
            }
        }
        Ok(games)
    }

    fn season(&self) -> Result<Vec<Game>, String> {
        let (name, path, _) = self.league;
        let link = format!("{SITE}/{path}/teams/{}/schedule", self.code);
        let get = |link: &str| -> Result<Events, String> {
            self.get(link)?.ok_or(format!(
                "ESPN has no {name} team {:?}. Use the code or number in the address of the team's page on espn.com",
                self.code
            ))
        };
        let mut all = games(get(&link)?, name)?;
        if path.starts_with("soccer/") {
            // Here the schedule only has results, and what is to come is separate.
            let next = games(get(&format!("{link}?fixture=true"))?, name)?;
            all.retain(|game| next.iter().all(|next| next.id != game.id));
            all.extend(next);
        }
        all.sort_by_key(|game| game.start);
        Ok(all)
    }

    fn scoreboard(&self, game: &Game) -> Result<Option<Game>, String> {
        let (name, path, more) = self.league;
        let day = game.start.in_tz(ZONE);
        let day = day.map_err(|e| e.to_string())?.strftime("%Y%m%d");
        let link = format!("{SITE}/{path}/scoreboard?dates={day}{more}");
        let events = self
            .get(&link)?
            .ok_or(format!("ESPN has no {name} scoreboard"))?;
        let games = games(events, name)?;
        Ok(games.into_iter().find(|newer| newer.id == game.id))
    }

    /// Nothing means that ESPN doesn't know the team.
    fn get<T: DeserializeOwned>(&self, link: &str) -> Result<Option<T>, String> {
        let text = match fetch::text(&self.agent, link) {
            Ok(text) => text,
            Err(ureq::Error::StatusCode(400 | 404)) => return Ok(None),
            Err(e) => return Err(format!("cannot get the games from ESPN: {e}")),
        };
        // It also answers some unknown teams with an empty object.
        if text.trim() == "{}" {
            return Ok(None);
        }
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("ESPN sent something that makes no sense: {e}"))
    }

    /// Copies a logo the first time.
    fn logo(&self, link: &str) -> Result<PathBuf, String> {
        let home = std::env::var("HOME").map_err(|e| format!("HOME: {e}"))?;
        let folder = Path::new(&home).join(".cache/mantel/logos");
        let name = link.split_once("://").map_or(link, |(_, rest)| rest);
        let file = folder.join(name.replace('/', "%2F"));
        if file.exists() {
            return Ok(file);
        }
        let picture = self
            .agent
            .get(link)
            .call()
            .and_then(|mut reply| reply.body_mut().read_to_vec())
            .map_err(|e| e.to_string())?;
        // Two teams or sections can want the same logo at once, so each writes its own file first.
        static COPY: AtomicU32 = AtomicU32::new(0);
        let copy = COPY.fetch_add(1, Ordering::Relaxed);
        let part = folder.join(format!("{}-{copy}.part", std::process::id()));
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&part, picture))
            .and_then(|()| std::fs::rename(&part, &file))
            .map_err(|e| format!("cannot save to {}: {e}", folder.display()))?;
        Ok(file)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn event(id: &str, date: &str, state: &str, completed: bool, scores: [&str; 2]) -> String {
        format!(
            r#"{{"id": "{id}", "date": "{date}", "competitions": [{{
                "status": {{"type": {{"state": "{state}", "completed": {completed}, "shortDetail": "x"}}}},
                "competitors": [
                    {{"id": "1", "homeAway": "home", "winner": true, {} "team": {{"displayName": "New York Knicks",
                      "shortDisplayName": "Knicks", "logos": [{{"href": "https://x.test/a.png", "rel": ["full", "default"]}},
                      {{"href": "https://x.test/dark.png", "rel": ["full", "dark"]}}]}}}},
                    {{"id": "2", "homeAway": "away", {} "team": {{"displayName": "Utah Jazz"}}}}
                ]}}]}}"#,
            scores[0], scores[1]
        )
    }

    pub fn read(events: &[String]) -> Vec<Game> {
        let text = format!(r#"{{"events": [{}]}}"#, events.join(","));
        games(serde_json::from_str(&text).unwrap(), "nba").unwrap()
    }

    fn season() -> Vec<Game> {
        let score = [r#""score": {"value": 99.0, "displayValue": "99"},"#, ""];
        read(&[
            event("old", "2026-12-20T00:30Z", "post", true, score),
            event("off", "2026-12-22T00:30Z", "post", false, ["", ""]),
            event("tonight", "2026-12-24T00:30Z", "pre", false, ["", ""]),
            event("next", "2026-12-26T00:30Z", "pre", false, ["", ""]),
        ])
    }

    #[test]
    fn schedules_and_scoreboards_are_read() {
        let mut game = season().remove(2);
        assert_eq!(game.start, "2026-12-24T00:30:00Z".parse().unwrap());
        let names: Vec<_> = game.sides.iter().map(|side| side.name.as_str()).collect();
        assert_eq!(names, ["Utah Jazz", "Knicks"]);
        let logo = game.sides[1].logo_link.clone();
        assert_eq!(logo.as_deref(), Some("https://x.test/dark.png"));

        let scores = [r#""score": "12","#, r#""score": "9","#];
        let live = event("tonight", "2026-12-24T00:30Z", "in", false, scores);
        game.update(read(&[live]).remove(0));
        let scores: Vec<_> = game.sides.iter().flat_map(|side| &side.score).collect();
        assert_eq!(game.state, State::On);
        assert_eq!(scores, ["9", "12"]);
        assert_eq!(game.sides[1].logo_link, logo);
        assert_eq!(season()[0].sides[1].score.as_deref(), Some("99"));
    }

    #[test]
    fn only_games_of_today_count() {
        let mut games = season();
        let today = |games: &[Game], now: &str| -> Vec<String> {
            let now = now.parse().unwrap();
            let games = games.iter().filter(|game| game.is_today(&now));
            games.map(|game| game.id.clone()).collect()
        };
        // Half past midnight in UTC is still the evening before in New York.
        assert_eq!(
            today(&games, "2026-12-23T00:00[America/New_York]"),
            ["tonight"]
        );
        assert_eq!(
            today(&games, "2026-12-23T23:59[America/New_York]"),
            ["tonight"]
        );
        assert!(today(&games, "2026-12-24T00:00[America/New_York]").is_empty());
        assert_eq!(today(&games, "2026-12-24T12:00[Europe/Paris]"), ["tonight"]);
        assert_eq!(today(&games, "2026-12-19T12:00[America/New_York]"), ["old"]);
        assert_eq!(today(&games, "2026-12-21T12:00[America/New_York]"), ["off"]);

        games[2].state = State::On;
        assert_eq!(
            today(&games, "2026-12-24T00:30[America/New_York]"),
            ["tonight"]
        );
        assert!(today(&games, "2026-12-24T22:00[America/New_York]").is_empty());
        games[3].start = "2026-12-24T01:00:00Z".parse().unwrap();
        assert_eq!(
            today(&games, "2026-12-23T12:00[America/New_York]"),
            ["tonight", "next"]
        );
    }

    #[test]
    fn a_game_without_a_time_keeps_its_day() {
        let event = event("x", "2026-12-26T05:00Z", "pre", false, ["", ""]);
        let event = event.replacen('{', r#"{"timeValid": false, "#, 1);
        let game = read(&[event]).remove(0);
        let today = |now: &str| game.is_today(&now.parse().unwrap());
        assert!(today("2026-12-26T12:00[America/Los_Angeles]"));
        assert!(!today("2026-12-25T22:00[America/Los_Angeles]"));
    }

    #[test]
    fn only_games_that_may_be_on_need_the_scoreboard() {
        let now = "2026-12-24T01:00:00Z".parse().unwrap();
        let games = season();
        let on: Vec<_> = games.iter().filter(|game| game.may_be_on(now)).collect();
        assert_eq!(on.len(), 1);
        assert_eq!(on[0].id, "tonight");
    }
}
