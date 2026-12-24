//! `[images]`: shows the pictures in a folder of this machine, or of an R2 or other S3 bucket, one
//! after another.

mod bucket;
mod folder;

use super::fetch::Fetch;
use super::{
    Kind, Look, Module, Poll, Update, Wake, every_ms, half_minute, next_change, problem, settings,
};
use bucket::Bucket;
use folder::{Folder, Found};
use rune::{El, Image, ImageCache, SurfaceFit, el};
use serde::Deserialize;
use std::cell::Cell;
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;
use toml::Table;

pub const KIND: Kind = Kind {
    name: "images",
    private: &["folder", "key_id", "secret_key"],
    build,
};

/// How often to look for new pictures.
const BUCKET_EVERY: Duration = Duration::from_secs(3600);
const FOLDER_EVERY: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// The bucket's S3 API link, which ends in its name. Without it, `folder` is on this machine.
    link: Option<String>,
    key_id: Option<String>,
    secret_key: Option<String>,
    region: Option<String>,
    folder: Option<String>,
    #[serde(default = "half_minute")]
    every: String,
    /// Width to height, like "16:9".
    #[serde(default = "wide")]
    shape: String,
    #[serde(default)]
    fit: Fit,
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

enum Source {
    Bucket(Box<Bucket>),
    Folder(Folder),
}

struct Picture {
    file: Found,
    size: Size,
    image: Image,
}

struct Images {
    source: Option<Source>,
    every_ms: i64,
    shape: f32,
    fit: SurfaceFit,
    files: Option<Fetch<Vec<Found>>>,
    /// The files in the list that can't be shown, which are only tried again once they are edited.
    bad: HashSet<Found>,
    cache: Option<ImageCache>,
    /// What the view last asked for.
    wanted: Cell<Option<Size>>,
    shown: Option<Picture>,
    next: Option<Picture>,
    changes_at: i64,
}

fn build(section: Table) -> Result<Box<dyn Module>, String> {
    let s: Settings = settings(section)?;
    Ok(Box::new(Images {
        source: Some(source(&s)?),
        every_ms: every_ms(&s.every)?,
        shape: ratio(&s.shape).ok_or(format!(
            "shape is {:?}, but has to look like \"16:9\"",
            s.shape
        ))?,
        fit: match s.fit {
            Fit::Crop => SurfaceFit::Fill,
            Fit::Whole => SurfaceFit::Fit,
        },
        files: None,
        bad: HashSet::new(),
        cache: None,
        wanted: Cell::new(None),
        shown: None,
        next: None,
        changes_at: 0,
    }))
}

fn source(s: &Settings) -> Result<Source, String> {
    let Some(link) = &s.link else {
        for (key, value) in [
            ("key_id", &s.key_id),
            ("secret_key", &s.secret_key),
            ("region", &s.region),
        ] {
            if value.is_some() {
                return Err(format!(
                    "{key} is for a bucket, which also needs link. \
                     Set link, or remove {key} to show a folder on this machine"
                ));
            }
        }
        let folder = s.folder.as_ref().ok_or(
            "folder is missing. Set it to a folder of pictures, like \"~/Pictures\", \
             or set link to show a bucket",
        )?;
        return Folder::new(folder).map(Source::Folder);
    };
    let (Some(key_id), Some(secret_key)) = (&s.key_id, &s.secret_key) else {
        return Err(
            "link needs the bucket's key. Set both key_id and secret_key, \
             or remove link to show a folder on this machine"
                .into(),
        );
    };
    // R2 calls its only region "auto".
    let region = s.region.as_deref().unwrap_or("auto");
    let folder = s.folder.as_deref().unwrap_or("");
    Bucket::new(link, region, folder, key_id, secret_key)
        .map(|bucket| Source::Bucket(Box::new(bucket)))
}

/// Reads a shape like "16:9" as its width for a height of 1.
pub fn ratio(shape: &str) -> Option<f32> {
    let (w, h) = shape.split_once(':')?;
    let ratio = w.trim().parse::<f32>().ok()? / h.trim().parse::<f32>().ok()?;
    (ratio.is_finite() && ratio > 0.0).then_some(ratio)
}

/// Brings the copies up to date. The first time, it shows the ones there are before that, or each
/// one as it arrives.
fn copy(bucket: &Bucket, first: bool, show: &dyn Fn(Vec<Found>)) -> Result<Vec<Found>, String> {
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

/// Lists the pictures there are now. `had` is whether the last list had any, which have to go when
/// the folder does.
fn look(
    name: &str,
    folder: &mut Folder,
    had: &mut bool,
    show: &dyn Fn(Vec<Found>),
) -> Result<Vec<Found>, String> {
    let files = folder.pictures(name);
    if std::mem::replace(had, files.is_ok()) && files.is_err() {
        show(Vec::new());
    }
    files
}

impl Images {
    fn load(&self, file: Found, size: Size) -> Picture {
        let cache = self.cache.as_ref().expect("the first poll makes the cache");
        let [w, h, scale] = size;
        let image = cache.file_resized(&file.path, [w, h], scale, self.fit);
        // The cache goes by path, so it would show an edited file as it was.
        cache.evict(image.id());
        image.warm();
        Picture { file, size, image }
    }

    fn files(&self) -> &[Found] {
        let files = self.files.as_ref().and_then(|files| files.value.as_ref());
        files.map_or(&[], Vec::as_slice)
    }

    fn has(&self, file: &Found) -> bool {
        self.files().binary_search(file).is_ok()
    }

    /// The picture after the one on screen, or none if that is the only one.
    fn following(&self) -> Option<&Found> {
        let shown = self.shown.as_ref().map(|shown| &shown.file);
        let files = self.files();
        let (before, after) = files.split_at(files.partition_point(|file| Some(file) <= shown));
        after
            .iter()
            .chain(before)
            .find(|file| !self.bad.contains(*file))
            .filter(|file| Some(*file) != shown)
    }

    /// Forgets what a new list no longer has.
    fn catch_up(&mut self) {
        let mut bad = std::mem::take(&mut self.bad);
        bad.retain(|file| self.has(file));
        self.bad = bad;
        if self.next.as_ref().map(|next| &next.file) != self.following() {
            self.next = None;
        }
    }

    /// Changes the picture when it is time, or when it is gone, and the next one is ready.
    fn step(&mut self, name: &str, now_ms: i64) -> bool {
        let Some(size) = self.wanted.get() else {
            return false;
        };
        let resized = self.shown.as_ref().is_some_and(|shown| shown.size != size);
        let stays = self
            .shown
            .as_ref()
            .is_some_and(|shown| self.has(&shown.file) && !self.bad.contains(&shown.file));
        if self.next.as_ref().is_some_and(|next| next.size != size) {
            self.next = None;
        }
        if self.next.is_none() {
            let file = if resized && stays {
                self.shown.as_ref().map(|shown| shown.file.clone())
            } else {
                self.following().cloned()
            };
            self.next = file.map(|file| self.load(file, size));
        }
        let Some(next) = &self.next else {
            return !stays && self.shown.take().is_some();
        };
        if let Some(e) = next.image.error() {
            eprintln!(
                "mantel: [{name}] cannot show {}: {e}",
                next.file.path.display()
            );
            self.bad.insert(next.file.clone());
            self.next = None;
            self.step(name, now_ms);
            return true;
        }
        let due = !stays || resized || now_ms >= self.changes_at;
        if !due || !next.image.is_ready() {
            return false;
        }
        self.shown = self.next.take();
        self.changes_at = next_change(now_ms, self.every_ms);
        self.next = self.following().cloned().map(|file| self.load(file, size));
        true
    }

    /// Why there is nothing to show, or none while a picture is loading.
    fn why(&self) -> Option<&str> {
        let files = self.files.as_ref()?;
        let all_bad = !self.bad.is_empty() && self.bad.len() == self.files().len();
        files.problem.as_deref().or(all_bad
            .then_some("none of the pictures can be shown. \"mantel logs\" says what is wrong"))
    }
}

impl Module for Images {
    fn poll(&mut self, cx: &mut Poll) -> Update {
        self.cache
            .get_or_insert_with(|| ImageCache::new(cx.waker.clone()));
        let files = self.files.get_or_insert_with(|| {
            match self.source.take().expect("this only starts once") {
                Source::Bucket(bucket) => {
                    let mut first = true;
                    Fetch::start(cx.name, cx.waker, BUCKET_EVERY, move |show| {
                        copy(&bucket, std::mem::take(&mut first), show)
                    })
                }
                Source::Folder(mut folder) => {
                    let (name, mut had) = (cx.name.to_owned(), false);
                    Fetch::start(cx.name, cx.waker, FOLDER_EVERY, move |show| {
                        look(&name, &mut folder, &mut had, show)
                    })
                }
            }
        });
        let heard = files.listen();
        if heard {
            self.catch_up();
        }
        let now_ms = cx.now.timestamp().as_millisecond();
        let stepped = self.step(cx.name, now_ms);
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

    /// Goes on to the next picture, once it is ready.
    fn tap(&mut self, _part: Option<usize>) -> bool {
        self.changes_at = 0;
        self.shown.is_some()
    }

    fn view(&self, look: &Look) -> El {
        let (w, h) = (look.size * self.shape, look.size);
        self.wanted.set(Some([w, h, look.scale]));
        let place = el().size(w, h);
        match (&self.shown, self.why()) {
            (Some(shown), _) => place.pixels_fit(shown.image.pixels(), self.fit),
            (None, Some(why)) => place.center().child(problem(look.name, why, look)),
            (None, None) => place,
        }
    }

    /// It only knows which size to load once it has been drawn.
    fn loads_ahead(&self) -> bool {
        true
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
    }

    #[test]
    fn a_folder_and_a_bucket_need_different_settings() {
        let error = |text: &str| build(text.parse().unwrap()).err();
        assert_eq!(error("folder = '~/Pictures'"), None);
        assert_eq!(error("folder = '/media/usb'\nevery = '1m'"), None);
        assert_eq!(error(&format!("{GOOD}folder = 'trip'")), None);
        assert_eq!(error(&format!("{GOOD}region = 'eu-west-1'")), None);
        assert!(error("").unwrap().contains("folder is missing"));
        assert!(error("folder = 'trip'").unwrap().contains("set link"));
        for key in ["key_id", "secret_key", "region"] {
            let why = error(&format!("folder = '/media/usb'\n{key} = 'k'")).unwrap();
            assert!(why.starts_with(key) && why.contains("Set link"), "{why}");
        }
        for text in ["", "key_id = 'k'", "secret_key = 's'"] {
            let why = error(&format!("link = 'https://x.test/b'\n{text}")).unwrap();
            assert!(why.contains("both key_id and secret_key"), "{why}");
        }
    }

    #[test]
    fn a_folder_that_goes_away_takes_its_pictures_along() {
        let root = std::env::temp_dir().join(format!("mantel-away-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.jpg"), "a").unwrap();
        let mut folder = Folder::new(root.to_str().unwrap()).unwrap();
        let (mut had, shown) = (false, Cell::new(0));
        let show = |files: Vec<Found>| {
            assert!(files.is_empty());
            shown.set(shown.get() + 1);
        };
        assert_eq!(
            look("images", &mut folder, &mut had, &show).unwrap().len(),
            1
        );
        std::fs::remove_dir_all(root).unwrap();
        assert!(look("images", &mut folder, &mut had, &show).is_err());
        assert!(look("images", &mut folder, &mut had, &show).is_err());
        assert_eq!(shown.get(), 1);
    }
}
