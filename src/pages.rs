//! Which page is on screen, and when it turns.

use crate::config::Page;
use crate::control::Turn;
use crate::mistakes::unknown;
use crate::modules::{OFFSET_MS, next_change};
use jiff::{Timestamp, ZonedDateTime};

/// How long to put off a turn at a time.
const WAIT_MS: i64 = 10_000;

#[derive(Default)]
pub struct Pages {
    list: Vec<Page>,
    every_ms: i64,
    /// The name of the one on screen, if any is in its hours.
    pub current: Option<String>,
    /// Until when a page stays that was picked by hand, in Unix milliseconds.
    held_until: Option<i64>,
    /// In Unix milliseconds. Nothing turns if no other page can come.
    pub turns_at: Option<i64>,
    /// The name of the page that comes then.
    coming: Option<String>,
}

fn is_open(page: &Page, now: &ZonedDateTime) -> bool {
    page.times.contains(now)
}

/// The page after the current one that is in its hours, which can be the same one again.
fn next_page(pages: &[Page], current: Option<&str>, now: &ZonedDateTime) -> Option<usize> {
    let current = pages.iter().position(|page| Some(&*page.name) == current);
    let after = current.map_or(0, |index| index + 1);
    let mut order = (after..pages.len()).chain(0..after);
    order.find(|index| is_open(&pages[*index], now))
}

impl Pages {
    /// Takes over the pages of a new config. It stays on the same one, if that is still there and in
    /// its hours.
    pub fn load(&mut self, list: Vec<Page>, every_ms: i64, now: &ZonedDateTime) {
        self.list = list;
        self.every_ms = every_ms;
        self.look_again(now);
    }

    /// Starts over with the clock, because the time jumped or the pages changed.
    pub fn look_again(&mut self, now: &ZonedDateTime) {
        let held = self.is_held(now);
        let stays = self
            .current()
            .is_some_and(|page| held || is_open(page, now));
        if stays {
            self.plan(now);
        } else {
            self.turn(now);
        }
    }

    /// Turns the page if it is time.
    pub fn turn_if_due(&mut self, now: &ZonedDateTime) {
        let now_ms = now.timestamp().as_millisecond();
        if self.turns_at.is_some_and(|at| at <= now_ms) {
            self.turn(now);
        }
    }

    fn is_held(&self, now: &ZonedDateTime) -> bool {
        let now_ms = now.timestamp().as_millisecond();
        self.held_until.is_some_and(|until| until > now_ms)
    }

    /// Turns to a page by hand, which then stays for at least one `every`, even outside its hours.
    pub fn pick(&mut self, to: &Turn, now: &ZonedDateTime) -> Result<(), String> {
        if self.list.is_empty() {
            return Err("the config has no pages".into());
        }
        let mut list = self.list.clone();
        if *to == Turn::Previous {
            list.reverse();
        }
        let index = if let Turn::To(name) = to {
            let names: Vec<_> = list.iter().map(|page| &*page.name).collect();
            let index = names.iter().position(|known| known == name);
            index.ok_or_else(|| unknown("page", name, &names))?
        } else {
            let next = next_page(&list, self.current.as_deref(), now);
            let other = next.filter(|index| Some(&list[*index].name) != self.current.as_ref());
            other.ok_or("no other page is in its hours")?
        };
        self.current = Some(list.swap_remove(index).name);
        self.stay(now);
        Ok(())
    }

    /// Keeps the page for at least one more `every`, because somebody uses it.
    pub fn stay(&mut self, now: &ZonedDateTime) {
        // The round time after it.
        let whole = now.timestamp().as_millisecond() + self.every_ms - 1;
        self.held_until = Some(next_change(whole, self.every_ms));
        self.plan(now);
    }

    /// Puts off a turn that is due, because somebody uses the page.
    pub fn wait_if_due(&mut self, now: &ZonedDateTime) {
        let now_ms = now.timestamp().as_millisecond();
        if self.turns_at.is_some_and(|at| at <= now_ms) {
            self.held_until = Some(next_change(now_ms, WAIT_MS));
            self.plan(now);
        }
    }

    /// The names of all pages, with a mark at the one on screen.
    pub fn names(&self) -> Vec<String> {
        let mark = |page: &Page| {
            let on = Some(&page.name) == self.current.as_ref();
            format!("{} {}", if on { "*" } else { " " }, page.name)
        };
        self.list.iter().map(mark).collect()
    }

    fn turn(&mut self, now: &ZonedDateTime) {
        self.held_until = None;
        self.current = self.next(now);
        self.plan(now);
    }

    /// Works out when the page turns, and to which one.
    fn plan(&mut self, now: &ZonedDateTime) {
        let open = self.list.iter().filter(|page| is_open(page, now)).count();
        let every =
            (open > 1).then(|| next_change(now.timestamp().as_millisecond(), self.every_ms));
        let times = self
            .list
            .iter()
            .filter_map(|page| page.times.next_change(now));
        let times = times.map(|at| at.as_millisecond() + OFFSET_MS);
        let next = every.into_iter().chain(times).min();
        self.turns_at = self.held_until.filter(|_| self.is_held(now)).or(next);
        let turns_at = self
            .turns_at
            .and_then(|ms| Timestamp::from_millisecond(ms).ok());
        let zone = now.time_zone();
        self.coming = turns_at.and_then(|at| self.next(&at.to_zoned_datetime(zone.clone())));
    }

    /// The page that would come after the current one at a time.
    fn next(&self, at: &ZonedDateTime) -> Option<String> {
        let index = next_page(&self.list, self.current.as_deref(), at)?;
        Some(self.list[index].name.clone())
    }

    fn current(&self) -> Option<&Page> {
        let name = self.current.as_ref()?;
        self.list.iter().find(|page| page.name == *name)
    }

    /// Whether a module is on screen, because it is on this page or on every page.
    pub fn shows(&self, module: &str) -> bool {
        let has = |page: &Page| page.modules.iter().any(|name| name == module);
        self.current().is_some_and(has) || !self.list.iter().any(has)
    }

    /// The first page that has a module.
    pub fn page_with(&self, module: &str) -> Option<String> {
        let has = |page: &&Page| page.modules.iter().any(|name| name == module);
        self.list.iter().find(has).map(|page| page.name.clone())
    }

    /// When a module gets on screen, if the next page has it and this one doesn't.
    pub fn comes_at(&self, module: &str) -> Option<i64> {
        let coming = |page: &&Page| Some(&page.name) == self.coming.as_ref();
        let page = self.list.iter().find(coming)?;
        let comes = page.modules.iter().any(|name| name == module) && !self.shows(module);
        self.turns_at.filter(|_| comes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hours::Times;

    fn page(name: &str, hours: Option<(&str, &str)>) -> Page {
        Page {
            name: name.into(),
            modules: vec!["clock".into(), format!("date.{name}")],
            times: {
                let (from, to) = hours.unzip();
                Times::new(from, to, None).unwrap()
            },
        }
    }

    fn at(time: &str) -> ZonedDateTime {
        format!("2026-12-24T{time}[America/New_York]")
            .parse()
            .unwrap()
    }

    /// Follows the pages from a time on: when each of the next ones came.
    fn follow(pages: &mut Pages, from: &str, turns: usize) -> Vec<String> {
        let mut now = at(from);
        let turn = |_| {
            let next = Timestamp::from_millisecond(pages.turns_at?).unwrap();
            assert!(next > now.timestamp());
            now = next.to_zoned_datetime(now.time_zone().clone());
            pages.turn_if_due(&now);
            let page = pages.current.as_deref().unwrap_or("-");
            Some(format!("{} {page}", now.strftime("%H:%M:%S")))
        };
        (0..turns).map_while(turn).collect()
    }

    fn load(list: Vec<Page>, every_ms: i64, now: &str) -> Pages {
        let mut pages = Pages::default();
        pages.load(list, every_ms, &at(now));
        pages
    }

    #[test]
    fn pages_take_turns_in_order() {
        let list = [page("a", None), page("b", None), page("c", None)];
        let next = |current| next_page(&list, current, &at("12:00:00"));
        assert_eq!(next(None), Some(0));
        assert_eq!(next(Some("a")), Some(1));
        assert_eq!(next(Some("c")), Some(0));
        assert_eq!(next(Some("gone")), Some(0));
        assert_eq!(next_page(&[], Some("a"), &at("12:00:00")), None);

        let mut pages = load(list.to_vec(), 30_000, "12:00:10");
        assert_eq!(pages.current.as_deref(), Some("a"));
        assert_eq!(
            follow(&mut pages, "12:00:10", 4),
            ["12:00:32 b", "12:01:02 c", "12:01:32 a", "12:02:02 b"]
        );
    }

    #[test]
    fn hours_turn_the_page_as_well() {
        let list = vec![page("day", None), page("evening", Some(("20:00", "23:30")))];
        let mut pages = load(list, 24 * 3_600_000, "19:30:00");
        assert_eq!(
            follow(&mut pages, "19:30:00", 3),
            ["20:00:02 evening", "23:30:02 day", "20:00:02 evening"]
        );
    }

    #[test]
    fn one_page_stays_and_none_is_fine_too() {
        let mut pages = load(vec![page("a", None)], 5_000, "12:00:00");
        assert_eq!(pages.turns_at, None);
        assert_eq!(follow(&mut pages, "12:00:00", 1), [""; 0]);

        let night = vec![page("a", Some(("20:00", "22:00")))];
        let mut pages = load(night, 5_000, "12:00:00");
        assert_eq!(pages.current, None);
        assert_eq!(
            follow(&mut pages, "12:00:00", 3),
            ["20:00:02 a", "22:00:02 -", "20:00:02 a"]
        );
        assert_eq!(load(vec![], 5_000, "12:00:00").turns_at, None);
    }

    #[test]
    fn a_new_config_stays_on_the_page_if_it_can() {
        let now = at("12:00:10");
        let mut pages = load(vec![page("a", None), page("b", None)], 60_000, "12:00:10");
        pages.turn(&now);
        assert_eq!(pages.current.as_deref(), Some("b"));
        pages.load(
            vec![page("c", None), page("a", None), page("b", None)],
            5_000,
            &now,
        );
        assert_eq!(pages.current.as_deref(), Some("b"));
        assert_eq!(
            pages.turns_at,
            Some(at("12:00:12").timestamp().as_millisecond())
        );
        pages.load(vec![page("c", None), page("a", None)], 5_000, &now);
        assert_eq!(pages.current.as_deref(), Some("c"));
        let closed = page("c", Some(("13:00", "14:00")));
        pages.load(vec![closed, page("a", None)], 5_000, &now);
        assert_eq!(pages.current.as_deref(), Some("a"));
        pages.load(vec![], 60_000, &now);
        assert_eq!((pages.current.as_deref(), pages.turns_at), (None, None));
    }

    #[test]
    fn a_page_shows_its_modules_and_those_of_every_page() {
        let mut pages = load(vec![page("a", None), page("b", None)], 60_000, "12:00:10");
        let shown =
            |pages: &Pages| ["clock", "date.a", "date.b", "news"].map(|module| pages.shows(module));
        assert_eq!(shown(&pages), [true, true, false, true]);
        pages.turn(&at("12:00:10"));
        assert_eq!(shown(&pages), [true, false, true, true]);
        assert_eq!(shown(&Pages::default()), [true; 4]);

        let comes = ["clock", "date.a", "date.b", "news"].map(|module| pages.comes_at(module));
        let turn = at("12:01:02").timestamp().as_millisecond();
        assert_eq!(comes, [None, Some(turn), None, None]);
        assert_eq!(Pages::default().comes_at("clock"), None);
    }

    #[test]
    fn a_page_picked_by_hand_stays_for_a_whole_turn() {
        let evening = page("c", Some(("20:00", "23:30")));
        let mut pages = load(
            vec![page("a", None), page("b", None), evening],
            30_000,
            "12:00:10",
        );
        let now = at("12:00:10");
        let mut pick = |to: Turn| {
            pages.pick(&to, &now)?;
            let page = pages.current.clone().unwrap();
            Ok::<_, String>(format!("{page}, {}", follow(&mut pages, "12:00:10", 1)[0]))
        };
        // The next round time is 12:00:32, which is too soon. The follow-up turns the page once more.
        assert_eq!(pick(Turn::Next).unwrap(), "b, 12:01:02 a");
        assert_eq!(pick(Turn::Previous).unwrap(), "b, 12:01:02 a");
        assert_eq!(pick(Turn::Previous).unwrap(), "b, 12:01:02 a");
        // Outside its hours.
        assert_eq!(pick(Turn::To("c".into())).unwrap(), "c, 12:01:02 a");
        let unknown = pick(Turn::To("d".into())).unwrap_err();
        assert_eq!(
            unknown,
            "there is no page called \"d\". The pages are: a, b, c"
        );

        // Somebody is using it when it is time to turn.
        pages.pick(&Turn::To("c".into()), &now).unwrap();
        pages.wait_if_due(&at("12:00:50"));
        assert_eq!(
            pages.turns_at,
            Some(at("12:01:02").timestamp().as_millisecond())
        );
        pages.wait_if_due(&at("12:01:02"));
        pages.turn_if_due(&at("12:01:02"));
        assert_eq!(pages.current.as_deref(), Some("c"));
        assert_eq!(follow(&mut pages, "12:01:02", 1), ["12:01:12 a"]);

        pages.pick(&Turn::To("c".into()), &now).unwrap();
        assert_eq!(pages.names(), ["  a", "  b", "* c"]);
        // It stays through a new config, unless that has no such page.
        let evening = page("c", Some(("20:00", "23:30")));
        pages.load(vec![page("a", None), evening], 30_000, &now);
        assert_eq!(pages.current.as_deref(), Some("c"));
        assert_eq!(
            follow(&mut pages, "12:00:10", 2),
            ["12:01:02 a", "20:00:02 c"]
        );
        pages.pick(&Turn::To("c".into()), &now).unwrap();
        pages.load(vec![page("a", None)], 30_000, &now);
        assert_eq!(
            (pages.current.as_deref(), pages.turns_at),
            (Some("a"), None)
        );
        assert!(pages.pick(&Turn::Next, &now).unwrap_err().contains("hours"));
        assert!(
            Pages::default()
                .pick(&Turn::Next, &now)
                .unwrap_err()
                .contains("no pages")
        );
        // No page is in its hours.
        let mut pages = load(vec![page("a", Some(("20:00", "22:00")))], 5_000, "12:00:00");
        assert!(pages.pick(&Turn::Previous, &now).is_err());
        pages.pick(&Turn::To("a".into()), &now).unwrap();
        assert_eq!(
            follow(&mut pages, "12:00:10", 2),
            ["12:00:17 -", "20:00:02 a"]
        );
    }
}
