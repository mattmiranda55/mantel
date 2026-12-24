//! `[script]`: what a command prints.

mod run;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, OFFSET_MS, Poll, Update, Wake, color, duration, every_ms, next_change,
    problem, settings,
};
use jiff::SignedDuration;
use run::{Command, Outcome, Stop};
use rune::{Align, Color, El, TextStyle, col, el, text};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "script",
    private: &["command"],
    build,
};

const MINUTE_MS: i64 = 60_000;

/// New output waits from this far into a minute, because the clock is about to flip.
const HOLD_MS: i64 = MINUTE_MS - 1_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    command: String,
    /// How long to wait before running it again.
    #[serde(default = "minute")]
    every: String,
    /// How long it can take.
    #[serde(default = "ten_seconds")]
    timeout: String,
    /// The most lines to show.
    #[serde(default = "one")]
    lines: usize,
    #[serde(default = "white")]
    color: String,
}

fn minute() -> String {
    "1m".into()
}

fn ten_seconds() -> String {
    "10s".into()
}

fn one() -> usize {
    1
}

fn white() -> String {
    "#ffffff".into()
}

struct Script {
    command: Option<Command>,
    _stop: Stop,
    fetch: Option<Fetch<Outcome>>,
    every: Duration,
    lines: usize,
    color: Color,
    /// Why the last run failed, without the detail that can differ each time.
    logged: Option<String>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    if s.command.trim().is_empty() {
        return Err("command is empty".into());
    }
    if s.lines == 0 {
        return Err("lines has to be at least 1".into());
    }
    let timeout = duration("timeout", &s.timeout)?;
    if timeout < SignedDuration::from_secs(1) {
        return Err(format!(
            "timeout is {:?}, but can't be under a second",
            s.timeout
        ));
    }
    let (command, stop) = Command::new(s.command, timeout.unsigned_abs());
    Ok(Box::new(Script {
        command: Some(command),
        _stop: stop,
        fetch: None,
        every: Duration::from_millis(every_ms(&s.every)?.unsigned_abs()),
        lines: s.lines,
        color: color(&s.color)?,
        logged: None,
    }))
}

/// The first lines of a text, without the empty ones around it.
fn first_lines(text: &str, count: usize) -> String {
    let lines = text.lines().map(str::trim_end);
    let lines: Vec<_> = lines.skip_while(|l| l.is_empty()).take(count).collect();
    lines.join("\n").trim_end().into()
}

fn message(why: &str, detail: Option<&str>) -> String {
    detail.map_or(why.into(), |detail| format!("{why}: {detail}"))
}

impl Module for Script {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let command = self.command.take().expect("this only starts once");
            let lines = self.lines;
            // A failure is a value here, because `Fetch` has its own pace for trying again.
            Fetch::start(cx.name, cx.waker, self.every, move |_| {
                Ok(match command.run() {
                    Outcome::Passed(text) => Outcome::Passed(first_lines(&text, lines)),
                    failed => failed,
                })
            })
        });
        let now_ms = cx.now.timestamp().as_millisecond();
        let clear = (OFFSET_MS..HOLD_MS).contains(&now_ms.rem_euclid(MINUTE_MS));
        let changed = clear && fetch.listen();
        if changed {
            let failure = match &fetch.value {
                Some(Outcome::Failed { why, detail }) => Some((why, detail.as_deref())),
                _ => None,
            };
            if let Some((why, detail)) = failure
                && self.logged.as_ref() != Some(why)
            {
                eprintln!("mantel: [{}] {}", cx.name, message(why, detail));
            }
            self.logged = failure.map(|(why, _)| why.clone());
        }
        Update {
            changed,
            wake: Wake::At(next_change(now_ms, MINUTE_MS)),
        }
    }

    fn view(&self, look: &Look) -> El {
        let shown = match self.fetch.as_ref().and_then(|fetch| fetch.value.as_ref()) {
            None => return el(),
            Some(Outcome::Failed { why, detail }) => {
                return problem(look.name, &message(why, detail.as_deref()), look);
            }
            Some(Outcome::Passed(shown)) => shown,
        };
        let widest = look.width.unwrap_or(look.screen_w * 0.8);
        let lines = shown.lines().map(|line| {
            text(if line.is_empty() { " " } else { line })
                .font(TextStyle::new(look.size, 500.0).family(look.font))
                .color(self.color)
                .truncate()
                .max_w(widest)
        });
        let block = match look.align {
            Align::Start => col().items_start(),
            Align::End => col().items_end(),
            _ => col().items_center(),
        };
        let block = match look.width {
            Some(width) => block.w(width),
            None => block,
        };
        block.gap(look.size * 0.15).children(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Tx, Waker};
    use std::sync::Arc;
    use std::sync::mpsc::channel;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        let one = "command = 'uptime -p'\n";
        assert_eq!(try_build(one), None);
        let full = "every = '10s'\ntimeout = '1m'\nlines = 4\ncolor = '#0f0'";
        assert_eq!(try_build(&format!("{one}{full}")), None);
        assert!(try_build("").unwrap().contains("command"));
        assert!(try_build("command = ' '").unwrap().contains("empty"));
        for (bad, says) in [
            ("every = '0s'", "every"),
            ("timeout = '0s'", "timeout"),
            ("timeout = 'x'", "timeout"),
            ("lines = 0", "lines"),
            ("color = 'red'", "red"),
        ] {
            let error = try_build(&format!("{one}{bad}")).unwrap();
            assert!(error.contains(says), "{error}");
        }
    }

    #[test]
    fn only_the_first_lines_are_kept() {
        assert_eq!(first_lines("\n\n  a \n\nb\nc\n", 3), "  a\n\nb");
        assert_eq!(first_lines("a\n\n\n", 9), "a");
        assert_eq!(first_lines("\n", 1), "");
    }

    #[test]
    fn output_waits_while_a_minute_turns() {
        let (woke, wakes) = channel();
        let waker: Waker = Arc::new(move || woke.send(()).unwrap());
        let mut script = build("command = 'echo hi'\nevery = '1h'".parse().unwrap()).unwrap();
        let mut poll = |time: &str| {
            let now = format!("2026-12-24T09:{time}Z[UTC]").parse().unwrap();
            let update = script.poll(&mut Poll {
                name: "script.a",
                now: &now,
                clock: 0.0,
                tx: &mut Tx::default(),
                waker: &waker,
            });
            let Wake::At(ms) = update.wake else {
                panic!("nothing moves");
            };
            (update.changed, ms - now.timestamp().as_millisecond())
        };
        poll("29:59.5");
        wakes.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(poll("29:59.5"), (false, 2_500));
        assert_eq!(poll("30:01"), (false, 1_000));
        assert_eq!(poll("30:02"), (true, 60_000));
        assert_eq!(poll("30:03"), (false, 59_000));
    }
}
