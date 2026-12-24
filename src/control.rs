//! Orders from other programs, such as `mantel page next`, over a socket that only this user can open. An
//! order is one line of text, and so is the reply: `ok` and maybe more after tabs, or what went wrong.

use rune::Waker;
use std::fmt;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// In bytes.
const LONGEST_LINE: u64 = 4_096;

/// How long to wait for the other side to read or write.
const PATIENCE: Duration = Duration::from_secs(2);

/// How long the dashboard can take. It waits while the clock flips.
const LONGEST_WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Names the pages.
    Pages,
    Turn(Turn),
    Screen(Switch),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Turn {
    Next,
    Previous,
    To(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Switch {
    On,
    Off,
    /// As the night says.
    Auto,
}

impl Order {
    pub fn parse(line: &str) -> Result<Self, String> {
        let words: Vec<_> = line.split_whitespace().collect();
        Ok(match words[..] {
            ["page"] => Self::Pages,
            ["page", "next"] => Self::Turn(Turn::Next),
            ["page", "previous"] => Self::Turn(Turn::Previous),
            ["page", name] => Self::Turn(Turn::To(name.into())),
            ["screen", "on"] => Self::Screen(Switch::On),
            ["screen", "off"] => Self::Screen(Switch::Off),
            ["screen", "auto"] => Self::Screen(Switch::Auto),
            _ => return Err(format!("there is no command {:?}", words.join(" "))),
        })
    }
}

/// As `parse` reads it.
impl fmt::Display for Order {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Pages => write!(f, "page"),
            Self::Turn(Turn::Next) => write!(f, "page next"),
            Self::Turn(Turn::Previous) => write!(f, "page previous"),
            Self::Turn(Turn::To(name)) => write!(f, "page {name}"),
            Self::Screen(Switch::On) => write!(f, "screen on"),
            Self::Screen(Switch::Off) => write!(f, "screen off"),
            Self::Screen(Switch::Auto) => write!(f, "screen auto"),
        }
    }
}

/// Lines to print, or why it didn't work.
pub type Reply = Result<Vec<String>, String>;

pub struct Asked {
    pub order: Order,
    reply: Sender<Reply>,
}

impl Asked {
    pub fn answer(self, reply: Reply) {
        // Nobody waits any more if this fails.
        let _ = self.reply.send(reply);
    }
}

fn path() -> Result<PathBuf, String> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    Ok(PathBuf::from(folder).join("mantel.sock"))
}

/// Takes orders from now on, on threads that wake the app.
pub fn listen(waker: Waker) -> Result<Receiver<Asked>, String> {
    let problem = |e| format!("cannot take commands such as `mantel page`: {e}");
    path()
        .and_then(|path| listen_at(&path, waker))
        .map_err(problem)
}

fn listen_at(path: &Path, waker: Waker) -> Result<Receiver<Asked>, String> {
    if UnixStream::connect(path).is_ok() {
        return Err("another mantel already does".into());
    }
    let cannot = |e| format!("cannot make {}: {e}", path.display());
    // A crash leaves the old one behind.
    if std::fs::symlink_metadata(path).is_ok_and(|old| old.file_type().is_socket()) {
        std::fs::remove_file(path).map_err(cannot)?;
    }
    let listener = UnixListener::bind(path).map_err(cannot)?;
    let private = std::fs::Permissions::from_mode(0o600);
    std::fs::set_permissions(path, private).map_err(cannot)?;
    let (orders, asked) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                std::thread::sleep(PATIENCE);
                continue;
            };
            let (orders, waker) = (orders.clone(), waker.clone());
            std::thread::spawn(move || serve(&stream, &orders, &waker));
        }
    });
    Ok(asked)
}

fn serve(mut stream: &UnixStream, orders: &Sender<Asked>, waker: &Waker) {
    let reply = match take(stream).and_then(|order| pass_on(order, orders, waker)) {
        Ok(lines) => [vec!["ok".into()], lines].concat().join("\t"),
        Err(e) => e.replace('\n', " "),
    };
    // The other side can be gone.
    let _ = writeln!(stream, "{reply}");
}

fn take(stream: &UnixStream) -> Result<Order, String> {
    let waits = [
        stream.set_read_timeout(Some(PATIENCE)),
        stream.set_write_timeout(Some(PATIENCE)),
    ];
    waits
        .into_iter()
        .collect::<Result<(), _>>()
        .map_err(|e| e.to_string())?;
    let mut line = String::new();
    let read = BufReader::new(stream.take(LONGEST_LINE)).read_line(&mut line);
    read.map_err(|e| format!("cannot read the order: {e}"))?;
    if line.len() as u64 == LONGEST_LINE {
        return Err("that is too long".into());
    }
    Order::parse(&line)
}

fn pass_on(order: Order, orders: &Sender<Asked>, waker: &Waker) -> Reply {
    let (reply, answer) = channel();
    let stopping = "mantel is stopping";
    orders.send(Asked { order, reply }).map_err(|_| stopping)?;
    waker();
    let busy = |_| "mantel is running, but doesn't answer".to_owned();
    answer.recv_timeout(LONGEST_WAIT).map_err(busy)?
}

/// Gives an order to the mantel that is running.
pub fn send(order: &Order) -> Reply {
    send_to(&path()?, order)
}

fn send_to(path: &Path, order: &Order) -> Reply {
    let mut stream = UnixStream::connect(path).map_err(|e| match e.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
            "mantel is not running. `mantel start` starts it".into()
        }
        _ => format!("cannot reach mantel: {e}"),
    })?;
    let mut reply = String::new();
    stream
        .set_read_timeout(Some(LONGEST_WAIT + PATIENCE))
        .and_then(|()| writeln!(stream, "{order}"))
        .and_then(|()| stream.read_to_string(&mut reply))
        .map_err(|e| format!("mantel doesn't answer: {e}"))?;
    let mut parts = reply.trim_end().split('\t');
    match parts.next() {
        Some("ok") => Ok(parts.map(str::to_owned).collect()),
        Some("") | None => Err("mantel stopped before it answered".into()),
        Some(problem) => Err(problem.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("mantel-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Answers every order with itself.
    fn echo(path: &Path) {
        let asked = listen_at(path, Arc::new(|| {})).unwrap();
        std::thread::spawn(move || {
            for asked in asked {
                let order = asked.order.to_string();
                let refused = matches!(asked.order, Order::Turn(Turn::To(_)));
                asked.answer(if refused {
                    Err(format!("no {order}\nat all"))
                } else {
                    Ok(vec![order, "* more".into()])
                });
            }
        });
    }

    /// Sends anything at all.
    fn raw(path: &Path, text: &[u8]) -> String {
        let mut stream = UnixStream::connect(path).unwrap();
        // The other side stops reading a line that is too long.
        let _ = stream.write_all(text);
        let mut reply = String::new();
        let _ = stream.read_to_string(&mut reply);
        reply
    }

    #[test]
    fn orders_and_replies_get_through() {
        let folder = folder("control");
        let path = folder.join("mantel.sock");
        let not_running = send_to(&path, &Order::Pages).unwrap_err();
        assert!(not_running.contains("not running"), "{not_running}");
        // A crash leaves a socket that nobody listens to.
        drop(UnixListener::bind(&path).unwrap());
        assert_eq!(send_to(&path, &Order::Pages), Err(not_running));
        echo(&path);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(listen_at(&path, Arc::new(|| {})).is_err());

        for order in [
            Order::Pages,
            Order::Turn(Turn::Next),
            Order::Turn(Turn::Previous),
            Order::Screen(Switch::On),
            Order::Screen(Switch::Off),
            Order::Screen(Switch::Auto),
        ] {
            assert_eq!(Order::parse(&order.to_string()), Ok(order.clone()));
            assert_eq!(
                send_to(&path, &order),
                Ok(vec![order.to_string(), "* more".into()])
            );
        }
        let to = Order::Turn(Turn::To("art".into()));
        assert_eq!(send_to(&path, &to), Err("no page art at all".into()));

        // A client that says nothing doesn't hold up the others.
        let quiet = UnixStream::connect(&path).unwrap();
        let started = Instant::now();
        assert_eq!(raw(&path, b"page\n"), "ok\tpage\t* more\n");
        for bad in ["\n", "pages\n", "page a b\n", "\u{0}\n"] {
            assert!(raw(&path, bad.as_bytes()).starts_with("there is no command"));
        }
        assert!(raw(&path, b"\xff\xfe\n").contains("cannot read"));
        assert!(!raw(&path, &[b'x'; 10_000]).starts_with("ok"));
        assert!(started.elapsed() < PATIENCE);
        drop(quiet);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_an_old_socket_is_replaced() {
        let folder = folder("control-file");
        let path = folder.join("mantel.sock");
        std::fs::write(&path, "mine").unwrap();
        assert!(listen_at(&path, Arc::new(|| {})).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
