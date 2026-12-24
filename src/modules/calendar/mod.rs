//! `[calendar]`: what is coming up in ICS calendars.

mod ics;
mod month;

use super::fetch::Fetch;
use super::{
    Hidden, Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, clock_format, color, day_name,
    next_midnight, problem, settings, twelve, white, whole_path, yes,
};
use crate::words::{Words, fill};
use ics::{Event, Place, Source};
use jiff::civil::{Date, Weekday};
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use rune::{Align, Color, El, TextStyle, col, el, row, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "calendar",
    private: &["file", "hide"],
    build,
};

const LOOK_AGAIN: Duration = Duration::from_secs(600);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    calendars: Vec<Calendar>,
    /// How many events to show at most.
    #[serde(default = "five")]
    events: usize,
    /// How far ahead to look.
    #[serde(default = "year")]
    days: i64,
    #[serde(default = "twelve")]
    hours: u8,
    /// Leaves out events with one of these in their title.
    #[serde(default)]
    hide: Vec<String>,
    /// Shows which calendar an event is from.
    #[serde(default = "yes")]
    dots: bool,
    /// Shows the time of day, and not only the day.
    #[serde(default = "yes")]
    times: bool,
    #[serde(default)]
    layout: Layout,
    /// Only for a month.
    #[serde(default)]
    week_starts: WeekStart,
    /// Writes the month's name over it.
    #[serde(default = "yes")]
    heading: bool,
    #[serde(default = "white")]
    color: String,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Layout {
    #[default]
    List,
    /// Under a heading for each day.
    Days,
    /// The whole month, with dots for the events.
    Month,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum WeekStart {
    #[default]
    Sunday,
    Monday,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Calendar {
    link: Option<String>,
    file: Option<String>,
    /// The color of the dot by its events.
    #[serde(default = "blue")]
    color: String,
}

fn five() -> usize {
    5
}

fn year() -> i64 {
    365
}

fn blue() -> String {
    "#5cb0ff".into()
}

struct Shown {
    source: Option<Source>,
    fetch: Option<Fetch<Vec<Event>>>,
    color: Color,
}

struct Events {
    calendars: Vec<Shown>,
    count: usize,
    dots: bool,
    /// Leaves out the time of day without it.
    time_format: Option<&'static str>,
    layout: Layout,
    week_starts: Weekday,
    heading: bool,
    color: Color,
    now: ZonedDateTime,
    /// When an event starts or ends, or the day does.
    changes_at: i64,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if s.calendars.is_empty() {
        return Err("calendars is empty".into());
    }
    if s.events == 0 {
        return Err("events has to be at least 1".into());
    }
    if !(1..=3650).contains(&s.days) {
        return Err(format!("days is {}, but goes from 1 to 3650", s.days));
    }
    let days = if s.layout == Layout::Month {
        month::REACH
    } else {
        0..s.days
    };
    let hide = Hidden::new(&s.hide)?;
    let calendars = s.calendars.iter().map(|calendar| {
        let place = match (&calendar.link, &calendar.file) {
            (Some(link), None) => {
                let schemes = ["https://", "http://", "webcal://"];
                if !schemes.iter().any(|s| link.starts_with(s)) {
                    return Err(
                        "each calendar's link has to start with https:// or webcal://".into(),
                    );
                }
                Place::link(link)
            }
            (None, Some(file)) => {
                let path = whole_path(file)?;
                Place::File(path.ok_or("a calendar's file has to start with \"/\" or \"~/\"")?)
            }
            _ => return Err("calendars need either a link or a file each".into()),
        };
        Ok(Shown {
            source: Some(Source::new(place, days.clone(), hide.clone())),
            fetch: None,
            color: color(&calendar.color)?,
        })
    });
    Ok(Box::new(Events {
        calendars: calendars.collect::<Result<_, String>>()?,
        count: s.events,
        dots: s.dots,
        time_format: s.times.then_some(clock_format(s.hours)?),
        layout: s.layout,
        week_starts: match s.week_starts {
            WeekStart::Sunday => Weekday::Sunday,
            WeekStart::Monday => Weekday::Monday,
        },
        heading: s.heading,
        color: color(&s.color)?,
        now: ZonedDateTime::default(),
        changes_at: 0,
    }))
}

/// The words for when an event is, or when it ends if it has started.
struct When {
    /// Only if the rest doesn't say it.
    day: Option<String>,
    rest: Option<String>,
}

impl When {
    fn new(event: &Event, now: &ZonedDateTime, time_format: Option<&str>, words: &Words) -> Self {
        let zone = now.time_zone();
        let today = now.date();
        let start = event.start.to_zoned_datetime(zone.clone());
        let end = event.end.to_zoned_datetime(zone.clone());
        let on = |day: &str, time| Self {
            day: Some(day.into()),
            rest: time,
        };
        let until = |what: &str| Self {
            day: None,
            rest: Some(fill(words.until, what)),
        };
        let until_day = |date| {
            let day = day_name(date, today, words);
            until(&day.replace(words.tomorrow, &words.tomorrow.to_lowercase()))
        };
        if event.start > now.timestamp() {
            let time = time_format.filter(|_| !event.all_day);
            let time = time.map(|format| words.time(format, &start));
            return on(&day_name(start.date(), today, words), time);
        }
        if event.all_day {
            let last = end.date().saturating_sub(1.day());
            return if last <= today {
                on(words.today, None)
            } else {
                until_day(last)
            };
        }
        // At midnight it ends today, not tomorrow.
        let last = event.end - 1.millisecond();
        let last = last.to_zoned_datetime(zone.clone()).date();
        match time_format {
            Some(format) if last <= today => until(&words.time(format, &end)),
            None if last <= today => on(words.today, None),
            _ => until_day(last),
        }
    }

    fn whole(self) -> String {
        let parts: Vec<_> = self.day.into_iter().chain(self.rest).collect();
        parts.join(" ")
    }
}

impl Events {
    /// The next events of every calendar, each with its calendar's color.
    fn upcoming(&self) -> Vec<(&Event, Color)> {
        let now = self.now.timestamp();
        let mut events: Vec<_> = self
            .calendars
            .iter()
            .flat_map(|calendar| {
                let events = calendar.fetch.iter().flat_map(|f| &f.value).flatten();
                events.map(|event| (event, calendar.color))
            })
            .filter(|(event, _)| event.end > now)
            .collect();
        events.sort_by_key(|(event, _)| (event.start, !event.all_day));
        events.truncate(self.count);
        events
    }

    fn text(&self, what: &str, size: f32, look: &Look) -> El {
        text(what)
            .font(TextStyle::new(size, 500.0).family(look.font))
            .color(self.color)
    }

    /// The colors of the calendars with something on a date, up to three.
    fn dots_on(&self, date: Date) -> impl Iterator<Item = Color> {
        let zone = self.now.time_zone();
        let day = |at: Timestamp| at.to_zoned_datetime(zone.clone()).date();
        let is_on = move |event: &Event| {
            // An event that ends at midnight isn't on that day any more.
            let last = event
                .end
                .saturating_sub(1.nanosecond())
                .expect("no calendar units");
            (day(event.start)..=day(last.max(event.start))).contains(&date)
        };
        let busy = move |calendar: &&Shown| {
            let mut events = calendar.fetch.iter().flat_map(|f| &f.value).flatten();
            events.any(is_on)
        };
        self.calendars
            .iter()
            .filter(busy)
            .map(|calendar| calendar.color)
            .take(3)
    }

    fn month(&self, look: &Look) -> El {
        let h = look.size;
        let cell = look.width.unwrap_or(h * 22.0) / 7.0;
        let today = self.now.date();
        let first = month::first_day(today, self.week_starts);
        let heading = self.heading.then(|| {
            let name = look.words.time("%B %Y", &self.now);
            self.text(&name, h * 1.2, look)
                .align(Align::Center)
                .pb(h * 0.4)
        });
        let names = month::days(first).take(7).map(|day| {
            self.text(look.words.weekday(day), h * 0.8, look)
                .align(Align::Center)
                .w(cell)
                .opacity(0.6)
        });
        let day = |date: Date| {
            let number = self
                .text(&date.day().to_string(), h, look)
                .align(Align::Center);
            let round = el().size(h * 1.8, h * 1.8).radius(h * 0.9).center();
            let number = if date == today {
                round.fill(self.color).child(number.color(Color::BLACK))
            } else {
                round.child(number)
            };
            let dots = self.dots_on(date).filter(|_| self.dots);
            let dots = dots.map(|dot| el().size(h * 0.32, h * 0.32).radius(h * 0.16).fill(dot));
            let dots = row().h(h * 0.32).gap(h * 0.16).children(dots);
            let day = col()
                .w(cell)
                .items_center()
                .gap(h * 0.1)
                .child(number)
                .child(dots);
            if date.month() == today.month() {
                day
            } else {
                day.opacity(0.35)
            }
        };
        let days: Vec<_> = month::days(first).collect();
        let weeks = days
            .chunks(7)
            .map(|week| row().children(week.iter().copied().map(day)));
        let problems = self.calendars.iter().flat_map(|c| &c.fetch);
        let mut problems = problems
            .filter(|f| f.value.is_none())
            .flat_map(|f| &f.problem);
        col()
            .children(heading)
            .child(row().pb(h * 0.2).children(names))
            .child(col().gap(h * 0.3).children(weeks))
            .children(
                problems
                    .next()
                    .map(|why| problem(look.name, why, look).w(cell * 7.0)),
            )
    }
}

impl Module for Events {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let mut heard = false;
        for calendar in &mut self.calendars {
            let fetch = calendar.fetch.get_or_insert_with(|| {
                let source = calendar.source.take().expect("this only starts once");
                let name = cx.name.to_owned();
                Fetch::start(cx.name, cx.waker, LOOK_AGAIN, move |_| source.fetch(&name))
            });
            heard |= fetch.listen();
        }
        let due = cx.now.timestamp().as_millisecond() >= self.changes_at;
        if heard || due {
            self.now = cx.now.clone();
            let now = self.now.timestamp();
            let midnight = next_midnight(&self.now).timestamp();
            let events = self.upcoming();
            let times = events
                .iter()
                .flat_map(|(event, _)| [event.start, event.end]);
            let next = times.filter(|at| *at > now).min();
            let next = next.map_or(midnight, |at| at.min(midnight));
            self.changes_at = next.as_millisecond() + OFFSET_MS;
        }
        Update {
            changed: heard || due,
            wake: Wake::At(self.changes_at),
        }
    }

    fn view(&self, look: &Look) -> El {
        if self.layout == Layout::Month {
            return self.month(look);
        }
        let h = look.size;
        let line = |what: &str| self.text(what, h, look);
        let events = self.upcoming();
        let fetches = || self.calendars.iter().flat_map(|c| &c.fetch);
        if events.is_empty() {
            if let Some(why) = fetches().find_map(|f| f.problem.as_ref()) {
                return problem(look.name, why, look);
            }
            let loaded = fetches().any(|f| f.value.is_some());
            return el().children(loaded.then(|| line(look.words.no_events).opacity(0.6)));
        }
        let row = |event: &Event, dot: Color, when: Option<String>| {
            let dot = || el().size(h * 0.42, h * 0.42).radius(h * 0.21).fill(dot);
            row()
                .items_center()
                .gap(h * 0.6)
                .children(self.dots.then(dot))
                .child(
                    line(event.title.as_deref().unwrap_or(look.words.untitled))
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children(when.map(|when| line(&when).opacity(0.6)))
        };
        let mut lines = Vec::new();
        let mut day = None;
        for (event, dot) in events {
            let when = When::new(event, &self.now, self.time_format, look.words);
            if self.layout == Layout::List {
                lines.push(row(event, dot, Some(when.whole())));
                continue;
            }
            // An event that has started goes under today.
            let start = event.start.max(self.now.timestamp());
            let date = start.to_zoned_datetime(self.now.time_zone().clone()).date();
            if day != Some(date) {
                let name = day_name(date, self.now.date(), look.words);
                let name = line(&name).opacity(0.6);
                lines.push(if day.is_some() {
                    name.pt(h * 0.5)
                } else {
                    name
                });
                day = Some(date);
            }
            lines.push(row(event, dot, when.rest));
        }
        col()
            .w(look.width.unwrap_or(h * 22.0))
            .gap(h * 0.55)
            .children(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::EN;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        let one = "calendars = [{ link = 'webcal://x.test/a.ics', color = '#f00' }]\n";
        assert_eq!(try_build(one), None);
        assert_eq!(
            try_build(&format!(
                "{one}events = 3\ndays = 9\nhours = 24\ndots = false\ntimes = false\nlayout = 'days'\nweek_starts = 'monday'\nheading = false"
            )),
            None
        );
        assert!(try_build("calendars = []").unwrap().contains("empty"));
        let file = "calendars = [{ link = 'secret.ics' }]";
        let error = try_build(file).unwrap();
        assert!(error.contains("https://") && !error.contains("secret"));
        for (bad, says) in [
            ("[{}]", "either a link or a file"),
            (
                "[{ link = 'https://x.test', file = '/a.ics' }]",
                "either a link",
            ),
            ("[{ file = 'a.ics' }]", "a calendar's file"),
        ] {
            let error = try_build(&format!("calendars = {bad}")).unwrap();
            assert!(error.contains(says), "{error}");
        }
        assert_eq!(try_build("calendars = [{ file = '~/a.ics' }]"), None);
        for (bad, says) in [
            ("hide = ['a', '']", "hide"),
            ("events = 0", "events"),
            ("days = 0", "days"),
            ("hours = 13", "13"),
            ("layout = 'year'", "year"),
            ("week_starts = 'friday'", "friday"),
        ] {
            assert!(try_build(&format!("{one}{bad}")).unwrap().contains(says));
        }
    }

    #[test]
    fn times_are_short() {
        let now: ZonedDateTime = "2026-12-24T09:30:00[America/New_York]".parse().unwrap();
        let say = |start: &str, end: &str, all_day: bool| {
            let at = |time: &str| format!("2026-{time}:00-05:00").parse().unwrap();
            let event = Event {
                title: None,
                start: at(start),
                end: at(end),
                all_day,
            };
            [Some("%-I:%M %p"), None].map(|format| When::new(&event, &now, format, &EN).whole())
        };
        assert_eq!(
            say("12-24T15:00", "12-24T16:00", false),
            ["Today 3:00 PM", "Today"]
        );
        assert_eq!(
            say("12-25T00:00", "12-26T00:00", true),
            ["Tomorrow", "Tomorrow"]
        );
        assert_eq!(
            say("12-27T08:05", "12-27T09:00", false),
            ["Sun 8:05 AM", "Sun"]
        );
        assert_eq!(
            say("12-31T00:00", "12-31T23:00", true),
            ["Dec 31", "Dec 31"]
        );
        assert_eq!(say("12-24T00:00", "12-25T00:00", true), ["Today", "Today"]);
        assert_eq!(
            say("12-23T00:00", "12-27T00:00", true),
            ["Until Sat", "Until Sat"]
        );
        assert_eq!(
            say("12-24T09:00", "12-24T10:15", false),
            ["Until 10:15 AM", "Today"]
        );
        assert_eq!(
            say("12-24T09:00", "12-25T10:00", false),
            ["Until tomorrow", "Until tomorrow"]
        );
        assert_eq!(
            say("12-24T08:00", "12-25T00:00", false),
            ["Until 12:00 AM", "Today"]
        );
    }

    #[test]
    fn a_heading_has_the_day_already() {
        let now: ZonedDateTime = "2026-12-24T09:30:00[America/New_York]".parse().unwrap();
        let rest = |start: &str, end: &str, all_day: bool| {
            let at = |time: &str| format!("2026-{time}:00-05:00").parse().unwrap();
            let event = Event {
                title: None,
                start: at(start),
                end: at(end),
                all_day,
            };
            When::new(&event, &now, Some("%H:%M"), &EN).rest
        };
        let some = |rest: &str| Some(rest.to_owned());
        assert_eq!(rest("12-24T15:00", "12-24T16:00", false), some("15:00"));
        assert_eq!(rest("12-27T08:05", "12-27T09:00", false), some("08:05"));
        assert_eq!(rest("12-24T00:00", "12-25T00:00", true), None);
        assert_eq!(rest("12-25T00:00", "12-28T00:00", true), None);
        assert_eq!(rest("12-23T00:00", "12-27T00:00", true), some("Until Sat"));
        assert_eq!(
            rest("12-24T09:00", "12-24T10:15", false),
            some("Until 10:15")
        );
    }
}
