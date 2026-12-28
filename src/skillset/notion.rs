//! notion (`notion`): the person's Notion through their own login (the `token_v2` cookie the browser keeps), with no tab:
//! Notion's own API (`/api/v3`), as its pages call it, at app.notion.com or www.notion.so, whichever holds the login. Notion
//! reads by POST too, so what changes something is told by the call, not the method: a read goes out at once, and a write
//! (`saveTransactions`) waits for the person's leave for the skill. The client is the skill's prelude, in parts: `client.js` (the
//! workspaces, and a change sent once and looked at), `words.js` (Notion's text and Markdown), `read.js`, `write.js` (Markdown as
//! blocks, new pages), `edit.js` (what stands there changed, the trash, comments) and `database.js`.

use serde_json::{Value, json};

use super::text::text_arg;
use super::{Account, App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "notion",
    global: "notion",
    sites: &["https://app.notion.com", "https://www.notion.so"],
    pages: &["www.notion.so", "notion.so", "app.notion.com"],
    sign_in: "https://www.notion.so/login",
    changes: Some("write to your Notion (make and change pages and rows, comment, and put pages in the trash)"),
    functions: &[Function { name: "__call", run: call }],
    prelude: concat!(
        "(",
        include_str!("notion/client.js"),
        ")({ words: ",
        include_str!("notion/words.js"),
        ", read: ",
        include_str!("notion/read.js"),
        ", write: ",
        include_str!("notion/write.js"),
        ", edit: ",
        include_str!("notion/edit.js"),
        ", database: ",
        include_str!("notion/database.js"),
        " });"
    ),
    app: Some(App {
        title: "Notion",
        summary: "Find, read, write and change your pages and databases.",
        group: Group::SignedIn,
        category: Category::Work,
        icon: "https://www.notion.so/",
        signed_in: &[("https://www.notion.so/", "token_v2"), ("https://app.notion.com/", "token_v2")],
        account: Some(&ACCOUNT),
    }),
};

/// The call that names the workspaces signed in, for Settings > Connected Apps (`app.rs`).
static ACCOUNT: Account = Account { skill: &SKILL, run: spaces };

/// The names of the workspaces of every user signed in, from whichever address holds the login, as the client's
/// `listAccounts` finds them (`client.js`): none when neither address knows a login.
fn spaces(ctx: &mut Ctx<'_>) -> Result<Vec<String>, String> {
    let headers = [("Content-Type", "application/json")];
    for origin in SKILL.sites {
        let reply = ctx.request("POST", &format!("{origin}/api/v3/getSpaces"), &headers, "{}".into())?;
        if reply.status == 401 || reply.status == 403 {
            continue;
        }
        let users = reply.expect_ok("getSpaces")?.json()?;
        let mut names: Vec<String> = Vec::new();
        for user in users.as_object().into_iter().flat_map(|users| users.values()) {
            for space in user["space"].as_object().into_iter().flat_map(|spaces| spaces.values()) {
                let record = &space["value"];
                let value = if record.get("value").is_some() { &record["value"] } else { record };
                if let Some(name) = value["name"].as_str().map(str::trim).filter(|name| !name.is_empty())
                    && !names.iter().any(|known| known == name)
                {
                    names.push(name.to_string());
                }
            }
        }
        return Ok(names);
    }
    Ok(Vec::new())
}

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
/// is no read waits for the person's leave (`{notSent}`).
fn call(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let origin = text_arg(args.first(), "the origin")?;
    let path = text_arg(args.get(1), "the call")?;
    if !path.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("{path:?} is not a call of Notion's API"));
    }
    // A change that may not go out is told apart from one whose answer never came: nothing was sent.
    if !reads(path)
        && let Err(why) = ctx.change()
    {
        return Ok(json!({"status": 0, "notSent": why}));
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
