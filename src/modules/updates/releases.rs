//! Asks GitHub for the newest release of mantel.

use crate::modules::fetch;
use serde::Deserialize;
use ureq::Agent;

const LINK: &str = "https://api.github.com/repos/mattmiranda55/mantel/releases?per_page=30";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
}

/// A version that sorts by age. A beta comes before the version that it is for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    numbers: [u64; 3],
    stable: bool,
    /// Numbers come before words, as in "beta.2" and "beta.10".
    beta: Vec<Result<u64, String>>,
}

fn version(tag: &str) -> Option<Version> {
    let tag = tag.strip_prefix('v').unwrap_or(tag);
    let (numbers, beta) = match tag.split_once('-') {
        Some((numbers, beta)) => (numbers, Some(beta)),
        None => (tag, None),
    };
    let numbers: Option<Vec<_>> = numbers.split('.').map(|part| part.parse().ok()).collect();
    let part = |part: &str| part.parse().map_err(|_| part.to_owned());
    Some(Version {
        numbers: numbers?.try_into().ok()?,
        stable: beta.is_none(),
        beta: beta
            .into_iter()
            .flat_map(|beta| beta.split('.'))
            .map(part)
            .collect(),
    })
}

/// The version that `mantel update` would install, if that is newer than `installed`. Betas only count
/// while there is nothing else, as in `install.sh`.
fn newer(text: &str, installed: &str) -> Result<Option<String>, String> {
    let releases: Vec<Release> = serde_json::from_str(text)
        .map_err(|e| format!("GitHub sent releases that make no sense: {e}"))?;
    let only_betas = releases.iter().all(|release| release.prerelease);
    let releases = releases
        .iter()
        .filter(|release| only_betas || !release.prerelease);
    let newest = releases.filter_map(|release| Some((version(&release.tag_name)?, release)));
    let newest = newest.max_by(|(a, _), (b, _)| a.cmp(b));
    let installed = version(installed).expect("Cargo checks its own version");
    let newest = newest.filter(|(version, _)| *version > installed);
    Ok(newest.map(|(_, release)| release.tag_name.trim_start_matches('v').to_owned()))
}

pub fn fetch(agent: &Agent) -> Result<Option<String>, String> {
    let text = fetch::text(agent, LINK)
        .map_err(|e| format!("cannot get the list of releases from GitHub: {e}"))?;
    newer(&text, env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_releases_count() {
        let newer = |tags: &[&str], installed| {
            let release = |tag: &&str| {
                let prerelease = tag.contains('-');
                format!(r#"{{"tag_name": "{tag}", "prerelease": {prerelease}, "id": 1}}"#)
            };
            let releases: Vec<_> = tags.iter().map(release).collect();
            newer(&format!("[{}]", releases.join(",")), installed).unwrap()
        };
        let some = |version: &str| Some(version.to_owned());
        assert_eq!(newer(&[], "0.1.0"), None);
        assert_eq!(newer(&["v0.1.0"], "0.1.0"), None);
        assert_eq!(
            newer(&["v0.9.0", "v0.10.0", "v0.2.0"], "0.9.0"),
            some("0.10.0")
        );
        assert_eq!(newer(&["v0.1.0"], "0.2.0-beta.1"), None);
        assert_eq!(newer(&["v0.2.0"], "0.2.0-beta.1"), some("0.2.0"));
        assert_eq!(newer(&["v0.2.0-beta.1"], "0.2.0"), None);
        // Betas only count alone.
        let betas = ["v0.1.0-beta.10", "v0.1.0-beta.2"];
        assert_eq!(newer(&betas, "0.1.0-beta.2"), some("0.1.0-beta.10"));
        assert_eq!(newer(&["v0.3.0-beta.1", "v0.1.0"], "0.1.0"), None);
        assert_eq!(newer(&["nightly", "v1", "v0.2.0"], "0.1.0"), some("0.2.0"));
    }

    #[test]
    fn nonsense_is_an_error() {
        assert!(
            newer("{\"message\": \"no\"}", "0.1.0")
                .unwrap_err()
                .contains("no sense")
        );
        assert!(version(env!("CARGO_PKG_VERSION")).is_some());
    }
}
