//! What the radar saw, and when. Both sources give the same.

use super::area::Area;
use jiff::Timestamp;
use std::sync::Arc;
use std::time::Duration;
use ureq::Agent;

/// How far apart the pictures are, and how far they go back.
const STEP_MS: i64 = 10 * 60_000;
const BACK: i64 = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub at: Timestamp,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub area: Area,
    pub picture: Arc<[u8]>,
}

/// A time that there are pictures of, and what the source calls it.
#[derive(Clone, Debug)]
pub struct Moment {
    pub at: Timestamp,
    pub name: String,
}

pub trait Radar: Send {
    /// The moments that it has, oldest first.
    fn moments(&self) -> Result<Vec<Moment>, String>;

    fn parts(&self, moment: &Moment) -> Result<Vec<Part>, String>;
}

/// The newest moment, and with `all` one for every ten minutes of the hour before it.
fn choose(moments: &[Moment], all: bool) -> Vec<&Moment> {
    let Some(newest) = moments.last() else {
        return Vec::new();
    };
    let mut chosen = Vec::new();
    if all {
        // Round times, so that the next look chooses the same ones and gets only what is new.
        let last = newest.at.as_millisecond().div_euclid(STEP_MS);
        for step in last - BACK + 1..=last {
            let up_to = |moment: &&Moment| moment.at.as_millisecond() <= step * STEP_MS;
            chosen.extend(moments.iter().rev().find(up_to));
        }
    }
    chosen.push(newest);
    chosen.dedup_by_key(|moment| moment.at);
    chosen
}

/// Gets what is new since `before`.
pub fn look(radar: &dyn Radar, all: bool, before: &[Frame]) -> Result<Vec<Frame>, String> {
    let moments = radar.moments()?;
    let chosen = choose(&moments, all);
    let frames = chosen.into_iter().map(|moment| {
        if let Some(had) = before.iter().find(|frame| frame.at == moment.at) {
            return Ok(had.clone());
        }
        let parts = radar.parts(moment)?;
        Ok(Frame {
            at: moment.at,
            parts,
        })
    });
    frames.collect()
}

/// Gets a picture. `host` is for messages, because the link says where somebody lives.
pub fn picture(agent: &Agent, link: &str, host: &str) -> Result<Arc<[u8]>, String> {
    let reply = agent
        .get(link)
        .config()
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .call()
        .and_then(|mut reply| reply.body_mut().read_to_vec());
    let file = reply.map_err(|e| format!("cannot get the radar from {host}: {e}"))?;
    if !file.starts_with(b"\x89PNG") {
        return Err(format!("{host} doesn't answer with a picture"));
    }
    Ok(file.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Made {
        minutes: Vec<i64>,
        asked: RefCell<Vec<String>>,
    }

    impl Radar for RefCell<Made> {
        fn moments(&self) -> Result<Vec<Moment>, String> {
            let moment = |minute: &i64| Moment {
                at: Timestamp::from_second(minute * 60).unwrap(),
                name: minute.to_string(),
            };
            Ok(self.borrow().minutes.iter().map(moment).collect())
        }

        fn parts(&self, moment: &Moment) -> Result<Vec<Part>, String> {
            self.borrow().asked.borrow_mut().push(moment.name.clone());
            Ok(Vec::new())
        }
    }

    #[test]
    fn only_new_pictures_are_fetched() {
        let radar = RefCell::new(Made {
            minutes: (0..=60).map(|two| 600 + two * 2 + two % 3 / 2).collect(),
            asked: RefCell::default(),
        });
        let asked = || radar.borrow().asked.take();
        let one = look(&radar, false, &[]).unwrap();
        assert_eq!((one.len(), asked()), (1, vec!["720".to_owned()]));

        let frames = look(&radar, true, &one).unwrap();
        assert_eq!(asked(), ["668", "680", "690", "698", "710"]);
        assert_eq!(frames.len(), 6);
        assert!(frames.is_sorted_by_key(|frame| frame.at));

        radar.borrow_mut().minutes.extend([722, 724]);
        assert_eq!(look(&radar, true, &frames).unwrap().len(), 7);
        assert_eq!(asked(), ["724"]);
        radar.borrow_mut().minutes.clear();
        assert_eq!(look(&radar, true, &frames).unwrap(), []);
    }
}
