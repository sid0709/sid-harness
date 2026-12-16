//! The site of the page in view, through its own requests, for any site: what the page's scripts asked of it (its API, learned from
//! what the site itself does) and a request of the run's own, made from that page with the person's session in this browser. Nothing
//! here knows a site: the run reads how a site asks for what it needs, and asks the same way.

use serde_json::{Map, Value, json};

use super::ToolHost;
use crate::{resource::ResourceKind, tools::Tool};

pub(super) const REQUESTS: &str = "site-requests";
pub(super) const READ: &str = "site-read";
pub(super) const CALL: &str = "site-call";

const MAX_URL: usize = crate::TEXT_BYTES;
const MAX_BODY: usize = 1024 * 1024;
const MAX_HEADERS: usize = 20;

pub(super) fn catalog() -> Vec<Tool> {
    let tool = |id: &str, title: &str, description: &str| Tool {
        id: id.into(),
        title: title.into(),
        description: description.into(),
        kind: ResourceKind::App,
        reaches: Vec::new(),
    };
    vec![
        tool(
            REQUESTS,
            "Site · its own requests",
            "List the requests the page in view has made of its own site while you worked in it (its API, as its scripts call it): the method, \
             the address, the headers it set, what it sent and the start of what came back, the newest last. Do on the page once what you \
             need (search, open a list) and read here how the site asked for it; then ask the same way yourself with site-read or \
             site-call, changing what you need, instead of going on by clicks. {} lists them all; {\"id\": \"...\"} gives one whole.",
        ),
        tool(
            READ,
            "Site · read from it",
            "Read from the site of the page in view, from that page, with the person's own session in this browser: {\"url\": the address \
             on the same site, \"method\": \"GET\" or \"HEAD\", \"like\": the id of a request site-requests listed, whose headers go with \
             this one (their secret values are never shown)}. Answers with the status and what came back, whole. A page of another site \
             is refused.",
        ),
        tool(
            CALL,
            "Site · send it a request",
            "Send the site of the page in view a request of your own, from that page, with the person's own session in this browser, as its \
             own scripts do: {\"url\": the address on the same site, \"method\": \"POST\", \"PUT\", \"PATCH\", \"DELETE\" or \"GET\", \
             \"body\": the text to send (JSON as a string), \"headers\": headers of your own, \"like\": the id of a request site-requests \
             listed, whose headers go with this one}. Use it for what the site reads by POST as well as for a change. Answers with the \
             status and what came back, whole. A page of another site is refused; a request that fails is no reason to stop, the pages \
             are still the way.",
        ),
    ]
}

/// What the run asks of the page in view (`ToolHost::site`).
#[derive(Clone, Debug, PartialEq)]
pub enum SiteAsk {
    /// What the page's scripts asked of its site while the run worked in it: all of it, or the one with this id whole.
    Traffic(Option<String>),
    /// A request of the run's own, made from the page with the person's session (`spec` made it).
    Call(Value),
}

/// What the run reads of a call: the arguments made into the request the page sends, `read` keeping it to GET and HEAD.
pub(super) fn spec(arguments: &Value, read: bool) -> Result<Value, String> {
    let text = |name: &str| {
        arguments[name]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let url = text("url").ok_or("Name the address to ask for in \"url\".")?;
    if url.len() > MAX_URL {
        return Err("The address is too long.".into());
    }
    let method = text("method").unwrap_or("GET").to_ascii_uppercase();
    let allowed: &[&str] = if read {
        &["GET", "HEAD"]
    } else {
        &["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"]
    };
    if !allowed.contains(&method.as_str()) {
        return Err(format!(
            "This tool sends {}, not {method}.",
            allowed.join(", ")
        ));
    }
    let body = arguments["body"].as_str().unwrap_or_default();
    if body.len() > MAX_BODY {
        return Err("The body is too long to send.".into());
    }
    let mut headers = Map::new();
    if let Some(given) = arguments["headers"].as_object() {
        if given.len() > MAX_HEADERS {
            return Err(format!("Send at most {MAX_HEADERS} headers."));
        }
        for (name, value) in given {
            let value = value.as_str().ok_or("A header's value is text.")?;
            let token = !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
            if !token || value.len() > 2_048 || value.contains(['\r', '\n']) {
                return Err(format!("The header {name:?} cannot be sent."));
            }
            headers.insert(name.to_ascii_lowercase(), json!(value));
        }
    }
    let mut spec = json!({"url": url, "method": method, "headers": headers});
    if !body.is_empty() && !read {
        spec["body"] = json!(body);
    }
    if let Some(like) = text("like") {
        spec["like"] = json!(like);
    }
    Ok(spec)
}

/// Why a request to the address in these arguments is refused before it is sent, and before the person is asked to allow it: the
/// address is on another origin than the page in view's, as the page itself judges it; the page's address is the one the
/// platform shows (`ToolHost::page_address`). `None` when it is on the page's own origin, or when either is unknown or not a
/// web page's: the page then decides, as before.
pub(super) fn refusal(host: &dyn ToolHost, arguments: &Value) -> Option<String> {
    let target = url::Url::parse(arguments["url"].as_str()?).ok()?;
    let shown = url::Url::parse(&host.page_address()?)
        .ok()
        .filter(|shown| matches!(shown.scheme(), "http" | "https"))?;
    (target.origin() != shown.origin()).then(|| elsewhere(&shown.origin().ascii_serialization()))
}

/// What the run is told of a request to another site than the page in view's, which the page refuses.
fn elsewhere(site: &str) -> String {
    format!(
        "The page in view is at {site}: a request goes only to the site of the page in view. Go to a page of the site first."
    )
}

/// The answer of a request as the model reads it: the status and the type first, then what came back, whole.
pub(super) fn present_call(reply: &Value) -> Result<String, String> {
    let value = reply.pointer("/result/value").unwrap_or(reply);
    if let Some(site) = value["otherSite"].as_str() {
        return Err(elsewhere(site));
    }
    if let Some(failed) = value["failed"].as_str() {
        return Err(format!("The request did not reach the site: {failed}"));
    }
    let status = value["status"]
        .as_u64()
        .ok_or("The page gave no answer to the request.")?;
    let cut = if value["cut"].as_bool() == Some(true) {
        " (the answer was longer than the page passes on, and ends here)"
    } else {
        ""
    };
    Ok(format!(
        "HTTP {status} {}\n\n{}{cut}",
        value["type"].as_str().unwrap_or_default(),
        value["text"].as_str().unwrap_or_default()
    ))
}

#[cfg(test)]
mod tests;
