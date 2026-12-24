//! Frame timing during flips, and this process's CPU, memory and the Pi's temperature.

use std::time::Instant;

/// Frame times collected while a flip is on screen.
#[derive(Default)]
pub struct Meter {
    active: bool,
    drawn: Vec<Instant>,
    /// Real on-screen times, on compositors that report them.
    presented: Vec<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flip {
    pub fps: f64,
    pub worst_ms: f64,
}

impl Meter {
    pub fn start_once(&mut self) {
        if !self.active {
            self.active = true;
            self.drawn.clear();
            self.presented.clear();
        }
    }

    pub fn drawn(&mut self, at: Instant) {
        if self.active {
            self.drawn.push(at);
        }
    }

    pub fn presented(&mut self, at: Option<Instant>) {
        if self.active {
            self.presented.extend(at);
        }
    }

    pub fn finish(&mut self) -> Option<Flip> {
        self.active = false;
        summarize(if self.presented.len() > 2 {
            &self.presented
        } else {
            &self.drawn
        })
    }
}

fn summarize(frames: &[Instant]) -> Option<Flip> {
    let gaps: Vec<f64> = frames
        .windows(2)
        .map(|w| w[1].saturating_duration_since(w[0]).as_secs_f64())
        .collect();
    let total: f64 = gaps.iter().sum();
    if total <= 0.0 {
        return None;
    }
    Some(Flip {
        fps: gaps.len() as f64 / total,
        worst_ms: gaps.iter().copied().fold(0.0, f64::max) * 1000.0,
    })
}

#[derive(Clone, Copy, Default)]
pub struct Usage {
    /// Percent of one core.
    pub cpu: Option<f64>,
    pub rss_mb: Option<f64>,
    pub temp_c: Option<f64>,
}

/// Reads usage since the previous call.
#[derive(Default)]
pub struct Sampler {
    last: Option<(Instant, u64)>,
}

impl Sampler {
    pub fn sample(&mut self) -> Usage {
        let read = |path: &str| std::fs::read_to_string(path).ok();
        let now = Instant::now();
        let ticks = read("/proc/self/stat").and_then(|s| cpu_ticks(&s));
        let cpu = ticks.zip(self.last).and_then(|(ticks, (at, before))| {
            let secs = now.duration_since(at).as_secs_f64();
            // Linux reports these in USER_HZ, which is 100 on every platform mantel targets.
            (secs > 0.0).then(|| ticks.saturating_sub(before) as f64 / secs)
        });
        self.last = ticks.map(|t| (now, t));
        Usage {
            cpu,
            rss_mb: read("/proc/self/status")
                .and_then(|s| rss_kb(&s))
                .map(|kb| kb / 1024.0),
            temp_c: temperature(),
        }
    }
}

/// Of the processor, in °C.
pub fn temperature() -> Option<f64> {
    let text = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok()?;
    Some(text.trim().parse::<f64>().ok()? / 1000.0)
}

fn cpu_ticks(stat: &str) -> Option<u64> {
    // The process name can contain spaces and parentheses, so count fields after the last ')'.
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
    Some(fields.next()?.parse::<u64>().ok()? + fields.next()?.parse::<u64>().ok()?)
}

fn rss_kb(status: &str) -> Option<f64> {
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_dropped_frame_shows_up_as_the_worst_gap() {
        let t = Instant::now();
        let frames: Vec<_> = [0, 10, 20, 50]
            .map(|ms| t + Duration::from_millis(ms))
            .to_vec();
        let flip = summarize(&frames).unwrap();
        assert!((flip.fps - 60.0).abs() < 0.01);
        assert!((flip.worst_ms - 30.0).abs() < 0.01);
        assert_eq!(summarize(&frames[..1]), None);
    }

    #[test]
    fn proc_files_parse() {
        let stat = "42 (a (b) c) S 1 2 3 4 5 6 7 8 9 10 150 50 0 0";
        assert_eq!(cpu_ticks(stat), Some(200));
        assert_eq!(rss_kb("Name:\tx\nVmRSS:\t  2048 kB\n"), Some(2048.0));
    }
}
