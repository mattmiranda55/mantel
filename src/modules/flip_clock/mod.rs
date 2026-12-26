//! `[flip-clock]`: a split-flap clock.

mod cards;

use super::{Kind, Look, Module, Poll, Update, Wake, half_day, settings, time_in, time_zone};
use cards::{Digit, Faces, Hinge};
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use rune::{El, TextStyle, row};
use serde::Deserialize;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "flip-clock",
    private: &[],
    build,
};

/// Width of a card over its height.
const SHAPE: f32 = 1.0 / 1.45;

/// How long before the minute turns to put its flip on screen, not yet moving. After a rest, Rune
/// redraws the whole screen for several slow frames, and new digits have to be uploaded.
const WARM_UP_MS: i64 = 500;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    /// 12 or 24.
    hours: u8,
    /// Only shows with 12 hours.
    ampm: bool,
    seconds: bool,
    /// Another time zone than this machine's, like "Europe/Paris".
    timezone: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hours: 12,
            ampm: false,
            seconds: false,
            timezone: None,
        }
    }
}

struct FlipClock {
    format: &'static str,
    ampm: bool,
    zone: Option<TimeZone>,
    /// How often it flips and how long before that to warm up, in milliseconds.
    step: i64,
    lead: i64,
    digits: Vec<Digit>,
    /// AM or PM, if it shows.
    half: Option<&'static str>,
    hinge: Hinge,
    faces: Faces,
    /// When the flip on screen starts moving, which can be up to `WARM_UP_MS` away.
    flip_starts: Option<f64>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    Ok(Box::new(flip_clock(section)?))
}

fn flip_clock(section: Table) -> Result<FlipClock, String> {
    let Settings {
        hours,
        ampm,
        seconds,
        timezone,
    } = settings(section)?;
    let format = match (hours, seconds) {
        (12, false) => "%I%M",
        (12, true) => "%I%M%S",
        (24, false) => "%H%M",
        (24, true) => "%H%M%S",
        _ => return Err(format!("hours is {hours}, but can only be 12 or 24")),
    };
    // A clock that flips every second never rests, so it needs no warm-up.
    let (step, lead) = if seconds {
        (1_000, 0)
    } else {
        (60_000, WARM_UP_MS)
    };
    Ok(FlipClock {
        format,
        ampm: ampm && hours == 12,
        zone: time_zone(timezone.as_deref())?,
        step,
        lead,
        digits: Vec::new(),
        half: None,
        hinge: Hinge::new(),
        faces: Faces::default(),
        flip_starts: None,
    })
}

impl FlipClock {
    /// Shows the time `at`, with a flip from the time before it that starts moving at `starts`.
    fn update_digits(&mut self, at: &ZonedDateTime, starts: f64) -> bool {
        let shown = at.strftime(self.format).to_string();
        if self.digits.iter().map(|d| d.current).eq(shown.chars()) {
            return false;
        }
        if self.digits.is_empty() {
            self.digits = shown
                .chars()
                .map(|current| Digit {
                    current,
                    previous: None,
                })
                .collect();
        } else {
            for (digit, next) in self.digits.iter_mut().zip(shown.chars()) {
                digit.previous = (digit.current != next).then_some(digit.current);
                digit.current = next;
            }
            self.hinge.set(0.0);
            self.flip_starts = Some(starts);
        }
        true
    }
}

impl Module for FlipClock {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        let ahead = time_in(&self.zone, cx.now) + Duration::from_millis(self.lead as u64);
        let ahead_ms = ahead.timestamp().as_millisecond();
        let wait = (self.lead - ahead_ms.rem_euclid(self.step)).max(0);
        let mut changed = self.update_digits(&ahead, cx.clock + wait as f64 / 1000.0);

        if let Some(starts) = self.flip_starts {
            let progress = (cx.clock - starts) / cards::DURATION;
            if progress < 0.0 {
                return Update {
                    changed,
                    wake: Wake::WarmingUp,
                };
            }
            if progress < 1.0 {
                self.hinge.set(progress as f32);
                return Update {
                    changed,
                    wake: Wake::Animating,
                };
            }
            self.flip_starts = None;
            for digit in &mut self.digits {
                digit.previous = None;
            }
            changed = true;
        }

        // Not while it flips, because everything else that changes would slow that.
        let half = self.ampm.then(|| cx.words.half_day(ahead.hour()));
        changed |= half != self.half;
        self.half = half;

        self.faces.poll(cx.name, cx.tx, cx.waker);
        Update {
            changed,
            wake: Wake::At((ahead_ms.div_euclid(self.step) + 1) * self.step - self.lead),
        }
    }

    fn view(&self, look: &Look) -> El {
        let (w, h) = cards::card_size(look.size * SHAPE, look.size, look.scale);
        let pairs = self.digits.chunks(2).enumerate().map(|(p, pair)| {
            let digits = pair.iter().enumerate().map(|(i, digit)| {
                let key = format!("d{p}{i}");
                cards::card(&key, digit, &self.hinge, &self.faces, w, h)
            });
            row().gap(w * 0.08).children(digits)
        });
        let clock = row()
            .gap(w * 0.35)
            .children(pairs)
            .children(self.faces.sheet(look, w, h));
        let Some(half) = self.half else {
            return clock;
        };
        let style = TextStyle::new(h * 0.2, 600.0).family(look.font);
        let half = half_day(half, style, cards::ink(), look.words);
        row().items_end().gap(w * 0.15).child(clock).child(half)
    }

    /// Forgets the time, or it would come back with a flip from an old one.
    fn hide(&mut self) {
        self.digits.clear();
        self.flip_starts = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |section: &str| build(section.parse().unwrap()).err();
        assert_eq!(try_build(""), None);
        assert_eq!(try_build("hours = 24\nseconds = true"), None);
        assert!(try_build("hours = 13").unwrap().contains("13"));
        assert!(try_build("hour = 24").unwrap().contains("hour"));
    }

    #[test]
    fn it_comes_back_without_a_flip() {
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        let mut clock = build(Table::new()).unwrap();
        let mut poll = |hide: bool, time: &str| {
            if hide {
                clock.hide();
            }
            let update = clock.poll(&mut Poll {
                name: "flip-clock",
                now: &format!("2026-12-24T{time}Z[UTC]").parse().unwrap(),
                clock: 0.0,
                tx: &mut rune::Tx::default(),
                waker: &waker,
                words: &crate::words::EN,
            });
            (update.changed, matches!(update.wake, Wake::At(_)))
        };
        assert_eq!(poll(false, "09:10:30"), (true, true));
        assert_eq!(poll(false, "09:10:59.6"), (true, false));
        assert_eq!(poll(true, "09:15:30"), (true, true));
        assert_eq!(poll(false, "09:15:31"), (false, true));
    }

    #[test]
    fn am_becomes_pm_once_the_flip_has_landed() {
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        let mut clock = flip_clock("ampm = true".parse().unwrap()).unwrap();
        let mut half = |time: &str, at: f64| {
            clock.poll(&mut Poll {
                name: "flip-clock",
                now: &format!("2026-12-24T{time}Z[UTC]").parse().unwrap(),
                clock: at,
                tx: &mut rune::Tx::default(),
                waker: &waker,
                words: &crate::words::EN,
            });
            clock.half
        };
        assert_eq!(half("11:59:30", 0.0), Some("AM"));
        assert_eq!(half("11:59:59.6", 29.6), Some("AM"));
        assert_eq!(half("12:00:00.3", 30.3), Some("AM"));
        assert_eq!(half("12:00:00.7", 30.7), Some("PM"));
        let on_24_hours = flip_clock("ampm = true\nhours = 24".parse().unwrap());
        assert!(!on_24_hours.unwrap().ampm);
    }
}
