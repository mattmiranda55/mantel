//! `[images]`: shows the pictures in a folder of an R2 or other S3 bucket, one after another.

mod bucket;

use super::{Kind, Look, Module, Poll, Update, Wake, settings};
use bucket::Bucket;
use jiff::SignedDuration;
use rune::{Color, El, Image, ImageCache, SurfaceFit, TextStyle, Waker, el, text};
use serde::Deserialize;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "images",
    private: &["key_id", "secret_key"],
    build,
};

const LOOK_AGAIN: Duration = Duration::from_secs(3600);
const RETRY: Duration = Duration::from_secs(60);

/// Pictures change this long after a round time, so that they stay clear of the clock's flip.
const OFFSET_MS: i64 = 2_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// The bucket's S3 API link, which ends in its name.
    link: String,
    key_id: String,
    secret_key: String,
    #[serde(default)]
    folder: String,
    /// R2 calls its only region "auto".
    #[serde(default = "auto")]
    region: String,
    #[serde(default = "half_minute")]
    every: String,
    /// Width to height, like "16:9".
    #[serde(default = "wide")]
    shape: String,
    #[serde(default)]
    fit: Fit,
}

fn auto() -> String {
    "auto".into()
}

fn half_minute() -> String {
    "30s".into()
}

fn wide() -> String {
    "16:9".into()
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Fit {
    /// Fills the shape and crops what is left over.
    #[default]
    Crop,
    /// Shows the whole picture.
    Whole,
}

/// What the thread that copies pictures reports.
enum News {
    Files(Vec<PathBuf>),
    Problem(String),
}

/// Width, height and display scale.
type Size = [f32; 3];

struct Picture {
    path: PathBuf,
    size: Size,
    image: Image,
}

struct Images {
    bucket: Arc<Bucket>,
    every_ms: i64,
    shape: f32,
    fit: SurfaceFit,
    /// The thread stops when this is dropped.
    copying: Option<(Receiver<News>, Sender<()>)>,
    cache: Option<ImageCache>,
    files: Vec<PathBuf>,
    problem: Option<String>,
    /// What the view last asked for.
    wanted: Cell<Option<Size>>,
    shown: Option<Picture>,
    next: Option<Picture>,
    changes_at: i64,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let every: SignedDuration = s.every.parse().map_err(|_| {
        format!(
            "every is {:?}, but has to look like \"30s\" or \"10m\"",
            s.every
        )
    })?;
    if every < SignedDuration::from_secs(1) {
        return Err(format!(
            "every is {:?}, but can't be under a second",
            s.every
        ));
    }
    let bucket = Bucket::new(&s.link, &s.region, &s.folder, &s.key_id, &s.secret_key)?;
    Ok(Box::new(Images {
        bucket: Arc::new(bucket),
        every_ms: every.as_millis() as i64,
        shape: ratio(&s.shape).ok_or(format!(
            "shape is {:?}, but has to look like \"16:9\"",
            s.shape
        ))?,
        fit: match s.fit {
            Fit::Crop => SurfaceFit::Fill,
            Fit::Whole => SurfaceFit::Fit,
        },
        copying: None,
        cache: None,
        files: Vec::new(),
        problem: None,
        wanted: Cell::new(None),
        shown: None,
        next: None,
        changes_at: 0,
    }))
}

fn ratio(shape: &str) -> Option<f32> {
    let (w, h) = shape.split_once(':')?;
    let ratio = w.trim().parse::<f32>().ok()? / h.trim().parse::<f32>().ok()?;
    (ratio.is_finite() && ratio > 0.0).then_some(ratio)
}

/// Keeps the copies up to date until `stop` closes, and shows the ones from last time first.
fn copy(bucket: &Bucket, news: &Sender<News>, stop: &Receiver<()>, waker: &Waker) {
    let tell = |what: Result<Vec<PathBuf>, String>| {
        let what = what.map_or_else(News::Problem, News::Files);
        if news.send(what).is_ok() {
            waker();
        }
    };
    let folder = match std::env::var("HOME") {
        Ok(home) => bucket.copies(&Path::new(&home).join(".cache/mantel/images")),
        Err(e) => return tell(Err(format!("HOME: {e}"))),
    };
    let before = bucket::copied(&folder);
    let first_time = before.as_ref().is_ok_and(Vec::is_empty);
    if !first_time {
        tell(before);
    }
    loop {
        let done = bucket.copy_to(&folder, || {
            if first_time {
                tell(bucket::copied(&folder));
            }
        });
        let wait = if done.is_ok() { LOOK_AGAIN } else { RETRY };
        tell(done.and_then(|()| bucket::copied(&folder)));
        if stop.recv_timeout(wait) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
}

impl Images {
    fn load(&self, path: PathBuf, size: Size) -> Picture {
        let cache = self.cache.as_ref().expect("the first poll makes the cache");
        let [w, h, scale] = size;
        let image = cache.file_resized(&path, [w, h], scale, self.fit);
        image.warm();
        Picture { path, size, image }
    }

    fn hear(&mut self) -> bool {
        let (news, _) = self.copying.as_ref().expect("the first poll starts it");
        let mut changed = false;
        for news in news.try_iter() {
            changed = true;
            match news {
                News::Files(files) => {
                    self.files = files;
                    self.problem = None;
                }
                News::Problem(problem) => {
                    eprintln!("mantel: [images] {problem}");
                    self.problem = Some(problem);
                }
            }
        }
        changed
    }

    /// The picture after the one on screen, or none if that is the only one.
    fn following(&self) -> Option<&PathBuf> {
        let shown = self.shown.as_ref().map(|shown| &shown.path);
        self.files
            .iter()
            .find(|path| Some(*path) > shown)
            .or(self.files.first())
            .filter(|path| Some(*path) != shown)
    }

    /// Changes the picture when it is time and the next one is ready.
    fn step(&mut self, now_ms: i64) -> bool {
        let Some(size) = self.wanted.get() else {
            return false;
        };
        let resized = self.shown.as_ref().is_some_and(|shown| shown.size != size);
        if self.next.as_ref().is_some_and(|next| next.size != size) {
            self.next = None;
        }
        if self.next.is_none() {
            let path = if resized {
                self.shown.as_ref().map(|shown| shown.path.clone())
            } else {
                self.following().cloned()
            };
            self.next = path.map(|path| self.load(path, size));
        }
        let Some(next) = &self.next else {
            return false;
        };
        if let Some(e) = next.image.error() {
            eprintln!("mantel: [images] cannot show {}: {e}", next.path.display());
            let bad = next.path.clone();
            self.files.retain(|path| *path != bad);
            self.next = None;
            return false;
        }
        let due = self.shown.is_none() || resized || now_ms >= self.changes_at;
        if !due || !next.image.is_ready() {
            return false;
        }
        self.shown = self.next.take();
        self.changes_at = next_change(now_ms, self.every_ms);
        self.next = self.following().cloned().map(|path| self.load(path, size));
        true
    }
}

fn next_change(now_ms: i64, every_ms: i64) -> i64 {
    ((now_ms - OFFSET_MS).div_euclid(every_ms) + 1) * every_ms + OFFSET_MS
}

impl Module for Images {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        if self.copying.is_none() {
            self.cache = Some(ImageCache::new(cx.waker.clone()));
            let (send_news, news) = channel();
            let (stop, stopped) = channel();
            let (bucket, waker) = (self.bucket.clone(), cx.waker.clone());
            std::thread::spawn(move || copy(&bucket, &send_news, &stopped, &waker));
            self.copying = Some((news, stop));
        }
        let now_ms = cx.now.timestamp().as_millisecond();
        let heard = self.hear();
        let stepped = self.step(now_ms);
        Update {
            changed: heard || stepped,
            // A picture that is late, or a new list, wakes the app itself.
            wake: Wake::At(if self.changes_at > now_ms {
                self.changes_at
            } else {
                now_ms + 60_000
            }),
        }
    }

    fn view(&self, look: &Look) -> El {
        let (w, h) = (look.size * self.shape, look.size);
        self.wanted.set(Some([w, h, look.scale]));
        let place = el().size(w, h);
        match (&self.shown, &self.problem) {
            (Some(shown), _) => place.pixels_fit(shown.image.pixels(), self.fit),
            (None, Some(problem)) => place.center().child(
                text(format!("[images] {problem}"))
                    .wrap()
                    .max_w(w)
                    .font(TextStyle::new((h * 0.05).max(13.0), 500.0))
                    .color(Color::WHITE.alpha(0.6)),
            ),
            (None, None) => place,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "link = 'https://x.test/b'\nkey_id = 'k'\nsecret_key = 's'\n";

    #[test]
    fn bad_settings_are_refused() {
        let try_build = |more: &str| build(format!("{GOOD}{more}").parse().unwrap()).err();
        assert_eq!(try_build(""), None);
        assert_eq!(
            try_build("every = '1h'\nshape = '4:3'\nfit = 'whole'"),
            None
        );
        assert!(try_build("every = 'often'").unwrap().contains("often"));
        assert!(
            try_build("every = '0s'")
                .unwrap()
                .contains("under a second")
        );
        for shape in ["wide", "16", "0:9", "4:0"] {
            let error = try_build(&format!("shape = '{shape}'"));
            assert!(error.unwrap().contains("shape"));
        }
        assert!(
            build("link = 'x'".parse().unwrap())
                .err()
                .unwrap()
                .contains("key_id")
        );
    }

    #[test]
    fn pictures_never_change_as_a_minute_turns() {
        for every_ms in [10_000, 30_000, 60_000, 3_600_000] {
            let at = next_change(1_766_534_400_000, every_ms);
            assert_eq!(at, 1_766_534_400_000 + OFFSET_MS);
            assert_eq!(next_change(at, every_ms), at + every_ms);
        }
    }
}
