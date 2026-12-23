//! Copies a folder of pictures from an R2 or other S3 bucket to this machine.

use rusty_s3::actions::ListObjectsV2;
use rusty_s3::{Credentials, S3Action, UrlStyle};
use std::collections::HashSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;
use ureq::Agent;

const KINDS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

/// How long a signed request stays valid.
const SIGNED_FOR: Duration = Duration::from_secs(600);

pub struct Bucket {
    bucket: rusty_s3::Bucket,
    credentials: Credentials,
    /// Ends in a slash, or is empty for the whole bucket.
    prefix: String,
    agent: Agent,
}

struct Object {
    key: String,
    /// Changes when the picture does.
    etag: String,
}

impl Bucket {
    /// `link` is the S3 API link from the bucket's settings, which ends in the bucket's name.
    pub fn new(
        link: &str,
        region: &str,
        folder: &str,
        key_id: &str,
        secret_key: &str,
    ) -> Result<Self, String> {
        let shape = "link has to look like \"https://<account>.r2.cloudflarestorage.com/<bucket>\"";
        let (endpoint, name) = link.trim_end_matches('/').rsplit_once('/').ok_or(shape)?;
        let endpoint = endpoint.parse().map_err(|_| shape)?;
        let bucket =
            rusty_s3::Bucket::new(endpoint, UrlStyle::Path, name.to_owned(), region.to_owned())
                .map_err(|_| shape)?;
        let folder = folder.trim_matches('/');
        Ok(Self {
            bucket,
            credentials: Credentials::new(key_id, secret_key),
            prefix: if folder.is_empty() {
                String::new()
            } else {
                format!("{folder}/")
            },
            agent: Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(10)))
                .timeout_global(Some(Duration::from_secs(300)))
                .build()
                .into(),
        })
    }

    /// Where copies go, inside `cache`. Each bucket and folder has its own place.
    pub fn copies(&self, cache: &Path) -> PathBuf {
        let from = format!(
            "{}{}/{}",
            self.bucket.base_url().authority(),
            self.bucket.base_url().path().trim_end_matches('/'),
            self.prefix
        );
        cache.join(file_name(&from))
    }

    /// Makes `folder` hold the same pictures as the bucket, calling `copied` after each new one.
    pub fn copy_to(&self, folder: &Path, mut copied: impl FnMut()) -> Result<(), String> {
        let cannot = |e: std::io::Error| format!("cannot write to {}: {e}", folder.display());
        let objects = self.list()?;
        if objects.is_empty() {
            return Err(format!(
                "there are no pictures in {:?}. They have to be {}",
                self.prefix,
                KINDS.join(", ")
            ));
        }
        fs::create_dir_all(folder).map_err(cannot)?;
        let mut wanted = HashSet::new();
        for object in &objects {
            let name = file_name(&format!("{}~{}", object.key, object.etag));
            let path = folder.join(&name);
            if !path.exists() {
                // A copy that was cut short never gets the real name.
                let part = folder.join("part");
                let url = self
                    .bucket
                    .get_object(Some(&self.credentials), &object.key)
                    .sign(SIGNED_FOR);
                let mut response = self.get(url.as_str())?;
                std::io::copy(
                    &mut response.body_mut().as_reader(),
                    &mut File::create(&part).map_err(cannot)?,
                )
                .map_err(|e| format!("cannot copy {:?}: {e}", object.key))?;
                fs::rename(&part, &path).map_err(cannot)?;
                copied();
            }
            wanted.insert(name);
        }
        for old in fs::read_dir(folder).map_err(cannot)? {
            let old = old.map_err(cannot)?;
            if !old.file_name().to_str().is_some_and(|n| wanted.contains(n)) {
                fs::remove_file(old.path()).map_err(cannot)?;
            }
        }
        Ok(())
    }

    fn list(&self) -> Result<Vec<Object>, String> {
        let mut objects = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let mut list = self.bucket.list_objects_v2(Some(&self.credentials));
            list.with_prefix(self.prefix.clone());
            if let Some(token) = next {
                list.with_continuation_token(token);
            }
            let page = self
                .get(list.sign(SIGNED_FOR).as_str())?
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("cannot read the list of pictures: {e}"))?;
            let page = ListObjectsV2::parse_response(&page)
                .map_err(|e| format!("the bucket sent a list that makes no sense: {e}"))?;
            for object in page.contents {
                if is_picture(&object.key) {
                    objects.push(Object {
                        key: object.key,
                        etag: object
                            .etag
                            .ok_or("the bucket sent a picture without an ETag")?,
                    });
                }
            }
            next = page.next_continuation_token;
            if next.is_none() {
                return Ok(objects);
            }
        }
    }

    fn get(&self, url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
        self.agent.get(url).call().map_err(|e| match e {
            ureq::Error::StatusCode(401 | 403) => "the bucket refused the key".into(),
            ureq::Error::StatusCode(404) => "there is no such bucket".into(),
            e => format!("cannot reach the bucket: {e}"),
        })
    }
}

fn is_picture(key: &str) -> bool {
    Path::new(key)
        .extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(|kind| KINDS.contains(&kind.to_lowercase().as_str()))
}

/// A name for a file that can't lead to another folder.
fn file_name(from: &str) -> String {
    from.replace('/', "%2F").replace('"', "")
}

/// The pictures already copied to `folder`, in order of name.
pub fn copied(folder: &Path) -> Result<Vec<PathBuf>, String> {
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let mut files = fs::read_dir(folder)
        .and_then(|files| {
            files
                .map(|f| f.map(|f| f.path()))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|e| format!("cannot read {}: {e}", folder.display()))?;
    files.retain(|path| path.file_name().is_some_and(|name| name != "part"));
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    type Files = Arc<Mutex<Vec<(&'static str, &'static str)>>>;

    /// A bucket that sends one key a page and refuses requests that aren't signed.
    fn serve(files: Files) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = format!("http://{}/photos", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
                let files = files.lock().unwrap().clone();
                let (status, body) = answer(&request, &files);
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

    fn answer(request: &str, files: &[(&str, &str)]) -> (u16, String) {
        let target = request.split(' ').nth(1).unwrap();
        let (path, query) = target.split_once('?').unwrap();
        if !query.contains("X-Amz-Credential=id%2F") || !query.contains("X-Amz-Signature=") {
            return (403, String::new());
        }
        if !query.contains("list-type=2") {
            let key = path.strip_prefix("/photos/").unwrap().replace("%20", " ");
            let (_, body) = files.iter().find(|(k, _)| *k == key).unwrap();
            return (200, body.to_string());
        }
        assert!(query.contains("prefix=trip%2F"));
        let page: usize = query
            .split('&')
            .find_map(|part| part.strip_prefix("continuation-token="))
            .map_or(0, |token| token.parse().unwrap());
        let content = files.get(page).map_or(String::new(), |(key, body)| {
            let key = key.replace(' ', "%20");
            format!(
                "<Contents><Key>{key}</Key><ETag>\"{}\"</ETag></Contents>",
                body.len()
            )
        });
        let next = if page + 1 < files.len() {
            format!(
                "<NextContinuationToken>{}</NextContinuationToken>",
                page + 1
            )
        } else {
            String::new()
        };
        let list = format!(
            "<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <EncodingType>url</EncodingType>{content}{next}</ListBucketResult>"
        );
        (200, list)
    }

    fn names(folder: &Path) -> Vec<String> {
        let name = |path: &PathBuf| path.file_name().unwrap().to_str().unwrap().to_owned();
        copied(folder).unwrap().iter().map(name).collect()
    }

    #[test]
    fn the_folder_follows_the_bucket() {
        let files: Files = Arc::new(Mutex::new(vec![
            ("trip/", ""),
            ("trip/b.JPG", "bb"),
            ("trip/a one.png", "a"),
            ("trip/notes.txt", "no"),
        ]));
        let link = serve(files.clone());
        let bucket = Bucket::new(&link, "auto", "/trip/", "id", "secret").unwrap();
        let cache = std::env::temp_dir().join(format!("mantel-bucket-{}", std::process::id()));
        let folder = bucket.copies(&cache);

        let mut count = 0;
        bucket.copy_to(&folder, || count += 1).unwrap();
        assert_eq!(count, 2);
        assert_eq!(names(&folder), ["trip%2Fa one.png~1", "trip%2Fb.JPG~2"]);

        // One changed, one removed. The unchanged count shows that nothing is copied twice.
        *files.lock().unwrap() = vec![("trip/b.JPG", "bbb")];
        bucket.copy_to(&folder, || count += 1).unwrap();
        bucket.copy_to(&folder, || count += 1).unwrap();
        assert_eq!(count, 3);
        assert_eq!(names(&folder), ["trip%2Fb.JPG~3"]);

        // An empty or refused folder keeps the copies.
        files.lock().unwrap().clear();
        assert!(
            bucket
                .copy_to(&folder, || ())
                .unwrap_err()
                .contains("no pictures")
        );
        let stranger = Bucket::new(&link, "auto", "trip", "other", "secret").unwrap();
        assert!(
            stranger
                .copy_to(&folder, || ())
                .unwrap_err()
                .contains("refused")
        );
        assert_eq!(names(&folder), ["trip%2Fb.JPG~3"]);
        fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn links_are_checked() {
        for bad in ["", "photos", "https://", "ftp://x.test/photos"] {
            assert!(
                Bucket::new(bad, "auto", "", "id", "secret").is_err(),
                "{bad}"
            );
        }
        assert!(Bucket::new("https://x.test/photos/", "auto", "", "id", "secret").is_ok());
    }
}
