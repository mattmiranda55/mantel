//! Finds the pictures in a folder of this machine, and in the folders inside it.

use super::bucket::{KINDS, is_picture};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A picture file. One that is edited is no longer equal to what it was.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Found {
    pub path: PathBuf,
    edited: SystemTime,
    bytes: u64,
}

impl Found {
    pub fn at(path: PathBuf) -> io::Result<Self> {
        let about = fs::metadata(&path)?;
        Self::new(path, &about)
    }

    fn new(path: PathBuf, about: &fs::Metadata) -> io::Result<Self> {
        Ok(Self {
            edited: about.modified()?,
            bytes: about.len(),
            path,
        })
    }
}

pub struct Folder {
    path: PathBuf,
    /// What could not be read the last time, so that each is logged once.
    skipped: HashSet<PathBuf>,
}

impl Folder {
    /// `path` starts with `/` or `~/`.
    pub fn new(path: &str) -> Result<Self, String> {
        let path = if let Some(rest) = path.strip_prefix("~/") {
            let home = std::env::var("HOME").map_err(|e| format!("HOME: {e}"))?;
            Path::new(&home).join(rest)
        } else if path.starts_with('/') {
            path.into()
        } else {
            return Err(format!(
                "folder is {path:?}, but has to start with \"/\" or \"~/\". \
                 For a folder in a bucket, also set link"
            ));
        };
        Ok(Self {
            path,
            skipped: HashSet::new(),
        })
    }

    /// The pictures there are now, in order of path. `name` is the section to name in messages.
    pub fn pictures(&mut self, name: &str) -> Result<Vec<Found>, String> {
        let cannot = |e: io::Error| match e.kind() {
            io::ErrorKind::NotFound => format!("there is no folder {}", self.path.display()),
            _ => format!("cannot read {}: {e}", self.path.display()),
        };
        // Links can lead back to a folder that was already read.
        let mut read = HashSet::from([fs::canonicalize(&self.path).map_err(cannot)?]);
        let mut folders = Vec::new();
        let mut pictures = Vec::new();
        let mut skipped = HashSet::new();
        let mut entries = list(&self.path).map_err(cannot)?;
        loop {
            for path in entries {
                match look_at(&path) {
                    Ok(Entry::Folder(real)) => {
                        if read.insert(real) {
                            folders.push(path);
                        }
                    }
                    Ok(Entry::Picture(found)) => pictures.push(found),
                    Ok(Entry::Other) => {}
                    Err(e) => self.skip(name, &mut skipped, path, &e),
                }
            }
            let Some(folder) = folders.pop() else { break };
            entries = list(&folder).unwrap_or_else(|e| {
                self.skip(name, &mut skipped, folder, &e);
                Vec::new()
            });
        }
        self.skipped = skipped;
        if pictures.is_empty() {
            return Err(format!(
                "there are no pictures in {}. They have to be {}",
                self.path.display(),
                KINDS.join(", ")
            ));
        }
        pictures.sort();
        Ok(pictures)
    }

    fn skip(&self, name: &str, skipped: &mut HashSet<PathBuf>, path: PathBuf, why: &io::Error) {
        if !self.skipped.contains(&path) {
            eprintln!("mantel: [{name}] skipping {}: {why}", path.display());
        }
        skipped.insert(path);
    }
}

enum Entry {
    /// With its path free of links.
    Folder(PathBuf),
    Picture(Found),
    Other,
}

fn look_at(path: &Path) -> io::Result<Entry> {
    let about = fs::metadata(path)?;
    Ok(if about.is_dir() {
        Entry::Folder(fs::canonicalize(path)?)
    } else if about.is_file() && is_picture(path) {
        Entry::Picture(Found::new(path.into(), &about)?)
    } else {
        Entry::Other
    })
}

/// What is in a folder and not hidden, in order, so that links are followed the same way each time.
fn list(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_name().as_encoded_bytes().starts_with(b".") {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn temporary(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("mantel-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn names(folder: &mut Folder) -> Vec<String> {
        let root = folder.path.clone();
        let name = |found: &Found| {
            let path = found.path.strip_prefix(&root).unwrap();
            path.to_str().unwrap().to_owned()
        };
        folder
            .pictures("images")
            .unwrap()
            .iter()
            .map(name)
            .collect()
    }

    #[test]
    fn pictures_are_found_in_every_folder_once() {
        let root = temporary("folder");
        fs::create_dir_all(root.join("trip/day 1")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        for file in [
            "b.JPG",
            "a.png",
            "notes.txt",
            "._a.png",
            ".hidden/c.jpg",
            "trip/d.webp",
            "trip/day 1/e.jpeg",
        ] {
            fs::write(root.join(file), "x").unwrap();
        }
        symlink(&root, root.join("trip/loop")).unwrap();
        symlink(root.join("trip"), root.join("trip/day 1/up")).unwrap();
        symlink(root.join("gone.jpg"), root.join("broken.jpg")).unwrap();

        let mut folder = Folder::new(root.to_str().unwrap()).unwrap();
        let all = ["a.png", "b.JPG", "trip/d.webp", "trip/day 1/e.jpeg"];
        assert_eq!(names(&mut folder), all);
        assert_eq!(folder.skipped, HashSet::from([root.join("broken.jpg")]));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_list_follows_the_folder() {
        let root = temporary("follow");
        let mut folder = Folder::new(root.join("usb").to_str().unwrap()).unwrap();
        assert!(folder.pictures("images").unwrap_err().contains("no folder"));
        fs::create_dir(root.join("usb")).unwrap();
        assert!(
            folder
                .pictures("images")
                .unwrap_err()
                .contains("no pictures")
        );

        fs::write(root.join("usb/a.jpg"), "a").unwrap();
        let before = folder.pictures("images").unwrap();
        assert_eq!(before, folder.pictures("images").unwrap());
        fs::write(root.join("usb/a.jpg"), "longer").unwrap();
        let after = folder.pictures("images").unwrap();
        assert_eq!(before[0].path, after[0].path);
        assert_ne!(before, after);

        fs::remove_file(root.join("usb/a.jpg")).unwrap();
        assert!(
            folder
                .pictures("images")
                .unwrap_err()
                .contains("no pictures")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn paths_have_to_be_whole() {
        let home = std::env::var("HOME").unwrap();
        let folder = Folder::new("~/Pictures/trip").unwrap();
        assert_eq!(folder.path, Path::new(&home).join("Pictures/trip"));
        for bad in ["", "trip", "./trip", "~", "~sam/trip"] {
            assert!(Folder::new(bad).err().unwrap().contains("folder"), "{bad}");
        }
    }
}
