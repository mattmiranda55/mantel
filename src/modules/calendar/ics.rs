//! Reads events from ICS calendars.

use crate::modules::Hidden;
use crate::modules::fetch::{self, host};
use calcard::common::PartialDateTime;
use calcard::common::timezone::Tz;
use calcard::icalendar::dates::TimeOrDelta;
use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarEntry, ICalendarParameter, ICalendarParameterName,
    ICalendarParameterValue, ICalendarProperty, ICalendarStatus, ICalendarValue,
};
use calcard::{Entry, Parser};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::ops::Range;
use std::path::PathBuf;
use ureq::Agent;

/// Far more than the repeats in a real calendar, to stop a rule that repeats every second.
const MOST: usize = 1_000_000;
const MOST_BYTES: u64 = 50 << 20;

/// Where a calendar is.
pub enum Place {
    Link(String),
    File(PathBuf),
}

impl Place {
    pub fn link(link: &str) -> Self {
        // Calendar apps hand out webcal links, which are web links under another name.
        Self::Link(match link.strip_prefix("webcal://") {
            Some(rest) => format!("https://{rest}"),
            None => link.to_owned(),
        })
    }
}

pub struct Source {
    agent: Agent,
    place: Place,
    hide: Hidden,
    days: Range<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Not every event has one.
    pub title: Option<String>,
    pub start: Timestamp,
    /// Midnight after the last day, for an event that lasts all day.
    pub end: Timestamp,
    pub all_day: bool,
}

impl Source {
    /// `days` is what to read, counted from now. What is over by then is left out.
    pub fn new(place: Place, days: Range<i64>, hide: Hidden) -> Self {
        Self {
            agent: fetch::agent(),
            place,
            hide,
            days,
        }
    }

    /// `name` is the section to name in messages.
    pub fn fetch(&self, name: &str) -> Result<Vec<Event>, String> {
        let (from, text) = match &self.place {
            Place::Link(link) => {
                let host = host(link).to_owned();
                let reply = self.agent.get(link).call();
                let text = reply.and_then(|mut reply| {
                    let body = reply.body_mut().with_config().limit(MOST_BYTES);
                    body.read_to_vec()
                });
                let text = text.map_err(|e| format!("cannot get the calendar from {host}: {e}"))?;
                (host, text)
            }
            Place::File(path) => {
                let from = path.display().to_string();
                let mut text = Vec::new();
                File::open(path)
                    .and_then(|file| file.take(MOST_BYTES).read_to_end(&mut text))
                    .map_err(|e| format!("cannot read {from}: {e}"))?;
                (from, text)
            }
        };
        let text = String::from_utf8_lossy(&text);
        let mut events = events(name, &text, &ZonedDateTime::now(), &self.days)
            .map_err(|e| format!("{from}: {e}"))?;
        events.retain(|event| !self.hide.is_in(event.title.as_deref().unwrap_or_default()));
        Ok(events)
    }
}

/// The events on `days`, counted from `now`, soonest first.
fn events(
    name: &str,
    text: &str,
    now: &ZonedDateTime,
    days: &Range<i64>,
) -> Result<Vec<Event>, String> {
    let zone = now.time_zone();
    let zone_name = zone.iana_name().ok_or("this machine has no time zone")?;
    let default: Tz = zone_name
        .parse()
        .map_err(|()| format!("calendars don't know the time zone {zone_name}"))?;
    let day = |days: i64| {
        let day = now.checked_add(days.days());
        day.map_err(|e| format!("days is too high: {e}"))
    };
    let (from, until) = (day(days.start)?, day(days.end)?);

    let mut parser = Parser::new(text);
    let mut events = Vec::new();
    let mut found = false;
    loop {
        match parser.entry() {
            Entry::ICalendar(mut calendar) => {
                found = true;
                prepare(&mut calendar, default, until.date())?;
                read(name, &calendar, default, zone, &mut events)?;
            }
            Entry::Eof => break,
            _ => {}
        }
    }
    if !found {
        return Err("this is not a calendar".into());
    }
    let (from, until) = (from.timestamp(), until.timestamp());
    events.retain(|event| event.end > from && event.start < until);
    events.sort_by(|a, b| (a.start, !a.all_day, &a.title).cmp(&(b.start, !b.all_day, &b.title)));
    Ok(events)
}

/// Gets a calendar ready to expand, which works around four things in `calcard`.
///
/// - It pairs a moved event with its original by `SEQUENCE` and time. Two events can share both, and
///   a moved one often has another `SEQUENCE`, so each event gets a number of its own there.
/// - It spends its whole limit on the first rule that never ends, so those get an end.
/// - It reads the start of a repeating event as local time even if it is in UTC.
/// - It compares the end of a rule in UTC with local times.
fn prepare(calendar: &mut ICalendar, default: Tz, last: Date) -> Result<(), String> {
    let zones = calendar.build_owned_tz_resolver().with_default(default);
    let mut numbers = HashMap::new();
    for (index, part) in calendar.components.iter_mut().enumerate() {
        let next = index as i64;
        let number = match part.uid() {
            Some(uid) => *numbers.entry(uid.to_owned()).or_insert(next),
            None => next,
        };
        part.entries
            .retain(|entry| entry.name != ICalendarProperty::Sequence);
        part.entries.push(ICalendarEntry {
            name: ICalendarProperty::Sequence,
            params: Vec::new(),
            values: vec![ICalendarValue::Integer(number)],
        });

        let mut zone = default;
        for entry in &mut part.entries {
            if entry.name != ICalendarProperty::Dtstart {
                continue;
            }
            if let Some(ICalendarValue::PartialDateTime(start)) = entry.values.first()
                && start.has_zone()
            {
                entry.params = vec![ICalendarParameter {
                    name: ICalendarParameterName::Tzid,
                    value: ICalendarParameterValue::Text("UTC".into()),
                }];
            }
            zone = zones.resolve_or_default(entry.tz_id());
        }
        for value in part.entries.iter_mut().flat_map(|e| &mut e.values) {
            let ICalendarValue::RecurrenceRule(rule) = value else {
                continue;
            };
            let end = match &rule.until {
                Some(until) if until.has_zone() => {
                    let until = until.to_date_time_with_tz(Tz::UTC);
                    let until = until.ok_or("a repeating event ends on a strange date")?;
                    let local = until.with_timezone(&zone).naive_local().to_string();
                    local.parse().map_err(|e| format!("{local}: {e}"))?
                }
                Some(until) if until.has_time() => continue,
                Some(until) => {
                    let until = until.to_date_time_with_tz(Tz::UTC);
                    let until = until.ok_or("a repeating event ends on a strange date")?;
                    let day = until.naive_local().date().to_string();
                    let day: Date = day.parse().map_err(|e| format!("{day}: {e}"))?;
                    day.at(23, 59, 59, 0)
                }
                None if rule.count.is_some() => continue,
                None => last.at(23, 59, 59, 0),
            };
            rule.until = Some(partial(end));
        }
    }
    Ok(())
}

fn partial(at: DateTime) -> PartialDateTime {
    PartialDateTime {
        year: Some(at.year() as u16),
        month: Some(at.month() as u8),
        day: Some(at.day() as u8),
        hour: Some(at.hour() as u8),
        minute: Some(at.minute() as u8),
        second: Some(at.second() as u8),
        ..Default::default()
    }
}

fn first<'a>(part: &'a ICalendarComponent, name: &ICalendarProperty) -> Option<&'a ICalendarValue> {
    let entry = part.entries.iter().find(|entry| entry.name == *name)?;
    entry.values.first()
}

fn read(
    name: &str,
    calendar: &ICalendar,
    default: Tz,
    zone: &TimeZone,
    events: &mut Vec<Event>,
) -> Result<(), String> {
    let expanded = calendar.expand_dates(default, MOST);
    if expanded.events.len() >= MOST {
        return Err("an event repeats too often".into());
    }
    for bad in &expanded.errors {
        eprintln!("mantel: [{name}] left out an event: {}", bad.error);
    }
    for event in expanded.events {
        let part = &calendar.components[event.comp_id as usize];
        let status = first(part, &ICalendarProperty::Status);
        if status == Some(&ICalendarValue::Status(ICalendarStatus::Cancelled)) {
            continue;
        }
        let title = match first(part, &ICalendarProperty::Summary) {
            Some(ICalendarValue::Text(title)) if !title.trim().is_empty() => Some(title.trim()),
            _ => None,
        };
        let all_day = matches!(
            first(part, &ICalendarProperty::Dtstart),
            Some(ICalendarValue::PartialDateTime(start)) if !start.has_time()
        );
        let (start, end) = if all_day {
            let day = |date: String| -> Result<Timestamp, String> {
                let date: Date = date.parse().map_err(|e| format!("{date}: {e}"))?;
                let start = date
                    .to_zoned_datetime(zone.clone())
                    .map_err(|e| e.to_string())?;
                Ok(start.timestamp())
            };
            let first = event.start.naive_local().date();
            let end = match event.end {
                TimeOrDelta::Time(end) => end.naive_local().date(),
                TimeOrDelta::Delta(length) => first + length,
            };
            // Some calendars end a one-day event on the day it starts.
            let end = end.max(first.succ_opt().ok_or("a date is too late")?);
            (day(first.to_string())?, day(end.to_string())?)
        } else {
            let (start, end) = event.timestamps();
            let time = |s| Timestamp::from_second(s).map_err(|e| e.to_string());
            (time(start)?, time(end)?)
        };
        events.push(Event {
            title: title.map(str::to_owned),
            start,
            end,
            all_day,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(parts: &str, now: &str, days: i64) -> Vec<String> {
        show_between(parts, now, 0..days)
    }

    fn show_between(parts: &str, now: &str, days: Range<i64>) -> Vec<String> {
        let text = format!("BEGIN:VCALENDAR\nVERSION:2.0\n{parts}\nEND:VCALENDAR\n");
        let now: ZonedDateTime = format!("{now}[America/New_York]").parse().unwrap();
        let events = events("calendar", &text.replace('\n', "\r\n"), &now, &days).unwrap();
        let events = events.iter().map(|e| {
            let start = e.start.to_zoned_datetime(now.time_zone().clone());
            let format = if e.all_day { "%m-%d" } else { "%m-%d %H:%M" };
            let title = e.title.as_deref().unwrap_or("Untitled");
            format!("{} {title}", start.strftime(format))
        });
        events.collect()
    }

    fn event(uid: &str, title: &str, rest: &str) -> String {
        format!("BEGIN:VEVENT\nUID:{uid}\nSUMMARY:{title}\n{rest}\nEND:VEVENT\n")
    }

    #[test]
    fn a_file_works_like_a_link() {
        let path = std::env::temp_dir().join(format!("mantel-{}.ics", std::process::id()));
        let day = ZonedDateTime::now().tomorrow().unwrap().strftime("%Y%m%d");
        let start = format!("DTSTART;VALUE=DATE:{day}");
        let events = event("a", "Busy", &start) + &event("b", "Lunch", &start);
        let text = format!("BEGIN:VCALENDAR\nVERSION:2.0\n{events}END:VCALENDAR\n");
        std::fs::write(&path, text).unwrap();
        let hide = Hidden::new(&["busy".into()]).unwrap();
        let source = Source::new(Place::File(path.clone()), 0..9, hide);
        let events = source.fetch("calendar").unwrap();
        let titles: Vec<_> = events.iter().map(|e| e.title.as_deref()).collect();
        assert_eq!(titles, [Some("Lunch")]);
        std::fs::remove_file(path).unwrap();
        let error = source.fetch("calendar").unwrap_err();
        assert!(error.starts_with("cannot read /"), "{error}");
    }

    #[test]
    fn repeating_events_keep_their_local_time() {
        // Clocks go back on November 1.
        let weekly = event(
            "a",
            "Class",
            "DTSTART;TZID=America/New_York:20100107T090000\nDTEND;TZID=America/New_York:20100107T100000\nRRULE:FREQ=WEEKLY;BYDAY=TH\nEXDATE;TZID=America/New_York:20261105T090000",
        );
        let yearly = event(
            "b",
            "Birthday",
            "DTSTART;VALUE=DATE:19800101\nRRULE:FREQ=YEARLY",
        );
        let once = event(
            "c",
            "Call",
            "DTSTART:20261030T150000Z\nDTEND:20261030T160000Z",
        );
        assert_eq!(
            show(
                &format!("{weekly}{yearly}{once}"),
                "2026-10-29T08:00:00",
                100
            ),
            [
                "10-29 09:00 Class",
                "10-30 11:00 Call",
                "11-12 09:00 Class",
                "11-19 09:00 Class",
                "11-26 09:00 Class",
                "12-03 09:00 Class",
                "12-10 09:00 Class",
                "12-17 09:00 Class",
                "12-24 09:00 Class",
                "12-31 09:00 Class",
                "01-01 Birthday",
                "01-07 09:00 Class",
                "01-14 09:00 Class",
                "01-21 09:00 Class",
                "01-28 09:00 Class",
                "02-04 09:00 Class",
            ]
        );
    }

    #[test]
    fn a_moved_event_replaces_only_its_own_original() {
        let at = |day: u32, hour: u32| format!("202612{day:02}T{hour:02}0000Z");
        let weekly = |uid, title| {
            let rest = format!(
                "SEQUENCE:0\nDTSTART:{}\nDURATION:PT1H\nRRULE:FREQ=WEEKLY",
                at(1, 14)
            );
            event(uid, title, &rest)
        };
        let moved = format!(
            "SEQUENCE:3\nRECURRENCE-ID:{}\nDTSTART:{}\nDURATION:PT1H",
            at(8, 14),
            at(9, 18)
        );
        let cancelled = format!(
            "RECURRENCE-ID:{}\nDTSTART:{}\nSTATUS:CANCELLED",
            at(15, 14),
            at(15, 14)
        );
        let parts = [
            weekly("a", "A"),
            weekly("b", "B"),
            event("b", "B moved", &moved),
            event("b", "B", &cancelled),
        ];
        assert_eq!(
            show(&parts.concat(), "2026-12-07T08:00:00", 10),
            ["12-08 09:00 A", "12-09 13:00 B moved", "12-15 09:00 A"]
        );
    }

    #[test]
    fn repeats_stop_when_they_should() {
        let daily = |uid, hour, until| {
            let rest = format!(
                "DTSTART;TZID=America/New_York:20261201T{hour}0000\nDURATION:PT1H\nRRULE:FREQ=DAILY;UNTIL={until}"
            );
            event(uid, uid, &rest)
        };
        // The first ends as December 10 does in New York, the second on its last day.
        let parts = daily("early", "02", "20261211T045959Z") + &daily("day", "09", "20261210");
        assert_eq!(
            show(&parts, "2026-12-10T00:00:00", 9),
            ["12-10 02:00 early", "12-10 09:00 day"]
        );
    }

    #[test]
    fn events_show_until_they_are_over() {
        let trip = event(
            "a",
            "Trip",
            "DTSTART;VALUE=DATE:20261220\nDTEND;VALUE=DATE:20261225",
        );
        let call = event(
            "b",
            "Call",
            "DTSTART:20261224T140000Z\nDTEND:20261224T150000Z",
        );
        let text = format!("{trip}{call}");
        assert_eq!(
            show(&text, "2026-12-24T09:59:00", 5),
            ["12-20 Trip", "12-24 09:00 Call"]
        );
        assert_eq!(show(&text, "2026-12-24T10:00:00", 5), ["12-20 Trip"]);
        assert_eq!(show(&text, "2026-12-25T00:00:00", 5), [""; 0]);
    }

    #[test]
    fn outlook_time_zones_work() {
        let start = "DTSTART;TZID=Pacific Standard Time:20261224T090000\nDURATION:PT1H";
        let text = event("a", "Lunch\\, late", start);
        assert_eq!(
            show(&text, "2026-12-24T08:00:00", 1),
            ["12-24 12:00 Lunch, late"]
        );
    }

    #[test]
    fn a_web_page_is_not_a_calendar() {
        let now = "2026-12-24T08:00:00[America/New_York]".parse().unwrap();
        let error = events("calendar", "<html>Sign in</html>", &now, &(0..5)).unwrap_err();
        assert!(error.contains("not a calendar"));
    }

    #[test]
    fn a_month_has_the_days_before_today() {
        let weekly = event(
            "a",
            "Class",
            "DTSTART;TZID=America/New_York:20100107T090000\nDURATION:PT1H\nRRULE:FREQ=WEEKLY",
        );
        let trip = event(
            "b",
            "Trip",
            "DTSTART;VALUE=DATE:20261213\nDTEND;VALUE=DATE:20261215",
        );
        assert_eq!(
            show_between(&format!("{weekly}{trip}"), "2026-12-24T08:00:00", -10..5),
            ["12-13 Trip", "12-17 09:00 Class", "12-24 09:00 Class"]
        );
    }
}
