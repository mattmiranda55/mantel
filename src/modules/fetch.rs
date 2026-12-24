//! Fetches things on a thread of its own, so that a slow network never holds up the screen.

use super::{OFFSET_MS, Update, Wake, calm};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use jiff::{Timestamp, ZonedDateTime};
use percent_encoding::percent_decode_str;
use rune::Waker;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use ureq::Agent;
use ureq::SendBody;
use ureq::http::{HeaderValue, Request, Uri};
use ureq::middleware::MiddlewareNext;

/// How long to wait after a failure, unless it runs more often.
const RETRY: Duration = Duration::from_secs(60);

/// How many times `every` it can fail before what there is counts as old.
const OLD_AFTER: i64 = 5;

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
    /// Since when every try has failed.
    pub failing_since: Option<Timestamp>,
    news: Arc<Mutex<Option<News<T>>>>,
    /// Runs `fetch` again at once. Dropping it stops the thread.
    again: Sender<()>,
}

/// What arrived since the last look. It only holds the newest, because nobody looks at a module that
/// is off the screen.
struct News<T> {
    value: Option<T>,
    problem: Option<String>,
    failing_since: Option<Timestamp>,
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
        let news = Arc::new(Mutex::new(None));
        let (again, asked) = channel::<()>();
        let (name, waker, slot) = (name.to_owned(), waker.clone(), news.clone());
        std::thread::spawn(move || {
            let tell = |value: Option<T>, failure: Option<(String, Timestamp)>| {
                std::thread::sleep(hold(Timestamp::now().as_millisecond()));
                let (problem, failing_since) = failure.unzip();
                let mut slot = slot.lock().expect("nothing panics while it holds this");
                let unseen = slot.take().and_then(|news: News<T>| news.value);
                *slot = Some(News {
                    value: value.or(unseen),
                    problem,
                    failing_since,
                });
                drop(slot);
                waker();
            };
            let mut failure: Option<(String, Timestamp)> = None;
            loop {
                let done = fetch(&|value| tell(Some(value), None));
                let wait = if done.is_ok() {
                    every
                } else {
                    every.min(RETRY)
                };
                let (value, problem) = match done {
                    Ok(value) => (Some(value), None),
                    Err(problem) => (None, Some(problem)),
                };
                let before = failure.take();
                failure = problem.map(|problem| {
                    if before.as_ref().is_none_or(|(before, _)| *before != problem) {
                        eprintln!("mantel: [{name}] {problem}");
                    }
                    (
                        problem,
                        before.map_or_else(Timestamp::now, |(_, since)| since),
                    )
                });
                tell(value, failure.clone());
                if asked.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
                    return;
                }
            }
        });
        Self {
            value: None,
            problem: None,
            failing_since: None,
            news,
            again,
        }
    }

    /// What a module does at each poll if it only shows this. `old` is whether that is too old to trust, which it is
    /// once fetching it has failed for five times `every`.
    pub fn update(&mut self, old: &mut bool, every_ms: i64, now: &ZonedDateTime) -> Update {
        let heard = self.listen();
        let old_at = self
            .failing_since
            .map(|since| calm(since.as_millisecond() + OLD_AFTER * every_ms));
        let is_old = old_at.is_some_and(|at| at <= now.timestamp().as_millisecond());
        let aged = std::mem::replace(old, is_old) != is_old;
        Update {
            changed: heard || aged,
            wake: old_at.filter(|_| !is_old).map_or(Wake::Never, Wake::At),
        }
    }

    /// Runs `fetch` again without waiting for its time.
    pub fn again(&self) {
        // The thread only ends early if it panicked.
        let _ = self.again.send(());
    }

    /// Takes in what has arrived. Returns whether it was anything new.
    pub fn listen(&mut self) -> bool {
        let news = self
            .news
            .lock()
            .expect("nothing panics while it holds this");
        let Some(news) = { news }.take() else {
            return false;
        };
        self.failing_since = news.failing_since;
        let new_value = news.value.is_some() && news.value != self.value;
        if new_value {
            self.value = news.value;
        }
        let changed = new_value || news.problem != self.problem;
        self.problem = news.problem;
        changed
    }
}

/// The host in a link, for messages, because the rest can hold a login or a key.
pub fn host(link: &str) -> &str {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let host = rest.split(['/', '?']).next().expect("split gives one part");
    let host = host.rsplit('@').next().expect("rsplit gives one part");
    match host.rsplit_once(':') {
        // Part of a password that has a slash in it.
        Some((name, port)) if !port.bytes().all(|c| c.is_ascii_digit()) => name,
        _ => host,
    }
}

pub fn text(agent: &Agent, link: &str) -> Result<String, ureq::Error> {
    agent.get(link).call()?.body_mut().read_to_string()
}

pub fn agent() -> Agent {
    let config = Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(300)))
        .middleware(|mut request: Request<SendBody>, next: MiddlewareNext| {
            if let Some(login) = login(request.uri()) {
                request.headers_mut().insert("authorization", login);
            }
            next.handle(request)
        });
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

/// The login in a link, whose name and password can have letters written like "%40".
fn login(link: &Uri) -> Option<HeaderValue> {
    let (login, _) = link.authority()?.as_str().rsplit_once('@')?;
    let login: Vec<_> = percent_decode_str(login).collect();
    let value = format!("Basic {}", BASE64_STANDARD.encode(login));
    let mut value = HeaderValue::from_str(&value).expect("base64 only has plain letters");
    value.set_sensitive(true);
    Some(value)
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
    use std::io::{BufRead, BufReader, Read, Write};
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
                let mut request = BufReader::new(stream.try_clone().unwrap());
                let head: Vec<_> = request
                    .by_ref()
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect();
                // Closing it with something unread could cut off the answer.
                let length = head.iter().find_map(|line| {
                    let (name, length) = line.split_once(": ")?;
                    let is_it = name.eq_ignore_ascii_case("content-length");
                    is_it.then(|| length.parse().unwrap())
                });
                request
                    .read_exact(&mut vec![0; length.unwrap_or(0)])
                    .unwrap();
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
        assert_eq!(host("http://x.test:8123/a"), "x.test:8123");
        assert_eq!(host("https://me:pa/ss@x.test/rss"), "me");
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
        let mut fetch = Fetch::start("test", &waker, Duration::from_millis(20), {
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
        let since = fetch.failing_since.unwrap();
        // Failing again for the same reason is nothing new, but it keeps when that began.
        wakes.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!fetch.listen());
        assert_eq!(fetch.failing_since, Some(since));
    }

    #[test]
    fn a_login_in_a_link_is_sent() {
        let link = serve(|request| {
            let logins = request
                .lines()
                .filter(|line| line.starts_with("authorization"));
            (200, logins.collect::<Vec<_>>().join("\n"))
        });
        let link = link.replace("http://", "http://me:p%40ss@");
        let login = "authorization: Basic bWU6cEBzcw==";
        assert_eq!(text(&agent(), &link).unwrap(), login);
    }

    #[test]
    fn only_the_newest_value_is_kept() {
        let (woke, wakes) = channel();
        let waker: Waker = Arc::new(move || _ = woke.send(()));
        let kept = Arc::new(());
        let values = kept.clone();
        let mut count = 0;
        let mut fetch = Fetch::start("test", &waker, Duration::from_millis(1), move |_| {
            count += 1;
            Ok((count, values.clone()))
        });
        for _ in 0..50 {
            wakes.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        // The thread has one, and up to one more on its way.
        assert!(Arc::strong_count(&kept) <= 4);
        assert!(fetch.listen());
        assert!(fetch.value.as_ref().unwrap().0 >= 50);
    }
}
