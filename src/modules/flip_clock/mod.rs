//! `[flip-clock]`: a split-flap clock.

mod cards;

use super::{Kind, Look, Module, Poll, Update, Wake, settings};
use cards::{Digit, Faces, Hinge};
use jiff::ZonedDateTime;
use rune::{El, row};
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
    seconds: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hours: 12,
            seconds: false,
        }
    }
}

struct FlipClock {
    format: &'static str,
    /// How often it flips and how long before that to warm up, in milliseconds.
    step: i64,
    lead: i64,
    digits: Vec<Digit>,
    hinge: Hinge,
    faces: Faces,
    /// When the flip on screen starts moving, which can be up to `WARM_UP_MS` away.
    flip_starts: Option<f64>,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let Settings { hours, seconds } = settings(section)?;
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
    Ok(Box::new(FlipClock {
        format,
        step,
        lead,
        digits: Vec::new(),
        hinge: Hinge::new(),
        faces: Faces::default(),
        flip_starts: None,
    }))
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
        let ahead = cx.now + Duration::from_millis(self.lead as u64);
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

        self.faces.poll(cx.tx, cx.waker);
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
        row()
            .gap(w * 0.35)
            .children(pairs)
            .children(self.faces.sheet(w, h, look.scale, look.font))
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
}
