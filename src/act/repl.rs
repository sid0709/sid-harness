//! A short script run with the login the profile holds, with no tab opened. The script calls `sessionFetch` for one origin, and
//! the functions of the built-in skills the person turned on (`skillset`: `gmail.search`, `notion.getPage`, ...); the host sends
//! each request through the browser's own network (the profile's cookies and proxy), or from a page of the site it keeps out of
//! sight, and hands back what came back. No cookie or token passes through here, and the model never sees one.
//!
//! A request that can change something (any method but GET and HEAD) goes out only when the person allowed such requests to the
//! origin for this task (`Kind::Eval::write`). Without that leave, the script is held at its first such request and ends with
//! [`NEEDS_LEAVE`]; the harness then asks the person (`Session::ask_session_writes`). A skill's function that changes something
//! (a message posted, a page written) is held the same way until the person allowed that skill's changes ([`skill_held`]).

pub(crate) mod js;
mod runtime;
pub(crate) use runtime::Runtime;

use serde_json::Value;

use crate::browse::SitePage;

/// What one `sessionFetch` asks the host to send. The host's browser adds the login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchCall {
    pub url: String,
    pub method: String,
    pub body: String,
    pub headers: Vec<(String, String)>,
}

/// What the site answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FetchReply {
    pub status: u16,
    pub text: String,
    /// The answer was longer than the browser passes on, and `text` ends where it stopped.
    pub cut: bool,
}

/// What an eval answers when its script was held at its first request that can change something, for want of the person's leave.
/// Errors of the script itself never read like this: they begin with "The script failed".
pub const NEEDS_LEAVE: &str = "Held at its first request that can change something: the person is asked whether the run may send such requests to this site in this task.";

/// The start of what an eval answers when a skill's function was held before a change, for want of the person's leave for that
/// skill: the skill's name follows, then the rest of [`skill_held`]'s words.
const SKILL_HELD: &str = "Held before the ";
const SKILL_HELD_END: &str = " skill changed something: the person is asked whether it may make such changes in this task.";

/// What an eval answers when the `skill`'s function was held before a change, for want of the person's leave.
pub fn skill_held(skill: &str) -> String {
    format!("{SKILL_HELD}{skill}{SKILL_HELD_END}")
}

/// The skill an eval's answer says was held before a change ([`skill_held`]); none for any other answer.
pub fn held_skill(answer: &str) -> Option<&str> {
    answer.strip_prefix(SKILL_HELD)?.strip_suffix(SKILL_HELD_END).filter(|name| crate::skill::valid_name(name))
}

/// What a skill's function answers in Read only mode before it would change something.
pub const READ_ONLY_CHANGE: &str = "Not done: the person set the agent to Read only, so a skill may read but not change anything.";

/// A script with what it may do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Script {
    /// The origin `sessionFetch` stays on: `https://host`. None for local computation or calls to skills.
    pub origin: Option<String>,
    pub source: String,
    /// Requests that can change something may go to the origin (`Kind::Eval::write`).
    pub write: bool,
    /// The built-in skills whose functions the script is given, by name (`skillset`); a skill it names that is not here is off.
    pub skills: Vec<String>,
    /// Those of them whose changes the person allowed in this task.
    pub allowed: Vec<String>,
    /// Read only: nothing is changed, whatever leave the script has.
    pub read_only: bool,
}

/// What a script's requests go through: the platform's network with the profile's cookies, and the pages of a site it keeps out
/// of sight (`browse::Page::site_page`).
pub trait SessionPort {
    fn fetch_all(&mut self, calls: &[FetchCall]) -> Vec<Result<FetchReply, String>> {
        calls.iter().map(|call| self.fetch(call)).collect()
    }
    fn fetch(&mut self, call: &FetchCall) -> Result<FetchReply, String>;
    fn site_page(&mut self, call: &SitePage) -> Result<Value, String>;

    fn native(&mut self, _call: &crate::browse::SkillRequest) -> Result<Value, String> {
        Ok(Value::Null)
    }
}

/// A port of requests only: a script's `sessionFetch` with no page of a site to run in.
struct FetchOnly<'a>(&'a mut dyn FnMut(&FetchCall) -> Result<FetchReply, String>);

impl SessionPort for FetchOnly<'_> {
    fn fetch(&mut self, call: &FetchCall) -> Result<FetchReply, String> {
        (self.0)(call)
    }

    fn site_page(&mut self, _call: &SitePage) -> Result<Value, String> {
        Err("No page of a site is kept out of sight here: use the site's own pages instead.".into())
    }
}

/// A script may be as long as the arguments of a tool call (`tools::MAX_ARGUMENT_BYTES`).
const MAX_SOURCE_BYTES: usize = crate::TEXT_BYTES;

/// Whether a request of `method` can change something on the site: anything but a read.
pub fn is_write(method: &str) -> bool {
    !matches!(method.trim().to_ascii_uppercase().as_str(), "GET" | "HEAD")
}

/// An eval's origin as the harness keeps it: `https://host`, lower case, with its port unless it is 443. None for anything else,
/// such as an address with a path, a query, or a user name.
pub fn parse_origin(origin: &str) -> Option<String> {
    let origin = origin.trim().trim_end_matches('/');
    let rest = origin.strip_prefix("https://")?;
    if rest.contains(['/', '?', '#']) {
        return None;
    }
    origin_of(origin)
}

/// The origin of an https address, the way [`parse_origin`] writes it. None for any other scheme, and for an authority that holds a
/// user name, a space, a backslash or a control character: such an address is refused, never read another way.
pub fn origin_of(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest[..end].to_ascii_lowercase();
    if authority.is_empty() || authority.contains(['@', '\\']) || authority.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let authority = authority.strip_suffix(":443").unwrap_or(&authority);
    Some(format!("https://{authority}"))
}

/// Runs `source` for `origin`, with `fetch` sending each request. `write` lets requests that can change something go out.
///
/// The answer is what the script printed with `console.log`, then what it returned. An error is what the model reads: why the
/// script did not run, what it failed with, or [`NEEDS_LEAVE`].
pub fn run(
    origin: &str,
    source: &str,
    write: bool,
    fetch: &mut dyn FnMut(&FetchCall) -> Result<FetchReply, String>,
) -> Result<String, String> {
    let script = Script { origin: Some(origin.to_string()), source: source.to_string(), write, ..Script::default() };
    run_script(&script, &mut FetchOnly(fetch))
}

/// Runs a script with the skills it is given, its requests going through `port`. The answer is what it printed, then what it
/// returned; an error is what the model reads: why it did not run, what it failed with, [`NEEDS_LEAVE`] or [`skill_held`].
pub fn run_script(script: &Script, port: &mut dyn SessionPort) -> Result<String, String> {
    js::execute(&checked(script)?, port, &mut boa_engine::Context::default(), &[])
}

fn checked(script: &Script) -> Result<Script, String> {
    let origin = match script.origin.as_deref().map(str::trim).filter(|origin| !origin.is_empty()) {
        Some(origin) => Some(parse_origin(origin).ok_or("The origin must be https://host, with no path.")?),
        None => None,
    };
    let source = script.source.trim();
    if source.is_empty() {
        return Err("The script is empty.".into());
    }
    if source.len() > MAX_SOURCE_BYTES {
        return Err(format!("The script is longer than {} KB.", MAX_SOURCE_BYTES / 1024));
    }
    Ok(Script { origin, source: source.to_string(), ..script.clone() })
}

#[cfg(test)]
mod tests;
