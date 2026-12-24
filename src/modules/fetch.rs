//! Fetches things on a thread of its own, so that a slow network never holds up the screen.

use rune::Waker;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use ureq::Agent;

const RETRY: Duration = Duration::from_secs(60);

/// The latest that a thread fetched. The thread stops when this is dropped.
pub struct Fetch<T> {
    pub value: Option<T>,
    /// Why the last try failed. `value` is still the one from before.
    pub problem: Option<String>,
    name: &'static str,
    news: Receiver<Result<T, String>>,
    _stop: Sender<()>,
}

impl<T: Send + 'static> Fetch<T> {
    /// Runs `fetch` now, then again after `every`, or sooner if it failed. `fetch` can also show a
    /// value before it is done.
    pub fn start(
        name: &'static str,
        waker: &Waker,
        every: Duration,
        mut fetch: impl FnMut(&dyn Fn(T)) -> Result<T, String> + Send + 'static,
    ) -> Self {
        let (send, news) = channel();
        let (stop, stopped) = channel::<()>();
        let waker = waker.clone();
        std::thread::spawn(move || {
            let tell = |what| {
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
            name,
            news,
            _stop: stop,
        }
    }

    /// Takes in what has arrived. Returns whether anything did.
    pub fn listen(&mut self) -> bool {
        let mut heard = false;
        for news in self.news.try_iter() {
            heard = true;
            match news {
                Ok(value) => {
                    self.value = Some(value);
                    self.problem = None;
                }
                Err(problem) => {
                    eprintln!("mantel: [{}] {problem}", self.name);
                    self.problem = Some(problem);
                }
            }
        }
        heard
    }
}

pub fn agent() -> Agent {
    Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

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
