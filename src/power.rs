//! Turns the monitor off and on, with `wlopm`. That cuts its power and keeps the output, so the window
//! stays where it is.

use rune::Waker;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

pub const PROGRAM: &str = "wlopm";

pub struct Power {
    orders: Sender<bool>,
    results: Receiver<Option<String>>,
    /// Whether the monitor was last told to be on.
    on: Option<bool>,
    /// Why the last order failed.
    pub problem: Option<String>,
}

impl Power {
    /// Runs `program` on a thread of its own, since it can take a while.
    pub fn new(program: &'static str, waker: Waker) -> Self {
        let (orders, ordered) = channel::<bool>();
        let (done, results) = channel();
        std::thread::spawn(move || {
            while let Ok(order) = ordered.recv() {
                let last = ordered.try_iter().last().unwrap_or(order);
                if done.send(switch(program, last).err()).is_err() {
                    return;
                }
                waker();
            }
        });
        Self {
            orders,
            results,
            on: None,
            problem: None,
        }
    }

    pub fn set(&mut self, on: bool) {
        if self.on.replace(on) != Some(on) {
            // The thread only ends with this.
            let _ = self.orders.send(on);
        }
    }

    /// Makes the next `set` run the program in any case. Something else can have switched the monitor.
    pub fn forget(&mut self) {
        self.on = None;
    }

    pub fn is_off(&self) -> bool {
        self.on == Some(false)
    }

    /// Takes in how it went. Returns whether there is a new problem, or one less.
    pub fn listen(&mut self) -> bool {
        let Some(problem) = self.results.try_iter().last() else {
            return false;
        };
        let changed = problem != self.problem;
        if let (true, Some(problem)) = (changed, &problem) {
            eprintln!("mantel: {problem}");
        }
        self.problem = problem;
        changed
    }
}

/// Turns every monitor on or off.
pub fn switch(program: &str, on: bool) -> Result<(), String> {
    let output = Command::new(program)
        .args([if on { "--on" } else { "--off" }, "*"])
        .stdin(Stdio::null())
        .output();
    let output = output.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => missing(program),
        _ => format!("cannot run {program}: {e}"),
    })?;
    // wlopm reports some of its errors only as text.
    let said = String::from_utf8_lossy(&output.stderr);
    if output.status.success() && said.trim().is_empty() {
        return Ok(());
    }
    let side = if on { "on" } else { "off" };
    Err(format!(
        "{program} cannot turn the screen {side}: {}",
        said.trim().lines().last().unwrap_or("it doesn't say why")
    ))
}

fn missing(program: &str) -> String {
    format!("turning the screen off needs {program}: sudo apt install {program}")
}

/// Says so if the program isn't installed.
pub fn check(program: &str) -> Result<(), String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path).any(|folder| folder.join(program).is_file());
    if found { Ok(()) } else { Err(missing(program)) }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn it_runs_the_program_once_for_each_change() {
        let folder = std::env::temp_dir().join(format!("mantel-power-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (program, log) = (folder.join("switch"), folder.join("log"));
        let script = format!("#!/bin/sh\nprintf '%s,' \"$@\" >> '{}'\n", log.display());
        std::fs::write(&program, script).unwrap();
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&program, mode).unwrap();

        let (woke, wakes) = channel();
        let waker: Waker = Arc::new(move || woke.send(()).unwrap());
        let name: &'static str = program.to_str().unwrap().to_owned().leak();
        let mut power = Power::new(name, waker);
        assert!(!power.is_off());
        for on in [false, false, true] {
            power.set(on);
            assert_eq!(power.is_off(), !on);
            if std::fs::read_to_string(&log).is_err() || on {
                wakes.recv_timeout(Duration::from_secs(10)).unwrap();
            }
            assert!(!power.listen());
        }
        let ran = std::fs::read_to_string(&log).unwrap();
        assert_eq!(ran, "--off,*,--on,*,");
        power.forget();
        power.set(true);
        wakes.recv_timeout(Duration::from_secs(10)).unwrap();
        let ran = std::fs::read_to_string(&log).unwrap();
        assert_eq!(ran, "--off,*,--on,*,--on,*,");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn problems_say_what_to_do() {
        let missing = switch("mantel-no-such-program", false).unwrap_err();
        assert!(missing.ends_with("sudo apt install mantel-no-such-program"));
        assert_eq!(check("mantel-no-such-program"), Err(missing));
        assert_eq!(check("sh"), Ok(()));
        let failed = switch("false", true).unwrap_err();
        assert!(failed.contains("cannot turn the screen on"), "{failed}");
        // This one complains about its arguments.
        assert!(switch("ls", false).unwrap_err().starts_with("ls cannot"));
    }

    #[test]
    fn a_problem_is_news_once() {
        let (woke, wakes) = channel();
        let waker: Waker = Arc::new(move || woke.send(()).unwrap());
        let mut power = Power::new("mantel-no-such-program", waker);
        for (on, news) in [(false, true), (true, false)] {
            power.set(on);
            wakes.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(power.listen(), news);
            assert!(power.problem.is_some());
        }
    }
}
