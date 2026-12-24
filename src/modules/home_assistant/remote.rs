//! Keeps something from Home Assistant up to date, and switches it when it is tapped.

use crate::modules::fetch::Fetch;
use crate::modules::{Poll, Update, Wake, calm};
use jiff::{SignedDuration, Timestamp};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// What is shown is old once fetching it has failed for this many times `every`.
const OLD_AFTER: i64 = 5;

/// When to look again after a tap, because some things say a moment later that they are on.
const SETTLE: Duration = Duration::from_secs(2);

/// A failure that starts later after a tap is not from the tap.
const TAP_FAILS_WITHIN: SignedDuration = SignedDuration::from_secs(30);

pub trait Source: Send + 'static {
    type Seen: PartialEq + Send + 'static;

    /// Logs what is wrong but doesn't stop it with the `name` of the section.
    fn fetch(&mut self, name: &str) -> Result<Self::Seen, String>;

    /// Does what a tap on that part asks for.
    fn tap(&self, part: usize) -> Result<(), String>;
}

pub struct Remote<S: Source> {
    /// Goes to its thread at the first poll, with the parts that are tapped.
    source: Option<(S, Receiver<usize>)>,
    fetch: Option<Fetch<S::Seen>>,
    tell: Sender<usize>,
    every_ms: i64,
    tapped_at: Option<Timestamp>,
    /// Whether what it shows is too old to trust.
    pub old: bool,
}

impl<S: Source> Remote<S> {
    pub fn new(source: S, every_ms: i64) -> Self {
        let (tell, taps) = channel();
        Self {
            source: Some((source, taps)),
            fetch: None,
            tell,
            every_ms,
            tapped_at: None,
            old: false,
        }
    }

    pub fn poll(&mut self, cx: &Poll) -> Update {
        let fetch = self.fetch.get_or_insert_with(|| {
            let (mut source, taps) = self.source.take().expect("this only starts once");
            let every = Duration::from_millis(self.every_ms as u64);
            let name = cx.name.to_owned();
            Fetch::start(cx.name, cx.waker, every, move |show| {
                look(&mut source, &taps, &name, show)
            })
        });
        let mut changed = fetch.listen();
        let old_at = fetch
            .failing_since
            .map(|since| calm(since.as_millisecond() + OLD_AFTER * self.every_ms));
        let old = old_at.is_some_and(|at| at <= cx.now.timestamp().as_millisecond());
        changed |= std::mem::replace(&mut self.old, old) != old;
        Update {
            changed,
            wake: old_at.filter(|_| !old).map_or(Wake::Never, Wake::At),
        }
    }

    pub fn seen(&self) -> Option<&S::Seen> {
        self.fetch.as_ref()?.value.as_ref()
    }

    /// Why there is nothing to show, or why a tap did nothing.
    pub fn problem(&self) -> Option<&String> {
        let fetch = self.fetch.as_ref()?;
        let failing_since = fetch.failing_since?;
        let by_tap = |at| failing_since < at + TAP_FAILS_WITHIN;
        let shows = fetch.value.is_none() || self.tapped_at.is_some_and(by_tap);
        fetch.problem.as_ref().filter(|_| shows)
    }

    pub fn tap(&mut self, part: usize) -> bool {
        let Some(fetch) = &self.fetch else {
            return false;
        };
        self.tapped_at = Some(Timestamp::now());
        // The thread only ends early if it panicked.
        let _ = self.tell.send(part);
        fetch.again();
        true
    }
}

fn look<S: Source>(
    source: &mut S,
    taps: &Receiver<usize>,
    name: &str,
    show: &dyn Fn(S::Seen),
) -> Result<S::Seen, String> {
    let mut tapped = taps.try_recv().ok();
    while let Some(part) = tapped {
        if let Err(e) = source.tap(part) {
            // Nobody wants the others to be switched later, when it works again.
            while taps.try_recv().is_ok() {}
            return Err(e);
        }
        show(source.fetch(name)?);
        tapped = taps.recv_timeout(SETTLE).ok();
    }
    source.fetch(name)
}
