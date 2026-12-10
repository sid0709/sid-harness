//! A short script run with the login the profile holds for one origin, with no tab opened. The script calls `sessionFetch`; the host
//! sends each request through the browser's own network (the profile's cookies and proxy) and hands back the status and the text. No
//! cookie passes through here, and the model never sees one.
//!
//! A request that can change something (any method but GET and HEAD) goes out only when the person allowed such requests to the
//! origin for this task (`Kind::Eval::write`). Without that leave, the script is held at its first such request and ends with
//! [`NEEDS_LEAVE`]; the harness then asks the person (`Session::ask_session_writes`).

mod js;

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

/// A script may be as long as the arguments of a tool call (`tools::MAX_ARGUMENT_BYTES`).
const MAX_SOURCE_BYTES: usize = 64 * 1024;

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
    let origin = parse_origin(origin).ok_or("The origin must be https://host, with no path.")?;
    let source = source.trim();
    if source.is_empty() {
        return Err("The script is empty.".into());
    }
    if source.len() > MAX_SOURCE_BYTES {
        return Err(format!("The script is longer than {} KB.", MAX_SOURCE_BYTES / 1024));
    }
    js::execute(&origin, source, write, fetch)
}

#[cfg(test)]
mod tests;
