//! `[images]`: shows the pictures in a folder of an R2 or other S3 bucket, one after another.

mod bucket;

use super::fetch::Fetch;
use super::{Kind, Look, Module, Poll, Update, Wake, every_ms, next_change, problem, settings};
use bucket::Bucket;
use rune::{El, Image, ImageCache, SurfaceFit, el};
use serde::Deserialize;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "images",
    private: &["key_id", "secret_key"],
    build,
};

const LOOK_AGAIN: Duration = Duration::from_secs(3600);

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

/// Width, height and display scale.
type Size = [f32; 3];

struct Picture {
    path: PathBuf,
    size: Size,
    image: Image,
}

struct Images {
    bucket: Option<Bucket>,
    every_ms: i64,
    shape: f32,
    fit: SurfaceFit,
    copies: Option<Fetch<Vec<PathBuf>>>,
    cache: Option<ImageCache>,
    /// What the view last asked for.
    wanted: Cell<Option<Size>>,
    shown: Option<Picture>,
    next: Option<Picture>,
    changes_at: i64,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    let bucket = Bucket::new(&s.link, &s.region, &s.folder, &s.key_id, &s.secret_key)?;
    Ok(Box::new(Images {
        bucket: Some(bucket),
        every_ms: every_ms(&s.every)?,
        shape: ratio(&s.shape).ok_or(format!(
            "shape is {:?}, but has to look like \"16:9\"",
            s.shape
        ))?,
        fit: match s.fit {
            Fit::Crop => SurfaceFit::Fill,
            Fit::Whole => SurfaceFit::Fit,
        },
        copies: None,
        cache: None,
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

/// Brings the copies up to date. The first time, it shows the ones there are before that, or each
/// one as it arrives.
fn copy(bucket: &Bucket, first: bool, show: &dyn Fn(Vec<PathBuf>)) -> Result<Vec<PathBuf>, String> {
    let home = std::env::var("HOME").map_err(|e| format!("HOME: {e}"))?;
    let folder = bucket.copies(&Path::new(&home).join(".cache/mantel/images"));
    let before = bucket::copied(&folder)?;
    let none = before.is_empty();
    if first && !none {
        show(before);
    }
    bucket.copy_to(&folder, || {
        if none && let Ok(copied) = bucket::copied(&folder) {
            show(copied);
        }
    })?;
    bucket::copied(&folder)
}

impl Images {
    fn load(&self, path: PathBuf, size: Size) -> Picture {
        let cache = self.cache.as_ref().expect("the first poll makes the cache");
        let [w, h, scale] = size;
        let image = cache.file_resized(&path, [w, h], scale, self.fit);
        image.warm();
        Picture { path, size, image }
    }

    /// The picture after the one on screen, or none if that is the only one.
    fn following(&self) -> Option<&PathBuf> {
        let shown = self.shown.as_ref().map(|shown| &shown.path);
        let files = self.copies.as_ref()?.value.as_ref()?;
        files
            .iter()
            .find(|path| Some(*path) > shown)
            .or(files.first())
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
            let copies = self
                .copies
                .as_mut()
                .and_then(|copies| copies.value.as_mut());
            copies
                .expect("it came from there")
                .retain(|path| *path != bad);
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

impl Module for Images {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        self.cache
            .get_or_insert_with(|| ImageCache::new(cx.waker.clone()));
        let copies = self.copies.get_or_insert_with(|| {
            let bucket = self.bucket.take().expect("this only starts once");
            let mut first = true;
            Fetch::start(KIND.name, cx.waker, LOOK_AGAIN, move |show| {
                copy(&bucket, std::mem::take(&mut first), show)
            })
        });
        let heard = copies.listen();
        let now_ms = cx.now.timestamp().as_millisecond();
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
        let why = self.copies.as_ref().and_then(|c| c.problem.as_ref());
        match (&self.shown, why) {
            (Some(shown), _) => place.pixels_fit(shown.image.pixels(), self.fit),
            (None, Some(why)) => place.center().child(problem(KIND.name, why, look)),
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
}
