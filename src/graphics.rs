//! Gets the graphics ready without leaving the screen black.
//!
//! The first time that the Pi's driver meets Rune's shaders it compiles them, which takes minutes. It keeps
//! the result until the driver or Rune changes. Rune can draw without the graphics chip meanwhile, but only in
//! a window that is not transparent, and that is slower later on. So mantel starts itself again: once to draw
//! like that while the driver works, and once more when it is done.

use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use jiff::ZonedDateTime;

/// How far along a start is, for the program that it starts in its place.
const STAGE: &str = "MANTEL_GRAPHICS";
const PREPARING: &str = "preparing";
const READY: &str = "ready";

/// The driver's settings. Without this one it compiles a big shader seven more times to save a little
/// memory traffic, which for Rune's gives the same code. What it keeps only counts for the same settings.
const DRIVER: (&str, &str) = ("V3D_DEBUG", "opt_compile_time");

/// With everything compiled, the graphics take about a second.
const PATIENCE: Duration = Duration::from_secs(5);
/// Rune compiles its smaller shaders after it has started to draw with the graphics chip.
const REST: Duration = Duration::from_secs(60);
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// Something else is wrong if it takes longer.
const GIVE_UP: Duration = Duration::from_secs(30 * 60);

/// Call this first. Returns if the window has to be one that Rune can draw without the graphics chip.
pub fn prepare() -> bool {
    if !cfg!(target_os = "linux") || rune::is_headless() {
        return false;
    }
    if std::env::var_os(DRIVER.0).is_none() {
        again(DRIVER);
    }
    let stage = std::env::var(STAGE).unwrap_or_default();
    let preparing = stage == PREPARING;
    if stage != READY {
        std::thread::spawn(move || if preparing { finish() } else { watch() });
    }
    preparing
}

/// Runs this program again in its own place, with the same process number.
fn again((name, value): (&str, &str)) {
    let exe = std::env::current_exe().unwrap_or_else(|_| "mantel".into());
    let args = std::env::args_os().skip(1);
    let e = Command::new(exe).args(args).env(name, value).exec();
    eprintln!("mantel: cannot start again to prepare the graphics: {e}");
}

fn reached(name: &str) -> Option<Instant> {
    let marks = rune::marks::marks();
    marks.iter().find(|(mark, _)| *mark == name).map(|m| m.1)
}

fn wait_for(done: impl Fn() -> Option<bool>) -> bool {
    let started = Instant::now();
    while started.elapsed() < GIVE_UP {
        if let Some(done) = done() {
            return done;
        }
        std::thread::sleep(LOOK_EVERY);
    }
    false
}

fn watch() {
    let is_slow = || match (reached("gpu.begin"), reached("renderer.ready")) {
        (_, Some(_)) => Some(false),
        (Some(begun), None) if begun.elapsed() > PATIENCE => Some(true),
        _ => None,
    };
    if wait_for(is_slow) {
        eprintln!(
            "mantel: preparing the graphics, which takes a few minutes the first time. It moves less smoothly until then"
        );
        again((STAGE, PREPARING));
    }
}

fn finish() {
    let is_done = || {
        let rested = reached("gpu.window.handed").is_some_and(|at| at.elapsed() > REST);
        (rested && is_calm(&ZonedDateTime::now())).then_some(true)
    };
    if wait_for(is_done) {
        eprintln!("mantel: the graphics are ready");
        again((STAGE, READY));
    }
}

/// Starting again takes a moment, which has to be over before the clock flips.
fn is_calm(now: &ZonedDateTime) -> bool {
    (3..50).contains(&now.second())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_again_clear_of_a_flip() {
        let at = |second| {
            jiff::civil::date(2026, 1, 1)
                .at(9, 59, second, 0)
                .in_tz("UTC")
                .unwrap()
        };
        assert!([3, 30, 49].map(at).iter().all(is_calm));
        assert!(![0, 2, 50, 59].map(at).iter().any(is_calm));
    }
}
