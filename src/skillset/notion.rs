//! notion (`notion`): the person's Notion through their own login (the `token_v2` cookie the browser keeps), with no tab:
//! Notion's own API (`/api/v3`), as its pages call it, at app.notion.com or www.notion.so, whichever holds the login. Notion
//! reads by POST too, so what changes something is told by the call, not the method: a read goes out at once, and a write
//! (`saveTransactions`) waits for the person's leave for the skill. The client (`notion_client.js`) is the skill's prelude:
//! finding pages, reading them as Markdown, reading a database's rows, and writing Markdown as blocks.

use serde_json::{Value, json};

use super::text::text_arg;
use super::{Ctx, Function, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "notion",
    global: "notion",
    sites: &["https://app.notion.com", "https://www.notion.so"],
    pages: &["www.notion.so", "notion.so", "app.notion.com"],
    sign_in: "https://www.notion.so/login",
    changes: Some("write to your Notion pages (add blocks, make pages, rename them)"),
    functions: &[Function { name: "__call", run: call }],
    prelude: include_str!("notion_client.js"),
};

/// The calls of Notion's API that only read, whatever their method. Any other call changes something.
const READS: &[&str] = &[
    "getSpaces",
    "search",
    "loadPageChunk",
    "loadCachedPageChunk",
    "syncRecordValues",
    "syncRecordValuesMain",
    "getRecordValues",
    "queryCollection",
    "loadUserContent",
    "getBacklinksForBlock",
    "getPublicPageData",
    "getVisibleUsers",
    "getUsersByEmail",
];

/// Whether a call of Notion's API only reads.
pub(super) fn reads(path: &str) -> bool {
    READS.contains(&path)
}

/// `notion.__call(origin, path, body, userId)`: one call of Notion's API, `{status, text}`. The client calls it; a call that
/// is no read waits for the person's leave.
fn call(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let origin = text_arg(args.first(), "the origin")?;
    let path = text_arg(args.get(1), "the call")?;
    if !path.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("{path:?} is not a call of Notion's API"));
    }
    if !reads(path) {
        ctx.change()?;
    }
    let body = match args.get(2) {
        None | Some(Value::Null) => "{}".to_string(),
        Some(Value::String(text)) => text.clone(),
        Some(value) => value.to_string(),
    };
    let user = args.get(3).and_then(Value::as_str).map(str::trim).unwrap_or_default();
    let mut headers = vec![("Content-Type", "application/json")];
    if !user.is_empty() {
        headers.push(("x-notion-active-user-header", user));
    }
    let reply = ctx.request("POST", &format!("{origin}/api/v3/{path}"), &headers, body)?;
    Ok(json!({"status": reply.status, "text": reply.text}))
}

#[cfg(test)]
mod tests;
