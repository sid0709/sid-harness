//! google-gmail (`gmail`): the person's Gmail through their own signed-in session. Gmail's lists come from a Gmail page the
//! platform keeps out of sight for the run (`gmail_page.js` reads the rows it shows for a search); the mails themselves come
//! from Gmail's print view (`gmail/read.rs`). No tab opens, and nothing of the session leaves the page. Drafts are kept and
//! mail is sent on a page out of sight too (`gmail/write.rs`), with the person's leave; a reply is the person's tab's.

use serde_json::{Value, json};

use super::text::{encode, number_arg, text_arg};
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "gmail",
    global: "gmail",
    sites: &["https://mail.google.com"],
    pages: &["mail.google.com", "gmail.com", "www.gmail.com"],
    sign_in: "https://accounts.google.com/ServiceLogin?service=mail&continue=https://mail.google.com/mail/",
    changes: Some("save drafts and send mail from your Gmail"),
    functions: &[
        Function { name: "search", run: search },
        Function { name: "getInbox", run: get_inbox },
        Function { name: "read", run: read::read },
        Function { name: "getThread", run: get_thread },
        Function { name: "saveDraft", run: write::save_draft },
        Function { name: "send", run: write::send },
        Function { name: "composeUrl", run: compose_url },
        Function { name: "threadUrl", run: thread_url },
    ],
    prelude: "",
    app: Some(App {
        title: "Gmail",
        summary: "Search, read and send your mail.",
        group: Group::Google,
        category: Category::Google,
        icon: "https://mail.google.com/",
        signed_in: super::google_accounts::COOKIES,
        account: Some(&super::google_accounts::ACCOUNT),
    }),
};

const ORIGIN: &str = "https://mail.google.com";
/// The page script that reads Gmail's own page (`node --test` runs its tests beside it).
const PAGE: &str = include_str!("gmail_page.js");
/// Gmail shows this many threads a page unless the person chose another number.
const PAGE_SIZE: u64 = 50;

/// The account's number, the N of `/u/N/`.
fn uid(args: &[Value]) -> Result<u64, String> {
    match args.first() {
        Some(Value::String(text)) => text.trim().parse().map_err(|_| "uid must be the number of the account (googleAccounts.list)".to_string()),
        other => number_arg(other, "uid", 0),
    }
}

fn mailbox(uid: u64) -> String {
    format!("/mail/u/{uid}/")
}

/// The words a call searches for and its options, given as `(uid, "words", {…})` or as `(uid, {query: "words", …})`: a script writes
/// one as readily as the other.
fn asked(args: &[Value]) -> (Option<&Value>, &Value) {
    match args.get(1) {
        Some(opts @ Value::Object(_)) => (opts.get("query"), opts),
        words => (words, args.get(2).unwrap_or(&Value::Null)),
    }
}

/// `gmail.search(uid, query, {offset})`: the threads Gmail finds, as its list shows them.
fn search(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let (query, opts) = asked(args);
    let offset = number_arg(opts.get("offset"), "offset", 0)?;
    list(ctx, uid, text_arg(query, "the query")?, offset)
}

/// `gmail.getInbox(uid, offset)`: `search(uid, "in:inbox", {offset})`.
fn get_inbox(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let offset = number_arg(args.get(1), "offset", 0)?;
    list(ctx, uid, "in:inbox", offset)
}

fn list(ctx: &mut Ctx<'_>, uid: u64, query: &str, offset: u64) -> Result<Value, String> {
    let argument = json!({"op": "search", "uid": uid, "query": query, "offset": offset, "pageSize": PAGE_SIZE});
    let found = ctx.in_page(ORIGIN, &mailbox(uid), PAGE, argument)?;
    let results = found.get("results").and_then(Value::as_array).cloned().unwrap_or_default();
    let shown = results.len() as u64;
    let total = found.get("total").and_then(Value::as_u64);
    let has_more = found.get("hasMore").and_then(Value::as_bool).unwrap_or(shown >= PAGE_SIZE);
    Ok(json!({
        "results": results,
        "hasMore": has_more,
        "total": total.unwrap_or(offset + shown),
        "nextOffset": offset + shown,
    }))
}

/// `gmail.getThread(uid, threadId)`: every message of one thread, whole, as `gmail.read` gives them.
fn get_thread(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let thread = text_arg(args.get(1), "the threadId")?;
    read::read(ctx, &[json!(uid(args)?), json!({"ids": [thread], "each": u32::MAX, "last": u32::MAX})])
}

/// A thread's id as Gmail's print view takes it, `thread-f:<decimal>`, from that, from `#thread-f:…`, or from the hex id of
/// its address (`#inbox/18c…`).
pub(super) fn thread_id(given: &str) -> Result<String, String> {
    let given = given.trim().trim_start_matches('#');
    if let Some(number) = given.strip_prefix("thread-f:").or_else(|| given.strip_prefix("thread-a:"))
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
    {
        return Ok(given.to_string());
    }
    if !given.is_empty() && given.len() <= 16 && given.chars().all(|c| c.is_ascii_hexdigit()) {
        let number = u64::from_str_radix(given, 16).map_err(|error| error.to_string())?;
        return Ok(format!("thread-f:{number}"));
    }
    Err(format!("{given:?} is not a thread's id: pass the legacyId gmail.search gave with it, or the threadId (thread-f:…) when it gave none"))
}

/// `gmail.composeUrl(uid, {to, cc, bcc, subject, body})`: the address of a compose window with these fields filled, for the
/// run to open (new_tab) and check before the person allows Send. Nothing is sent from here.
fn compose_url(_ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let opts = args.get(1).cloned().unwrap_or(Value::Null);
    let mut url = format!("{ORIGIN}/mail/u/{uid}/?view=cm&fs=1");
    for (field, name) in [("to", "to"), ("cc", "cc"), ("bcc", "bcc"), ("subject", "su"), ("body", "body")] {
        let value = match opts.get(field) {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","),
            Some(Value::String(text)) => text.clone(),
            _ => continue,
        };
        if !value.is_empty() {
            url.push_str(&format!("&{name}={}", encode(&value)));
        }
    }
    Ok(json!({ "url": url }))
}

/// `gmail.threadUrl(uid, threadId)`: the address of a thread in Gmail, to open (new_tab) and reply in.
fn thread_url(_ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let thread = thread_id(text_arg(args.get(1), "the threadId")?)?;
    let number: u64 = thread.split(':').nth(1).and_then(|n| n.parse().ok()).ok_or("the threadId has no number")?;
    Ok(json!({ "url": format!("{ORIGIN}/mail/u/{uid}/#all/{number:x}") }))
}

mod read;
mod write;

#[cfg(test)]
mod tests;
