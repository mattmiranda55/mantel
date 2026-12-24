//! Runs a command, and stops it together with everything it started.

use std::io::{ErrorKind, Read};
use std::iter::Peekable;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{ChildStdin, Stdio};
use std::str::Chars;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// Runs the command in `$1`. The part in the background kills the whole process group, itself
/// included, when mantel closes its end of the input or dies. macOS can miss a process that is just
/// starting, so it kills twice.
const WRAPPER: &str = r#"
exec 3<&0 </dev/null
{ read -r line; trap '' TERM; kill -s TERM 0; sleep 0.1; kill -s KILL 0; } <&3 >/dev/null 2>&1 &
sh -c "$1" 3<&-
"#;

/// The most bytes to keep of what a command prints.
const KEEP: usize = 8 * 1024;

/// How long to wait for the rest of the output once the command is over.
const REST: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// What it printed.
    Passed(String),
    Failed {
        why: String,
        /// The last line of its error output.
        detail: Option<String>,
    },
}

/// The input of the running command, which keeps it alive.
#[derive(Default)]
struct Leash {
    input: Option<ChildStdin>,
    stopped: bool,
}

pub struct Command {
    command: String,
    timeout: Duration,
    leash: Arc<Mutex<Leash>>,
}

/// Stops the command for good when it is dropped.
pub struct Stop(Arc<Mutex<Leash>>);

impl Drop for Stop {
    fn drop(&mut self) {
        let mut leash = lock(&self.0);
        leash.stopped = true;
        leash.input = None;
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().expect("nothing panics while it holds this")
}

impl Command {
    pub fn new(command: String, timeout: Duration) -> (Self, Stop) {
        let leash = Arc::default();
        let stop = Stop(Arc::clone(&leash));
        let command = Self {
            command,
            timeout,
            leash,
        };
        (command, stop)
    }

    /// Runs it once. Whatever it leaves running in the background is killed when its shell ends.
    pub fn run(&self) -> Outcome {
        let failed = |why: String, detail| Outcome::Failed { why, detail };
        if lock(&self.leash).stopped {
            return failed("stopped".into(), None);
        }
        let home = match std::env::var("HOME") {
            Ok(home) => home,
            Err(e) => return failed(format!("HOME: {e}"), None),
        };
        let child = std::process::Command::new("sh")
            .args(["-c", WRAPPER, "sh", &self.command])
            .current_dir(home)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(e) => return failed(format!("cannot run sh: {e}"), None),
        };

        let input = child.stdin.take().expect("it is piped");
        let mut leash = lock(&self.leash);
        leash.input = (!leash.stopped).then_some(input);
        drop(leash);

        let (reading, read) = channel();
        let out = child.stdout.take().expect("it is piped");
        let out = collect(out, keep_start, reading.clone());
        let err = child.stderr.take().expect("it is piped");
        let err = collect(err, keep_end, reading);
        let (ending, ended) = channel();
        std::thread::spawn(move || {
            let status = child.wait().expect("nothing else waits for it");
            // Nobody listens any more after the timeout.
            let _ = ending.send(status);
        });

        let status = ended.recv_timeout(self.timeout);
        lock(&self.leash).input = None;
        // A program that left the process group can hold the output open for as long as it likes.
        let _ = read.recv_timeout(REST);

        let Ok(status) = status else {
            return failed(
                format!("took longer than {:?} and was stopped", self.timeout),
                None,
            );
        };
        if status.success() {
            return Outcome::Passed(clean(&lock(&out)));
        }
        let why = match (status.code(), status.signal()) {
            (Some(code), _) => format!("exit code {code}"),
            (None, Some(signal)) => format!("killed by signal {signal}"),
            (None, None) => unreachable!("a process ends with a code or a signal"),
        };
        failed(why, last_line(&clean(&lock(&err))))
    }
}

type Keep = fn(&mut Vec<u8>, &[u8]);

fn keep_start(kept: &mut Vec<u8>, new: &[u8]) {
    let room = KEEP - kept.len();
    kept.extend(&new[..new.len().min(room)]);
}

fn keep_end(kept: &mut Vec<u8>, new: &[u8]) {
    kept.extend(new);
    kept.drain(..kept.len().saturating_sub(KEEP));
}

/// Reads all there is on a thread of its own, so that the command never waits for room, and drops
/// `reading` at the end.
fn collect(
    mut from: impl Read + Send + 'static,
    keep: Keep,
    reading: Sender<()>,
) -> Arc<Mutex<Vec<u8>>> {
    let kept = Arc::<Mutex<Vec<u8>>>::default();
    let keeping = Arc::clone(&kept);
    std::thread::spawn(move || {
        let _reading = reading;
        let mut buffer = [0; 16 * 1024];
        loop {
            match from.read(&mut buffer) {
                Ok(0) => return,
                Ok(count) => keep(&mut lock(&keeping), &buffer[..count]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    });
    kept
}

fn last_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).rfind(|line| !line.is_empty());
    line.map(String::from)
}

/// Removes color codes and other control characters. As in a terminal, a carriage return goes back
/// to the start of the line, which is how progress bars work.
fn clean(output: &[u8]) -> String {
    let text = String::from_utf8_lossy(output);
    let mut chars = text.chars().peekable();
    let mut clean = String::new();
    let mut returned = false;
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => skip_escape(&mut chars),
            '\u{9b}' => skip_codes(&mut chars),
            '\r' => returned = true,
            '\n' => {
                returned = false;
                clean.push('\n');
            }
            c if c.is_control() && c != '\t' => {}
            c => {
                if std::mem::take(&mut returned) {
                    clean.truncate(clean.rfind('\n').map_or(0, |at| at + 1));
                }
                clean.push(if c == '\t' { ' ' } else { c });
            }
        }
    }
    clean
}

fn skip_escape(chars: &mut Peekable<Chars>) {
    match chars.next() {
        Some('[') => skip_codes(chars),
        // Window titles and links, which go on until a bell or an ESC \.
        Some(']' | 'P' | 'X' | '^' | '_') => {
            while let Some(c) = chars.next_if(|c| *c != '\n') {
                match c {
                    '\u{7}' | '\u{9c}' => return,
                    '\u{1b}' => {
                        chars.next_if_eq(&'\\');
                        return;
                    }
                    _ => {}
                }
            }
        }
        Some(' '..='/') => {
            while chars.next_if(|c| (' '..='/').contains(c)).is_some() {}
            chars.next_if(|c| ('0'..='~').contains(c));
        }
        _ => {}
    }
}

fn skip_codes(chars: &mut Peekable<Chars>) {
    while chars.next_if(|c| (' '..='?').contains(c)).is_some() {}
    chars.next_if(|c| ('@'..='~').contains(c));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Instant;

    const LONG: Duration = Duration::from_secs(60);

    fn run(command: &str) -> Outcome {
        Command::new(command.into(), LONG).0.run()
    }

    fn passed(text: &str) -> Outcome {
        Outcome::Passed(text.into())
    }

    fn failed(why: &str, detail: Option<&str>) -> Outcome {
        Outcome::Failed {
            why: why.into(),
            detail: detail.map(String::from),
        }
    }

    /// A file for a command to write the number of a process to.
    fn pid_file(test: &str) -> PathBuf {
        let name = format!("mantel-script-{test}-{}", std::process::id());
        std::env::temp_dir().join(name)
    }

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn read_pid(file: &PathBuf) -> String {
        let mut pid = String::new();
        wait_for("the command never started", || {
            pid = std::fs::read_to_string(file).unwrap_or_default();
            pid.ends_with('\n')
        });
        std::fs::remove_file(file).unwrap();
        pid.trim().into()
    }

    fn state(pid: &str) -> String {
        let ps = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .output()
            .unwrap();
        String::from_utf8(ps.stdout).unwrap().trim().into()
    }

    fn wait_until_dead(pid: &str) {
        wait_for("it is still running", || {
            let state = state(pid);
            state.is_empty() || state.starts_with('Z')
        });
    }

    #[test]
    fn output_and_failures_are_told_apart() {
        assert_eq!(run("printf 'a\\nb' | tr a-z A-Z"), passed("A\nB"));
        assert_eq!(run("true"), passed(""));
        let home = std::env::var("HOME").unwrap();
        assert_eq!(run("echo ~"), passed(&format!("{home}\n")));
        assert_eq!(
            run("echo shown; echo first >&2; echo ' last ' >&2; echo >&2; exit 3"),
            failed("exit code 3", Some("last"))
        );
        assert_eq!(run("exit 4"), failed("exit code 4", None));
    }

    #[test]
    fn a_command_gets_no_input() {
        assert_eq!(run("cat; echo done"), passed("done\n"));
    }

    #[test]
    fn a_timeout_kills_what_the_command_started() {
        let file = pid_file("timeout");
        let command = format!("(sleep 1000 & echo $! > '{}'; wait)", file.display());
        let timeout = Duration::from_secs(5);
        let (command, _stop) = Command::new(command, timeout);
        assert_eq!(
            command.run(),
            failed("took longer than 5s and was stopped", None)
        );
        wait_until_dead(&read_pid(&file));
    }

    #[test]
    fn dropping_it_kills_a_running_command() {
        let file = pid_file("drop");
        let command = format!("sleep 1000 & echo $! > '{}'; wait", file.display());
        let (command, stop) = Command::new(command, LONG);
        let running = std::thread::spawn(move || {
            command.run();
            command.run()
        });
        let pid = read_pid(&file);
        drop(stop);
        wait_until_dead(&pid);
        let start = Instant::now();
        let again = running.join().unwrap();
        assert!(start.elapsed() < LONG / 2);
        assert_eq!(again, failed("stopped", None));
        assert!(!file.exists());
    }

    #[test]
    fn a_finished_command_leaves_nothing_behind() {
        let start = Instant::now();
        let Outcome::Passed(pids) = run("sleep 1000 & echo $! $PPID") else {
            panic!("it failed");
        };
        assert!(start.elapsed() < LONG / 2);
        let (left, shell) = pids.trim().split_once(' ').unwrap();
        wait_until_dead(left);
        wait_for("the shell is a zombie", || state(shell).is_empty());
    }

    #[test]
    fn endless_output_is_cut_and_never_blocks() {
        let Outcome::Passed(text) = run("head -c 3000000 /dev/zero | tr '\\0' x") else {
            panic!("it failed");
        };
        assert_eq!(text.len(), KEEP);
        assert_eq!(
            run("head -c 3000000 /dev/zero | tr '\\0' x >&2; echo; echo end >&2; exit 1"),
            failed("exit code 1", Some(&format!("{}end", "x".repeat(KEEP - 4))))
        );
        let (forever, _stop) = Command::new("yes".into(), Duration::from_secs(1));
        assert_eq!(
            forever.run(),
            failed("took longer than 1s and was stopped", None)
        );
    }

    #[test]
    fn control_characters_are_removed() {
        let clean = |text: &str| super::clean(text.as_bytes());
        assert_eq!(clean("\u{1b}[1;31mred\u{1b}[0m\u{1b}(B ok"), "red ok");
        assert_eq!(clean("\u{1b}]0;title\u{7}a\u{1b}]8;;x\u{1b}\\b"), "ab");
        assert_eq!(clean("a\u{0}\u{8}\u{7f}\u{85}b\tc"), "ab c");
        assert_eq!(clean("10%\r50%\r100%\r\nnext\r"), "100%\nnext");
        assert_eq!(clean("\u{1b}[31"), "");
        assert_eq!(clean("a\u{1b}"), "a");
        assert_eq!(super::clean(b"21\xb0C \xff"), "21\u{fffd}C \u{fffd}");
        assert_eq!(run("printf '\\377\\033[32mup'"), passed("\u{fffd}up"));
    }
}
