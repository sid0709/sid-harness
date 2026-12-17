//! slack (`slack`): the person's Slack workspaces through their own signed-in session, with no tab: the workspaces Slack keeps
//! in its page's storage, and Slack's Web API called as Slack's web app calls it, with the workspace's token, from a page of
//! app.slack.com the platform keeps out of sight (`slack_page.js`). The token never leaves that page. A call that reads goes
//! at once; one that changes something (a message posted, a reaction, a channel joined) waits for the person's leave.

use serde_json::{Value, json};

use super::ctx::parse_json;
use super::text::text_arg;
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "slack",
    global: "slack",
    sites: &["https://app.slack.com"],
    pages: &["app.slack.com", "*.slack.com"],
    sign_in: "https://slack.com/signin",
    changes: Some("post, edit and delete messages, react, and join or change channels in your Slack workspaces"),
    functions: &[Function { name: "listWorkspaces", run: list_workspaces }, Function { name: "__call", run: call }],
    prelude: include_str!("slack_client.js"),
    app: Some(App {
        title: "Slack",
        summary: "Read and post in your workspaces.",
        group: Group::SignedIn,
        category: Category::Chat,
        icon: "https://app.slack.com/",
        signed_in: &[("https://app.slack.com/", "d")],
        account: None,
    }),
};

const ORIGIN: &str = "https://app.slack.com";
/// A small file of the site: enough for its storage and its cookies.
const PATH: &str = "/robots.txt";
const PAGE: &str = include_str!("slack_page.js");

/// Methods the skill never calls: one that signs the person out, one that echoes what it is sent (the token with it), and the
/// administrators' and apps' own.
const REFUSED: &[&str] = &["auth.revoke", "api.test"];
const REFUSED_PREFIXES: &[&str] = &["admin.", "apps.", "oauth.", "rtm.", "migration."];

/// Whether a method of Slack's Web API only reads.
pub(super) fn reads(method: &str) -> bool {
    const ENDS: &[&str] = &[".list", ".history", ".info", ".replies", ".members", ".counts", ".getPresence", ".getPermalink", ".lookupByEmail", ".get"];
    method == "auth.test" || method.starts_with("search.") || ENDS.iter().any(|end| method.ends_with(end)) || method == "client.counts"
}

/// `slack.listWorkspaces()`: `{lastActiveTeamId, workspaces: [{teamId, name, url, slug, userId, iconUrl, status, isLastActive}]}`.
fn list_workspaces(ctx: &mut Ctx<'_>, _args: &[Value]) -> Result<Value, String> {
    ctx.in_page(ORIGIN, PATH, PAGE, json!({"op": "workspaces"}))
}

/// `slack.__call(teamId, method, args)`: one call of the Web API for a workspace (the last used when none is named), its answer
/// as Slack gives it. A call Slack answers with `ok: false` fails with Slack's own error.
fn call(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let team = args.first().and_then(Value::as_str).map(str::trim).unwrap_or_default();
    let method = text_arg(args.get(1), "the method (conversations.history)")?;
    if !method.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') || !method.contains('.') {
        return Err(format!("{method:?} is not a method of Slack's Web API"));
    }
    if REFUSED.contains(&method) || REFUSED_PREFIXES.iter().any(|prefix| method.starts_with(prefix)) {
        return Err(format!("{method} is not called by this skill"));
    }
    if !reads(method) {
        ctx.change()?;
    }
    let arguments = args.get(2).filter(|value| value.is_object()).cloned().unwrap_or_else(|| json!({}));
    let answer = ctx.in_page(ORIGIN, PATH, PAGE, json!({"op": "call", "teamId": team, "method": method, "args": arguments}))?;
    let status = answer.get("status").and_then(Value::as_u64).unwrap_or(0);
    let text = answer.get("text").and_then(Value::as_str).unwrap_or_default();
    if status == 429 {
        return Err(format!("{method}: Slack asks to slow down (HTTP 429): wait, then call again less often"));
    }
    let reply = parse_json(text).map_err(|error| format!("{method}: HTTP {status}: {error}"))?;
    if reply.get("ok").and_then(Value::as_bool) != Some(true) {
        let error = reply.get("error").and_then(Value::as_str).unwrap_or("it did not say ok");
        let needed = reply.get("needed").and_then(Value::as_str).map(|scope| format!(" (it needs {scope})")).unwrap_or_default();
        return Err(format!("{method}: {error}{needed}"));
    }
    Ok(reply)
}

#[cfg(test)]
mod tests;
