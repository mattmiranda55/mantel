//! Fetches things on a thread of its own, so that a slow network never holds up the screen.

use super::OFFSET_MS;
use jiff::Timestamp;
use rune::Waker;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use ureq::Agent;
#[cfg(debug_assertions)]
use ureq::http::{Request, Uri};
#[cfg(debug_assertions)]
use ureq::{SendBody, middleware::MiddlewareNext};

const RETRY: Duration = Duration::from_secs(60);

/// How long to keep something back, because the clock is about to flip and drawing would slow it.
fn hold(now_ms: i64) -> Duration {
    let ms = match now_ms.rem_euclid(60_000) {
        into @ 59_000.. => 60_000 - into + OFFSET_MS,
        into => OFFSET_MS - into,
    };
    Duration::from_millis(ms.max(0).unsigned_abs())
}

/// The latest that a thread fetched. The thread stops when this is dropped.
pub struct Fetch<T> {
    pub value: Option<T>,
    /// Why the last try failed. `value` is still the one from before.
    pub problem: Option<String>,
    name: String,
    news: Receiver<Result<T, String>>,
    _stop: Sender<()>,
}

impl<T: PartialEq + Send + 'static> Fetch<T> {
    /// Runs `fetch` now, then again after `every`, or sooner if it failed. `fetch` can also show a
    /// value before it is done. Nothing arrives while a minute turns.
    pub fn start(
        name: &str,
        waker: &Waker,
        every: Duration,
        mut fetch: impl FnMut(&dyn Fn(T)) -> Result<T, String> + Send + 'static,
    ) -> Self {
        let (send, news) = channel();
        let (stop, stopped) = channel::<()>();
        let waker = waker.clone();
        std::thread::spawn(move || {
            let tell = |what| {
                std::thread::sleep(hold(Timestamp::now().as_millisecond()));
                if send.send(what).is_ok() {
                    waker();
                }
            };
            loop {
                let done = fetch(&|value| tell(Ok(value)));
                let wait = if done.is_ok() { every } else { RETRY };
                tell(done);
                if stopped.recv_timeout(wait) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        });
        Self {
            value: None,
            problem: None,
            name: name.to_owned(),
            news,
            _stop: stop,
        }
    }

    /// Takes in what has arrived. Returns whether it was anything new.
    pub fn listen(&mut self) -> bool {
        let mut changed = false;
        for news in self.news.try_iter() {
            let (value, problem) = match news {
                Ok(value) => (Some(value), None),
                Err(problem) => (None, Some(problem)),
            };
            if value.is_some() && value != self.value {
                self.value = value;
                changed = true;
            }
            if problem != self.problem {
                if let Some(problem) = &problem {
                    eprintln!("mantel: [{}] {problem}", self.name);
                }
                self.problem = problem;
                changed = true;
            }
        }
        changed
    }
}

/// The host in a link, for messages, because the rest can hold a login or a key.
pub fn host(link: &str) -> &str {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let host = rest.split(['/', '?']).next().expect("split gives one part");
    host.rsplit('@').next().expect("rsplit gives one part")
}

pub fn agent() -> Agent {
    let config = Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(300)));
    #[cfg(debug_assertions)]
    let config = match std::env::var("MANTEL_WEB") {
        Ok(server) => config.middleware(
            move |mut request: Request<SendBody>, next: MiddlewareNext| {
                *request.uri_mut() = made_up(&server, request.uri());
                next.handle(request)
            },
        ),
        Err(_) => config,
    };
    config.build().into()
}

/// Points a link at a server with made-up data, such as `scripts/fake-web.py`.
#[cfg(debug_assertions)]
fn made_up(server: &str, link: &Uri) -> Uri {
    let host = link.authority().map_or("", |host| host.as_str());
    let path = link.path_and_query().map_or("/", |path| path.as_str());
    let link = format!("{server}/{host}{path}");
    link.parse()
        .unwrap_or_else(|e| crate::fail(&format!("MANTEL_WEB: {link}: {e}")))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    /// Runs a small web server until the test ends, and returns its link. `answer` gets the first line
    /// and the headers of a request, and returns a status and a text.
    pub fn serve<T: AsRef<str>>(
        mut answer: impl FnMut(&str) -> (u16, T) + Send + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let head: Vec<_> = lines
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect();
                let (status, body) = answer(&head.join("\n"));
                let body = body.as_ref();
                write!(
                    stream,
                    "HTTP/1.1 {status} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        link
    }

    #[test]
    fn hosts_leave_out_anything_private() {
        assert_eq!(host("https://me:pass@x.test/rss?key=1"), "x.test");
        assert_eq!(host("https://x.test?key=1"), "x.test");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn links_can_lead_to_made_up_data() {
        let link = "https://x.test:81/a/b?c=1".parse().unwrap();
        let made_up = made_up("http://127.0.0.1:8099", &link);
        assert_eq!(made_up, "http://127.0.0.1:8099/x.test:81/a/b?c=1");
    }

    #[test]
    fn nothing_arrives_as_a_minute_turns() {
        let ms = |into: i64| hold(1_766_534_400_000 + into).as_millis();
        assert_eq!([ms(0), ms(500), ms(2_000)], [2_000, 1_500, 0]);
        assert_eq!([ms(58_999), ms(59_000), ms(59_900)], [0, 3_000, 2_100]);
    }

    #[test]
    fn a_failure_keeps_the_last_value() {
        let (woke, wakes) = channel();
        let waker: Waker = Arc::new(move || woke.send(()).unwrap());
        let mut fetch = Fetch::start("test", &waker, Duration::ZERO, {
            let mut tries = 0;
            move |early| {
                tries += 1;
                match tries {
                    1 => {
                        early(1);
                        Ok(2)
                    }
                    _ => Err("no network".into()),
                }
            }
        });
        for _ in 0..3 {
            wakes.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert!(fetch.listen());
        assert_eq!(fetch.value, Some(2));
        assert_eq!(fetch.problem.as_deref(), Some("no network"));
        assert!(!fetch.listen());
    }
}
