//! What a skill's function has while it runs: its requests, held to the sites the skill declares; the pages of those sites
//! kept out of sight; and the person's leave, asked before anything changes.

use serde_json::Value;

use super::{SiteSkill, reaches};
use crate::browse::SitePage;
use crate::repl::{FetchCall, FetchReply, READ_ONLY_CHANGE, SessionPort, origin_of, skill_held};

/// How long a function in a site's page may take, by default: a page that has to load its own app first takes the longest. Under
/// the forty seconds the desktop's engine keeps a page request waiting.
pub const PAGE_TIMEOUT_MS: u64 = 35_000;

/// What a request of a skill's got back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub text: String,
    /// The answer was longer than the browser passes on, and `text` ends where it stopped.
    pub cut: bool,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The reply when the site said yes; else an error that names `what` was asked and the status.
    pub fn expect_ok(self, what: &str) -> Result<Self, String> {
        if self.ok() {
            Ok(self)
        } else {
            Err(format!("{what}: the site answered HTTP {}{}", self.status, brief(&self.text)))
        }
    }

    /// The answer as JSON, without the line some sites put first against being read as a script (`)]}'`).
    pub fn json(&self) -> Result<Value, String> {
        parse_json(&self.text)
    }
}

/// A text as JSON, without the guard some sites put first against being read as a script (`)]}'`, `for(;;);`).
pub fn parse_json(text: &str) -> Result<Value, String> {
    let text = text.trim_start();
    let text = text.strip_prefix(")]}'").or_else(|| text.strip_prefix("for(;;);")).unwrap_or(text);
    serde_json::from_str(text.trim_start()).map_err(|error| format!("the site's answer is not the JSON it gives: {error}{}", brief(text)))
}

/// The start of an answer, for an error that says what came back.
pub fn brief(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    let start: String = text.chars().take(200).collect();
    format!(" ({start}{})", if start.len() < text.len() { "…" } else { "" })
}

/// A skill's function, running: what it may reach and what it was allowed.
pub struct Ctx<'a> {
    port: &'a mut dyn SessionPort,
    skill: &'static SiteSkill,
    allowed: bool,
    read_only: bool,
    /// A change was held for want of the person's leave: the script ends saying so, whatever it makes of the error.
    pub(crate) held: bool,
    /// What the function said along the way, printed as the script's own lines are.
    pub(crate) said: Vec<String>,
}

impl<'a> Ctx<'a> {
    /// A function of `skill` with `port`; `allowed`: the person allowed the skill's changes in this task; `read_only`: the
    /// person chose Read only.
    pub fn new(port: &'a mut dyn SessionPort, skill: &'static SiteSkill, allowed: bool, read_only: bool) -> Self {
        Ctx { port, skill, allowed, read_only, held: false, said: Vec::new() }
    }

    pub(super) fn native(&mut self, call: crate::browse::SkillRequest) -> Result<Value, String> {
        self.port.native(&call)
    }

    pub(super) fn diagnostic(&mut self, data: Value) {
        let _ = self.native(crate::browse::SkillRequest::Diagnostic(data));
    }

    pub fn skill(&self) -> &'static SiteSkill {
        self.skill
    }

    /// Says a line along the way, as `console.log` would.
    pub fn say(&mut self, line: impl Into<String>) {
        self.said.push(line.into());
    }

    /// Before a change: whether it may go out. Without the person's leave for this skill, the script is held here and the
    /// person is asked; in Read only it is refused.
    pub fn change(&mut self) -> Result<(), String> {
        if self.read_only {
            return Err(READ_ONLY_CHANGE.into());
        }
        if !self.allowed {
            self.held = true;
            return Err(skill_held(self.skill.name));
        }
        Ok(())
    }

    /// What a function says when the site answered as to someone signed out (`sign_in.rs`): the run asks the person to sign
    /// in, and opens none of the site's pages to check.
    pub fn signed_out(&self, detail: &str) -> String {
        super::sign_in::words(self.skill, detail)
    }

    /// A GET with no page, with the profile's cookies.
    pub fn get(&mut self, url: &str) -> Result<Reply, String> {
        self.request("GET", url, &[], String::new())
    }

    /// GETs with no page, several at once, each with an outcome of its own, in the order of `urls`.
    pub fn get_all(&mut self, urls: &[String]) -> Result<Vec<Result<Reply, String>>, String> {
        for url in urls {
            self.check_site(url)?;
        }
        let calls: Vec<FetchCall> = urls.iter().map(|url| FetchCall { url: url.clone(), method: "GET".into(), body: String::new(), headers: Vec::new() }).collect();
        let replies = calls.chunks(crate::model::MAX_READ_PAGES).flat_map(|some| self.port.fetch_all(some));
        Ok(replies.map(|reply| reply.map(|FetchReply { status, text, cut }| Reply { status, text, cut })).collect())
    }

    /// A request with no page, with the profile's cookies, to one of the skill's sites. A request that may change something
    /// is the function's to clear with `change` first: the method says nothing of it here (a site may read by POST).
    pub fn request(&mut self, method: &str, url: &str, headers: &[(&str, &str)], body: String) -> Result<Reply, String> {
        self.check_site(url)?;
        let call = FetchCall {
            url: url.to_string(),
            method: method.to_ascii_uppercase(),
            body,
            headers: headers.iter().map(|(name, value)| ((*name).to_string(), (*value).to_string())).collect(),
        };
        let FetchReply { status, text, cut } = self.port.fetch(&call)?;
        Ok(Reply { status, text, cut })
    }

    /// Runs `function` in a page of one of the skill's sites, kept out of sight: `origin` + `path` is opened once, and kept.
    /// What the function returns comes back; what it read in the page to make its requests does not.
    pub fn in_page(&mut self, origin: &str, path: &str, function: &str, argument: Value) -> Result<Value, String> {
        self.in_page_for(origin, path, function, argument, PAGE_TIMEOUT_MS)
    }

    /// As `in_page`, with a time of its own.
    pub fn in_page_for(&mut self, origin: &str, path: &str, function: &str, argument: Value, timeout_ms: u64) -> Result<Value, String> {
        self.check_site(origin)?;
        let call = SitePage { origin: origin.to_string(), path: path.to_string(), function: function.to_string(), argument, timeout_ms };
        let started = std::time::Instant::now();
        if self.skill.name == super::google_sheets::SKILL.name {
            self.diagnostic(serde_json::json!({"phase":"sheets.editor.start","create":call.argument["create"]==true,
                "timeoutMs":timeout_ms}));
        }
        let outcome = self.port.site_page(&call);
        if self.skill.name == super::google_sheets::SKILL.name {
            super::google_sheets::record_editor(self, &outcome, started.elapsed().as_millis(), call.argument["create"] == true);
        }
        let answer = outcome?;
        // A function says what went wrong in the page as `{failed: …}`: the page's words, which are the skill's to pass on; and
        // that the site showed it no login as `{signedOut: …}`, which the run hears (`sign_in.rs`).
        if let Some(detail) = answer.get("signedOut").and_then(Value::as_str) {
            return Err(self.signed_out(detail));
        }
        match answer.get("failed").and_then(Value::as_str) {
            Some(failed) => Err(failed.to_string()),
            None => Ok(answer),
        }
    }

    pub(super) fn check_site(&self, url: &str) -> Result<(), String> {
        let origin = origin_of(url).ok_or_else(|| format!("{url} is not an https address"))?;
        if reaches(self.skill, &origin) {
            Ok(())
        } else {
            Err(format!("{url} is not one of the {} skill's sites ({})", self.skill.name, self.skill.sites.join(", ")))
        }
    }
}
