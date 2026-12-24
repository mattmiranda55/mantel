//! Asks Claude or ChatGPT something.

use crate::modules::fetch::{self, host};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use ureq::http::HeaderValue;
use ureq::typestate::WithBody;
use ureq::{Agent, Error, RequestBuilder, Timeout};

/// The most that an answer can take, with the thinking before it.
const MOST_TOKENS: u32 = 16_000;

/// How often Claude can pause while it searches the web.
const MOST_PAUSES: usize = 4;

/// In an error message, in characters.
const LONGEST_REASON: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    Claude,
    ChatGpt,
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::ChatGpt => "ChatGPT",
        }
    }

    fn model(self) -> &'static str {
        match self {
            Self::Claude => "claude-opus-5-6",
            Self::ChatGpt => "gpt-6.2-sol",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub text: String,
    /// The websites that it is based on.
    pub sites: Vec<String>,
}

/// An answer, or why there is none. Asking again right away would only cost more.
pub type Reply = Result<Answer, String>;

#[derive(Clone)]
pub struct Api {
    agent: Agent,
    service: Service,
    key: HeaderValue,
    /// Without one, a model that is known to take the settings below.
    model: Option<String>,
    web: bool,
}

impl Api {
    pub fn new(
        service: Service,
        key: &str,
        model: Option<String>,
        web: bool,
    ) -> Result<Self, String> {
        let key = key.trim();
        let mut header = HeaderValue::from_str(&match service {
            Service::Claude => key.to_owned(),
            Service::ChatGpt => format!("Bearer {key}"),
        })
        .ok()
        .filter(|_| !key.is_empty() && !key.contains(char::is_whitespace))
        .ok_or("key has to be an API key without spaces")?;
        header.set_sensitive(true);
        if model.as_ref().is_some_and(|model| model.trim().is_empty()) {
            return Err("model is empty".into());
        }
        Ok(Self {
            agent: fetch::agent(),
            service,
            key: header,
            model,
            web,
        })
    }

    /// Asks the last of the `questions`. The others already have their answers in `answers`. The outer error is
    /// for what is worth another try soon, because nobody was paid for it.
    pub fn ask(
        &self,
        system: &str,
        questions: &[String],
        answers: &[String],
    ) -> Result<Reply, String> {
        let mut messages = Vec::new();
        for (index, question) in questions.iter().enumerate() {
            messages.push(json!({ "role": "user", "content": question }));
            if let Some(answer) = answers.get(index) {
                messages.push(json!({ "role": "assistant", "content": answer }));
            }
        }
        match self.service {
            Service::Claude => self.claude(system, messages),
            Service::ChatGpt => self.chatgpt(system, messages),
        }
    }

    fn claude(&self, system: &str, messages: Vec<Value>) -> Result<Reply, String> {
        let mut body = json!({
            "model": self.model.as_deref().unwrap_or(self.service.model()),
            "max_tokens": MOST_TOKENS,
            "system": system,
            "messages": messages,
        });
        if self.model.is_none() {
            body["output_config"] = json!({ "effort": "low" });
            // Another model answers what this one declines by mistake.
            body["fallbacks"] = json!("default");
        }
        if self.web {
            body["tools"] =
                json!([{ "type": "web_search_20260318", "name": "web_search", "max_uses": 3 }]);
        }
        let mut content = Vec::new();
        for _ in 0..=MOST_PAUSES {
            let mut reply = match self.post("https://api.anthropic.com/v1/messages", &body)? {
                Ok(reply) => reply,
                Err(why) => return Ok(Err(why)),
            };
            let part = reply["content"].take();
            content.extend(part.as_array().into_iter().flatten().cloned());
            if reply["stop_reason"] != "pause_turn" {
                return Ok(read_claude(&reply, &content));
            }
            // It goes on where it left off, in the same container.
            if let Some(id) = reply["container"]["id"].as_str() {
                body["container"] = json!(id);
            }
            let messages = body["messages"].as_array_mut().expect("it is made above");
            messages.push(json!({ "role": "assistant", "content": part }));
        }
        Ok(Err("Claude searched the web for too long".into()))
    }

    fn chatgpt(&self, system: &str, messages: Vec<Value>) -> Result<Reply, String> {
        let mut body = json!({
            "model": self.model.as_deref().unwrap_or(self.service.model()),
            "max_output_tokens": MOST_TOKENS,
            "instructions": system,
            "input": messages,
            "store": false,
        });
        if self.model.is_none() {
            body["reasoning"] = json!({ "effort": "low" });
        }
        if self.web {
            body["tools"] = json!([{ "type": "web_search" }]);
        }
        let reply = self.post("https://api.openai.com/v1/responses", &body)?;
        Ok(reply.and_then(|reply| read_chatgpt(&reply)))
    }

    /// Turns a recording into text, with a service that only OpenAI has.
    pub fn transcribe(&self, wav: &[u8], language: &str) -> Result<String, String> {
        // Something that no recording has in it.
        let edge = "mantel-7d0c1e5b94f2a638";
        let mut form = Vec::with_capacity(wav.len() + 1_000);
        for (name, value) in [
            ("model", "gpt-transcribe"),
            ("response_format", "json"),
            ("languages[]", language),
        ] {
            form.extend(
                format!(
                    "--{edge}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
                )
                .bytes(),
            );
        }
        form.extend(
            format!(
                "--{edge}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"question.wav\"\r\n\
                 Content-Type: audio/wav\r\n\r\n"
            )
            .bytes(),
        );
        form.extend(wav);
        form.extend(format!("\r\n--{edge}--\r\n").bytes());
        let request = self
            .agent
            .post("https://api.openai.com/v1/audio/transcriptions")
            .header("authorization", self.key.clone())
            .header(
                "content-type",
                format!("multipart/form-data; boundary={edge}"),
            );
        let reply = self.send(request, &form).flatten()?;
        let text = reply["text"].as_str();
        text.map(str::to_owned)
            .ok_or("ChatGPT sent no text for the recording".into())
    }

    fn post(&self, link: &str, body: &Value) -> Result<Result<Value, String>, String> {
        let request = self
            .agent
            .post(link)
            .header("content-type", "application/json");
        let request = match self.service {
            Service::Claude => request
                .header("x-api-key", self.key.clone())
                .header("anthropic-version", "2026-10-21"),
            Service::ChatGpt => request.header("authorization", self.key.clone()),
        };
        let request = if body.get("fallbacks").is_some() {
            request.header("anthropic-beta", "server-side-fallback-2026-07-01")
        } else {
            request
        };
        self.send(request, body.to_string().as_bytes())
    }

    /// The outer error is for what nobody was paid for, as in `ask`.
    fn send(
        &self,
        request: RequestBuilder<WithBody>,
        body: &[u8],
    ) -> Result<Result<Value, String>, String> {
        let name = self.service.name();
        let host = request.uri_ref().and_then(|link| link.host());
        let host = host.expect("the links are above").to_owned();
        let request = request
            .config()
            .http_status_as_error(false)
            // The key must not follow one to another server.
            .max_redirects(0)
            .build();
        let mut response = match request.send(body) {
            Ok(response) => response,
            Err(Error::Timeout(Timeout::Connect | Timeout::Resolve)) => {
                return Err(format!("cannot reach {host}"));
            }
            Err(Error::Timeout(_)) => return Ok(Err(format!("{name} took too long"))),
            Err(e) => return Err(format!("cannot reach {host}: {e}")),
        };
        let status = response.status().as_u16();
        let text = match response.body_mut().read_to_string() {
            Ok(text) => text,
            Err(e) => return Ok(Err(format!("{name}'s answer broke off: {e}"))),
        };
        let reply = serde_json::from_str::<Value>(&text);
        if status == 200 {
            return Ok(reply.map_err(|_| format!("{name} sent something that makes no sense")));
        }
        let reason = reply.ok();
        let reason = reason.as_ref().and_then(|r| r["error"]["message"].as_str());
        let why = self.refused(status, reason.unwrap_or_default());
        match status {
            408 | 429 | 500.. => Err(why),
            _ => Ok(Err(why)),
        }
    }

    /// Words a status that isn't 200. ChatGPT's reason for a wrong key has a part of the key in it.
    fn refused(&self, status: u16, reason: &str) -> String {
        let name = self.service.name();
        if status == 401 {
            return format!("{name} doesn't accept the key");
        }
        let key = self.key.to_str().expect("it was made from text");
        let key = key.trim_start_matches("Bearer ");
        let reason = reason.replace(key, "...");
        let mut short: String = reason.chars().take(LONGEST_REASON).collect();
        if short.len() < reason.len() {
            short.push_str("...");
        }
        if short.is_empty() {
            format!("{name} answered with http status {status}")
        } else {
            format!("{name} answered with http status {status}: {short}")
        }
    }
}

fn read_claude(reply: &Value, content: &[Value]) -> Reply {
    if reply["stop_reason"] == "refusal" {
        return Err("Claude declined to answer that".into());
    }
    // What it writes before a search is only about the search.
    let searched = |block: &Value| {
        let kind = block["type"].as_str().unwrap_or_default();
        kind == "server_tool_use" || kind.ends_with("_tool_result")
    };
    let start = content.iter().rposition(searched).map_or(0, |at| at + 1);
    let texts: Vec<_> = content[start..]
        .iter()
        .filter(|block| block["type"] == "text")
        .collect();
    let links = texts
        .iter()
        .flat_map(|block| block["citations"].as_array().into_iter().flatten())
        .filter_map(|source| source["url"].as_str());
    let sites = sites(links);
    let text: String = texts.iter().filter_map(|b| b["text"].as_str()).collect();
    answer("Claude", &text, sites)
}

fn read_chatgpt(reply: &Value) -> Reply {
    let messages = reply["output"].as_array().into_iter().flatten();
    let parts: Vec<_> = messages
        .filter(|item| item["type"] == "message")
        .filter_map(|item| item["content"].as_array())
        .flatten()
        .collect();
    let filtered = reply["incomplete_details"]["reason"] == "content_filter";
    if filtered || parts.iter().any(|part| part["type"] == "refusal") {
        return Err("ChatGPT declined to answer that".into());
    }
    let texts = || parts.iter().filter(|part| part["type"] == "output_text");
    let links = texts()
        .flat_map(|part| part["annotations"].as_array().into_iter().flatten())
        .filter_map(|source| source["url"].as_str());
    let sites = sites(links);
    let texts: Vec<_> = texts().filter_map(|part| part["text"].as_str()).collect();
    answer("ChatGPT", &texts.join("\n"), sites)
}

fn answer(name: &str, text: &str, sites: Vec<String>) -> Reply {
    let text = plain(text);
    if text.is_empty() {
        return Err(format!("{name} sent no answer"));
    }
    Ok(Answer { text, sites })
}

/// The hosts of links, each once.
fn sites<'a>(links: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut sites: Vec<String> = Vec::new();
    for link in links {
        let site = host(link).trim_start_matches("www.");
        if !sites.iter().any(|known| known == site) {
            sites.push(site.into());
        }
    }
    sites
}

/// Takes out the Markdown that comes in spite of being told not to.
fn plain(text: &str) -> String {
    let mut rest = text;
    let mut text = String::new();
    while let Some(middle) = rest.find("](http") {
        let after = &rest[middle + 2..];
        let (Some(start), Some(end)) = (rest[..middle].rfind('['), after.find(')')) else {
            break;
        };
        let (before, after) = (&rest[..start], &after[end + 1..]);
        // ChatGPT puts its sources in brackets, and they are shown below the answer.
        if let (Some(before), Some(after)) = (before.strip_suffix('('), after.strip_prefix(')')) {
            text.push_str(before.trim_end_matches(' '));
            rest = after;
        } else {
            text.push_str(before);
            text.push_str(&rest[start + 1..middle]);
            rest = after;
        }
    }
    text.push_str(rest);
    let lines = text.replace("**", "").replace('`', "");
    let lines = lines.lines().map(|line| {
        let line = line.trim();
        let heading = line.trim_start_matches('#');
        let line = if heading.starts_with(' ') {
            heading.trim()
        } else {
            line
        };
        match line.strip_prefix("- ").or(line.strip_prefix("* ")) {
            Some(item) => format!("• {item}"),
            None => line.to_owned(),
        }
    });
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    lines.join("\n")
}

/// How long a `Fetch` with an answer rests. It is replaced before then.
pub const ONCE: Duration = Duration::from_secs(365 * 24 * 3_600);

#[cfg(test)]
mod tests {
    use super::*;

    fn api(service: Service, model: Option<&str>, web: bool) -> Api {
        Api::new(service, "sk-secret", model.map(str::to_owned), web).unwrap()
    }

    #[test]
    fn claude_answers() {
        let text = |text: &str, link: &str| json!({ "type": "text", "text": text, "citations": [{ "url": link }] });
        let content = [
            json!({ "type": "text", "text": "I'll look that up." }),
            json!({ "type": "server_tool_use", "name": "web_search" }),
            json!({ "type": "web_search_tool_result", "content": [] }),
            json!({ "type": "thinking", "thinking": "" }),
            text("It is ", "https://www.nasa.gov/moon?a=1"),
            text("far.", "https://nasa.gov/b"),
            json!({ "type": "new", "text": "?" }),
        ];
        let done = json!({ "stop_reason": "end_turn" });
        let answer = read_claude(&done, &content).unwrap();
        assert_eq!(answer.text, "It is far.");
        assert_eq!(answer.sites, ["nasa.gov"]);
        assert!(read_claude(&done, &[]).unwrap_err().contains("no answer"));
        let refused = json!({ "stop_reason": "refusal" });
        assert!(
            read_claude(&refused, &content)
                .unwrap_err()
                .contains("declined")
        );
    }

    #[test]
    fn chatgpt_answers() {
        let with = |part: Value| {
            read_chatgpt(&json!({ "output": [
                { "type": "reasoning" },
                { "type": "web_search_call" },
                { "type": "message", "content": [part] },
            ]}))
        };
        let answer = with(json!({
            "type": "output_text",
            "text": "It is far ([nasa.gov](https://nasa.gov/a)).",
            "annotations": [{ "type": "url_citation", "url": "https://nasa.gov/a" }],
        }));
        let sites = vec!["nasa.gov".to_owned()];
        let text = "It is far.".to_owned();
        assert_eq!(answer, Ok(Answer { text, sites }));
        let refusal = with(json!({ "type": "refusal", "refusal": "No." }));
        assert!(refusal.unwrap_err().contains("declined"));
        assert!(read_chatgpt(&json!({})).unwrap_err().contains("no answer"));
    }

    #[test]
    fn markdown_is_taken_out() {
        for (markdown, text) in [
            (
                "## Today\n\n**Rain**, take a `coat`",
                "Today\nRain, take a coat",
            ),
            ("- a\n* b\n-5 °C", "• a\n• b\n-5 °C"),
            ("See [the moon](https://x.test/a) [1]", "See the moon [1]"),
            ("5 * 3 = 15 #1", "5 * 3 = 15 #1"),
            ("#1 is first", "#1 is first"),
            ("a](http", "a](http"),
            ("[a](https://x.test", "[a](https://x.test"),
        ] {
            assert_eq!(plain(markdown), text, "{markdown}");
        }
    }

    #[test]
    fn messages_never_have_the_key() {
        for service in [Service::Claude, Service::ChatGpt] {
            let api = api(service, None, false);
            assert!(!format!("{:?}", api.key).contains("secret"));
            let wrong = api.refused(401, "Incorrect API key provided: sk-se***ret");
            assert!(wrong.ends_with("doesn't accept the key"), "{wrong}");
            let broke = api.refused(400, "sk-secret has no credit");
            assert!(broke.ends_with("400: ... has no credit"), "{broke}");
            let long = api.refused(400, &"é".repeat(500));
            assert_eq!(long.matches('é').count(), LONGEST_REASON);
            assert!(api.refused(503, "").ends_with("503"));
        }
        for bad in ["", " ", "two words", "a\nb"] {
            assert!(Api::new(Service::Claude, bad, None, false).is_err());
        }
    }
}
