//! A site made of answers, for the skills' tests: the requests a skill sends with no page are answered by the first rule
//! whose method and address start match, and a function in a page by the first rule for its origin. What went out is kept.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::{Ctx, SiteSkill};
use crate::browse::{SitePage, SkillRequest};
use crate::repl::{FetchCall, FetchReply, SessionPort};

type PageAnswer = Box<dyn FnMut(&SitePage) -> Result<Value, String> + Send>;
type FetchAnswer = Box<dyn FnMut(&FetchCall) -> Option<FetchReply> + Send>;

#[derive(Default)]
pub(crate) struct FakeSite {
    fetches: Vec<FetchAnswer>,
    pages: Vec<(String, PageAnswer)>,
    sent: Vec<FetchCall>,
    pages_run: Vec<SitePage>,
    /// The files of the chat, with their kinds, and those a skill had kept among them.
    files: Vec<(String, String, Vec<u8>)>,
    kept: Vec<(String, Vec<u8>)>,
}

impl FakeSite {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Answers a GET to an address that starts with `start`.
    pub(crate) fn get(self, start: &str, status: u16, text: &str) -> Self {
        self.on("GET", start, status, text)
    }

    /// Answers a request of `method` to an address that starts with `start`.
    pub(crate) fn on(mut self, method: &str, start: &str, status: u16, text: &str) -> Self {
        let (method, start, text) = (method.to_string(), start.to_string(), text.to_string());
        self.fetches.push(Box::new(move |call: &FetchCall| {
            (call.method == method && call.url.starts_with(&start)).then(|| FetchReply { status, text: text.clone(), cut: false })
        }));
        self
    }

    /// Answers requests with a function of its own: none lets the next rule answer.
    pub(crate) fn with(mut self, answer: impl FnMut(&FetchCall) -> Option<FetchReply> + Send + 'static) -> Self {
        self.fetches.push(Box::new(answer));
        self
    }

    /// Answers the functions run in a page of `origin`.
    pub(crate) fn page(mut self, origin: &str, answer: impl FnMut(&SitePage) -> Result<Value, String> + Send + 'static) -> Self {
        self.pages.push((origin.to_string(), Box::new(answer)));
        self
    }

    /// A file of the chat.
    pub(crate) fn file(mut self, name: &str, media: &str, bytes: &[u8]) -> Self {
        self.files.push((name.to_string(), media.to_string(), bytes.to_vec()));
        self
    }

    pub(crate) fn kept(&self) -> &[(String, Vec<u8>)] {
        &self.kept
    }

    pub(crate) fn sent(&self) -> &[FetchCall] {
        &self.sent
    }

    pub(crate) fn pages_run(&self) -> &[SitePage] {
        &self.pages_run
    }
}

impl SessionPort for FakeSite {
    fn fetch(&mut self, call: &FetchCall) -> Result<FetchReply, String> {
        self.sent.push(call.clone());
        for answer in &mut self.fetches {
            if let Some(reply) = answer(call) {
                return Ok(reply);
            }
        }
        Err(format!("the test site has no answer for {} {}", call.method, call.url))
    }

    fn site_page(&mut self, call: &SitePage) -> Result<Value, String> {
        self.pages_run.push(call.clone());
        for (origin, answer) in &mut self.pages {
            if *origin == call.origin {
                return answer(call);
            }
        }
        Err(format!("the test site has no page of {}", call.origin))
    }

    fn native(&mut self, call: &SkillRequest) -> Result<Value, String> {
        match call {
            SkillRequest::File { name, most } => {
                let (name, media, bytes) = self.files.iter().find(|(known, ..)| known == name).ok_or_else(|| format!("There is no one file {name:?} in this chat."))?;
                if bytes.len() as u64 > *most {
                    return Err(format!("{name} is too large for this"));
                }
                Ok(json!({"name": name, "media": media, "bytes": bytes.len(), "data": STANDARD.encode(bytes)}))
            }
            SkillRequest::Keep { name, bytes, .. } => {
                self.kept.push((name.clone(), bytes.clone()));
                Ok(json!({"name": name, "line": name}))
            }
            // The browser gives the file whose name the address holds.
            SkillRequest::Download { url } => {
                let (name, _, bytes) = self.files.iter().find(|(name, ..)| url.contains(name.as_str())).ok_or("the browser began no download")?;
                self.kept.push((name.clone(), bytes.clone()));
                Ok(json!({"name": name, "line": name, "bytes": bytes.len()}))
            }
            _ => Ok(Value::Null),
        }
    }
}

/// Calls `function` of `skill` with `args`, its changes allowed.
pub(crate) fn call(skill: &'static SiteSkill, function: &str, args: &[Value], site: &mut FakeSite) -> Result<Value, String> {
    call_with(skill, function, args, site, true, false).0
}

/// Calls `function` of `skill` with `args`, `allowed` to change things or not, in Read only or not; also whether it was held.
pub(crate) fn call_with(
    skill: &'static SiteSkill,
    function: &str,
    args: &[Value],
    site: &mut FakeSite,
    allowed: bool,
    read_only: bool,
) -> (Result<Value, String>, bool) {
    let run = skill.functions.iter().find(|known| known.name == function).unwrap_or_else(|| panic!("{} has no {function}", skill.name)).run;
    let mut ctx = Ctx::new(site, skill, allowed, read_only);
    let outcome = run(&mut ctx, args);
    (outcome, ctx.held)
}
