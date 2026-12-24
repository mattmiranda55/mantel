//! Reads headlines from RSS and Atom feeds.

use super::html::{plain, title};
use crate::modules::Hidden;
use crate::modules::fetch::{self, host};
use std::collections::HashSet;
use ureq::Agent;

/// How many headlines to keep, newest first.
const KEEP: usize = 20;
/// How much of a summary to keep, which is more than fits.
const LONGEST: usize = 1_000;

pub struct Feeds {
    agent: Agent,
    links: Vec<String>,
    hide: Hidden,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Headline {
    pub title: String,
    /// What the feed says about it.
    pub summary: Option<String>,
    pub source: String,
    /// Unix seconds. Some feeds don't say.
    pub published: Option<i64>,
}

impl Feeds {
    pub fn new(links: Vec<String>, hide: Hidden) -> Self {
        Self {
            agent: fetch::agent(),
            links,
            hide,
        }
    }

    /// Fails only if no feed works. A feed that doesn't is logged with the `name` of the
    /// section.
    pub fn fetch(&self, name: &str) -> Result<Vec<Headline>, String> {
        let mut headlines = Vec::new();
        let mut problems = Vec::new();
        for link in &self.links {
            match self.read(link) {
                Ok(more) => headlines.extend(more),
                // A link can hold a private key, so only its host is shown.
                Err(e) => problems.push(format!("{}: {e}", host(link))),
            }
        }
        if headlines.is_empty() && !problems.is_empty() {
            return Err(problems.join(", "));
        }
        for problem in problems {
            eprintln!("mantel: [{name}] {problem}");
        }
        if headlines.is_empty() {
            return Err("there are no headlines in the feeds".into());
        }
        headlines.retain(|headline| !self.hide.is_in(&headline.title));
        Ok(newest(headlines))
    }

    fn read(&self, link: &str) -> Result<Vec<Headline>, String> {
        let text = self
            .agent
            .get(link)
            .call()
            .and_then(|mut reply| reply.body_mut().read_to_vec())
            .map_err(|e| e.to_string())?;
        parse(&text, host(link))
    }
}

fn parse(text: &[u8], host: &str) -> Result<Vec<Headline>, String> {
    let feed = feed_rs::parser::parse(text).map_err(|e| format!("this is not a news feed: {e}"))?;
    let source = feed.title.map_or(host.to_owned(), |t| title(&t.content));
    let headlines = feed.entries.into_iter().filter_map(|entry| {
        let summary = entry.summary.map(|text| text.content);
        let summary = summary.or(entry.content.and_then(|content| content.body));
        // Some feeds put the whole article there.
        let summary = summary.map(|text| plain(&text).chars().take(LONGEST).collect());
        Some(Headline {
            title: title(&entry.title?.content),
            summary: summary.filter(|text: &String| !text.is_empty()),
            source: source.clone(),
            published: entry
                .published
                .or(entry.updated)
                .map(|t| t.timestamp().as_second()),
        })
    });
    Ok(headlines.filter(|h| !h.title.is_empty()).collect())
}

fn newest(mut headlines: Vec<Headline>) -> Vec<Headline> {
    headlines.sort_by_key(|h| std::cmp::Reverse(h.published));
    let mut seen = HashSet::new();
    headlines.retain(|h| seen.insert(h.title.clone()));
    headlines.truncate(KEEP);
    headlines
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn headline(title: &str, published: Option<i64>) -> Headline {
        Headline {
            title: title.into(),
            summary: None,
            source: "Paper".into(),
            published,
        }
    }

    #[test]
    fn rss_and_atom_are_read() {
        let rss = br#"<rss version="2.0"><channel><title>Paper</title>
            <item><title><![CDATA[Cats &
                dogs]]></title><pubDate>Thu, 01 Jan 1970 00:01:00 +0000</pubDate></item>
            <item><title>Ben &amp; Jerry&#8217;s</title></item>
            <item><description>No title</description></item></channel></rss>"#;
        assert_eq!(
            parse(rss, "x.test").unwrap(),
            [
                headline("Cats & dogs", Some(60)),
                headline("Ben & Jerry\u{2019}s", None)
            ]
        );
        let atom = br#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Paper</title><id>1</id>
            <updated>1970-01-01T00:02:00Z</updated><entry><id>2</id><title>One</title>
            <updated>1970-01-01T00:02:00Z</updated></entry></feed>"#;
        assert_eq!(parse(atom, "x.test").unwrap(), [headline("One", Some(120))]);
        assert!(parse(b"<html></html>", "x.test").is_err());
        let summaries = br#"<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/">
            <channel><title>Paper</title>
            <item><title>A &amp;#8211; b</title><description>&lt;p&gt;Both &amp;amp; more&lt;/p&gt;</description></item>
            <item><title>B</title><content:encoded><![CDATA[<h1>All</h1> of it]]></content:encoded></item>
            <item><title>C</title><description><![CDATA[<img src="x.png">]]></description></item>
            </channel></rss>"#;
        let summaries: Vec<_> = parse(summaries, "x.test")
            .unwrap()
            .into_iter()
            .map(|h| (h.title, h.summary))
            .collect();
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            summaries,
            [
                ("A \u{2013} b".into(), some("Both & more")),
                ("B".into(), some("All of it")),
                ("C".into(), None)
            ]
        );
    }

    #[test]
    fn the_newest_come_first_and_once() {
        let list = vec![
            headline("old", Some(1)),
            headline("no date", None),
            headline("new", Some(9)),
            headline("old", Some(2)),
        ];
        let titles: Vec<_> = newest(list).into_iter().map(|h| h.title).collect();
        assert_eq!(titles, ["new", "old", "no date"]);
    }
}
