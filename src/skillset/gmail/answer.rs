//! `gmail.reply` and `gmail.forward`: an answer in its conversation, written into the box Gmail itself opens under the thread
//! (`gmail_compose.js`), so that Gmail makes the subject, the people and the mail it quotes. It is the person's to allow
//! (`Ctx::change`), and is not taken for done until the thread, read again from Gmail's print view, holds it.

use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::Ctx;
use super::super::text::addresses;
use super::view::{Message, Printed, Views};
use super::write::{COMPOSE, MOST_FILES, attach, squeeze};
use super::{ORIGIN, PAGE, given_thread, mailbox, subject_query, uid};

/// How long the thread is read again for the answer. Gmail holds a message back for up to thirty seconds, so that the person can
/// undo it.
const PROVE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 75 });
/// How often the box is asked for: Gmail fetches what it needs the first time, which may take longer than one call has.
const TRIES: u32 = 3;
/// How many letters of an answer tell it from another, and how much of a draft the page is told to know it by.
const TOLD: usize = 300;
const DRAFT: usize = 2_000;

/// `gmail.reply(uid, thread, body, {all, draft, files, cc, over})`.
pub(super) fn reply(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let given = Given::of(args, false)?;
    let how = if given.yes("all") { "all" } else { "reply" };
    answer(ctx, given, how)
}

/// `gmail.forward(uid, thread, to, body, {draft, files, cc, over})`.
pub(super) fn forward(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let given = Given::of(args, true)?;
    answer(ctx, given, "forward")
}

/// What a call gave, in whatever form: the account first or among the options, the rest in a row or by name.
struct Given {
    uid: u64,
    thread: Value,
    to: Value,
    body: String,
    opts: Value,
}

impl Given {
    fn of(args: &[Value], forward: bool) -> Result<Self, String> {
        let how = if forward { "gmail.forward(0, threadId, \"ana@example.com\", \"the words\", {draft, files, cc})" } else { "gmail.reply(0, threadId, \"the words\", {all, draft, files, cc})" };
        // The account stands first in every call of this skill; one that leaves it out begins with the thread.
        let account = args.first().is_some_and(|first| first.is_u64() || first.as_str().is_some_and(|text| text.len() < 3 && text.parse::<u64>().is_ok()));
        let mut rest = args[usize::from(account)..].iter();
        let first = rest.next().ok_or_else(|| format!("the thread is missing: {how}"))?;
        let named = first.get("thread").is_some();
        let opts = if named { first.clone() } else { args.last().filter(|last| last.is_object() && !std::ptr::eq(*last, first)).cloned().unwrap_or_default() };
        let thread = if named { first["thread"].clone() } else { first.clone() };
        let to = match (forward, named) {
            (true, false) => rest.next().filter(|to| !to.is_object()).cloned().unwrap_or_else(|| opts["to"].clone()),
            _ => opts["to"].clone(),
        };
        let body = if named { None } else { rest.next().and_then(Value::as_str) };
        let body = body.or_else(|| opts["body"].as_str()).unwrap_or_default().to_owned();
        if body.trim().is_empty() && !forward {
            return Err(format!("an answer needs words: {how}"));
        }
        let uid = if account { uid(args)? } else { uid(&[opts["uid"].clone()])? };
        Ok(Self { uid, thread, to, body, opts })
    }

    fn yes(&self, option: &str) -> bool {
        self.opts[option] == true
    }
}

/// The messages of a thread that begin with the words of an answer, by how they stand.
#[derive(Default, PartialEq, Eq)]
struct Holding {
    sent: usize,
    drafts: usize,
    /// Those the thread alone does not tell.
    unclear: usize,
}

/// How a message of a thread stands. Gmail's print view names a draft's people with a word more than a message's ("Draft To"), in any
/// language. The first message, which is never the draft of an answer, has the plain word, unless it named nobody or only a hidden
/// copy.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    Sent,
    Draft,
    Unclear,
}

fn stands(thread: &Printed, message: &Message) -> Stands {
    let label = thread.messages.first().map(|first| first.label.as_str()).unwrap_or_default();
    match &message.label {
        known if known == label => Stands::Sent,
        longer if !label.is_empty() && longer.contains(label) => Stands::Draft,
        _ => Stands::Unclear,
    }
}

/// Whether what a message says begins with `body`. Letters and numbers alone are compared, for a page draws spaces and signs its own way.
fn begins(message: &Message, body: &str) -> bool {
    let plain = |words: &str| words.chars().filter(|c| c.is_alphanumeric()).take(TOLD).collect::<String>();
    plain(&message.words).starts_with(&plain(body))
}

fn holding(thread: &Printed, body: &str) -> Holding {
    let mut found = Holding::default();
    for message in thread.messages.iter().skip(1).filter(|message| begins(message, body)) {
        match stands(thread, message) {
            Stands::Sent => found.sent += 1,
            Stands::Draft => found.drafts += 1,
            Stands::Unclear => found.unclear += 1,
        }
    }
    found
}

/// Why the draft that stands in the thread, with the very words of the answer, is another answer all the same: it passes the mail on
/// where a reply was asked for (Gmail's subject says so, in every language), or it goes to somebody who is neither of the conversation
/// nor asked for.
fn another(thread: &Printed, ready: &Value, how: &str, asked: &[&[String]]) -> Option<String> {
    let passed_on = |subject: &str| subject.trim_start().get(..4).is_some_and(|start| start.eq_ignore_ascii_case("fwd:"));
    let forward = how == "forward";
    let subject = ready["subject"].as_str().unwrap_or_default();
    let people = |field: &&str| ready[*field].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>();
    if passed_on(subject) != forward && !passed_on(&thread.subject) {
        return Some(format!("is {} to {}", if forward { "a reply" } else { "a forward" }, people(&"to").join(", ")));
    }
    let said: String = thread.messages.iter().filter(|message| stands(thread, message) != Stands::Draft).map(|message| message.text.to_lowercase()).collect();
    let known = |one: &str| asked.iter().any(|list| list.iter().any(|asked| asked.eq_ignore_ascii_case(one))) || (!forward && said.contains(&one.to_lowercase()));
    let strangers: Vec<&str> = ["to", "cc", "bcc"].iter().flat_map(people).filter(|one| !known(one)).collect();
    (!strangers.is_empty()).then(|| format!("goes to {}, who was not asked for", strangers.join(", ")))
}

/// The newest message of the thread that is no draft, by the id Gmail's list has for it.
fn newest(ctx: &mut Ctx<'_>, uid: u64, query: &str, ids: &[String]) -> Option<String> {
    let argument = json!({"op": "search", "uid": uid, "query": format!("{query} newer_than:3650d"), "offset": 0, "pageSize": 50, "marks": true});
    let found = ctx.in_page(ORIGIN, &mailbox(uid), PAGE, argument).ok()?;
    let is = |row: &Value, id: &str| row["legacyId"] == id || row["threadId"] == id;
    let row = found["results"].as_array()?.iter().find(|row| ids.iter().any(|id| is(row, id)))?;
    row["newest"].as_str().filter(|id| !id.is_empty()).map(str::to_owned)
}

fn answer(ctx: &mut Ctx<'_>, given: Given, how: &str) -> Result<Value, String> {
    let (uid, body, opts) = (given.uid, given.body.as_str(), &given.opts);
    let named = given_thread(Some(&given.thread))?;
    let (to, cc, bcc) = (addresses(Some(&given.to), "to")?, addresses(opts.get("cc"), "cc")?, addresses(opts.get("bcc"), "bcc")?);
    match (how, to.is_empty()) {
        ("forward", true) => return Err("a forward needs an address in to".into()),
        ("reply" | "all", false) => return Err("a reply goes to those of the conversation, and Gmail names them: leave to out (all: true answers everybody, cc adds people). To pass the mail on to somebody else use gmail.forward.".into()),
        _ => {}
    }
    let draft = given.yes("draft");
    let kind = if draft { "draft" } else { "send" };
    let not = if draft { "No draft was made" } else { "Nothing was sent" };
    ctx.change()?;
    let files = ctx.files(opts.get("files"), MOST_FILES).map_err(|why| format!("{not}: {why}"))?;

    let views = Views::of(ctx, uid)?;
    let before = views.thread(ctx, &named.id).map_err(|why| format!("{not}: the conversation could not be read ({why}). It may be another account's (googleAccounts.list), or gone."))?;
    let mut known = holding(&before, body);
    // A draft that stands there is the person's: it is given up when that is asked for, and is this answer when it holds its words.
    let over = given.yes("over");
    let standing: Vec<&Message> = before.messages.iter().skip(1).filter(|message| stands(&before, message) == Stands::Draft).collect();
    if let Some(other) = standing.iter().find(|draft| !over && (body.trim().is_empty() || !begins(draft, body))) {
        let says: String = squeeze(&other.words).chars().take(120).collect();
        return Err(format!("{not}: this conversation already holds a draft of an answer, which begins {says:?}. To throw it away and write this one, call again with over: true."));
    }
    if over {
        known.drafts = 0;
    }
    // The words the page knows a standing draft by, those of any message that may be one.
    let drafts: Vec<String> = before.messages.iter().skip(1).filter(|message| stands(&before, message) != Stands::Sent).map(|message| message.words.chars().take(DRAFT).collect()).collect();
    let query = format!("in:anywhere {}", subject_query(&before.subject));
    let mut argument = json!({
        "op": "ready", "kind": kind, "answer": how, "uid": uid, "thread": named.id, "ids": named.ids, "query": query,
        "over": over, "standing": !standing.is_empty(), "drafts": drafts, "first": true, "to": to, "cc": cc, "bcc": bcc, "body": body,
    });
    let path = mailbox(uid);
    let mut ready = ctx.in_page(ORIGIN, &path, COMPOSE, argument.clone());
    argument["first"] = json!(false);
    for _ in 1..TRIES {
        // Nothing is written yet, so what was late may be asked for again.
        if !ready.as_ref().is_err_and(|why| why.contains("yet.") || why.contains("did not show")) {
            break;
        }
        ready = ctx.in_page(ORIGIN, &path, COMPOSE, argument.clone());
    }
    let ready = ready?;
    if ready["stood"] == true
        && let Some(why) = another(&before, &ready, how, &[&to, &cc, &bcc])
    {
        return Err(format!("{not}: the draft that stands in this conversation has these words and {why}. To throw it away and write this one, call again with over: true."));
    }
    // From here on those Gmail named are the ones asked for: the page checks them once more before it sends.
    for field in ["to", "cc", "bcc", "subject"] {
        argument[field] = ready[field].clone();
    }
    let hex = ready["legacy"].as_str().filter(|id| !id.is_empty()).unwrap_or(&named.id).to_owned();
    attach(ctx, &path, &mut argument, &files, not)?;

    // From here the platform runs it once, whatever becomes of the page: a message may have gone out.
    argument["op"] = json!(kind);
    argument["singleDispatch"] = json!(true);
    let done = ctx.in_page(ORIGIN, &path, COMPOSE, argument.clone());
    let (page, already) = match &done {
        Ok(done) => (done["page"].as_str().unwrap_or_default().to_owned(), done["already"] == true),
        // Said by the page before it did anything.
        Err(error) if error.starts_with(not) => return Err(error.clone()),
        Err(error) => (error.clone(), false),
    };

    // The thread shows one more of these words than before, where it was to stand; what it leaves open, Gmail's list tells.
    let there = |ctx: &mut Ctx<'_>, now: &Holding| match draft {
        true if now.drafts > known.drafts || (already && now.drafts + now.unclear > 0) => true,
        false if now.sent > known.sent => true,
        _ if now.unclear > known.unclear => ready["newest"].as_str().is_some_and(|old| newest(ctx, uid, &query, &named.ids).is_some_and(|new| (new == old) == draft)),
        _ => false,
    };

    let mut why = String::from("the conversation does not show it");
    let from = Instant::now();
    for look in 0_u64.. {
        if look > 0 && from.elapsed() > PROVE {
            break;
        }
        thread::sleep(Duration::from_millis(400 + 400 * look.min(4)));
        if draft && look % 5 == 4 {
            let mut again = argument.clone();
            again["op"] = json!("again");
            let _ = ctx.in_page(ORIGIN, &path, COMPOSE, again);
        }
        match views.thread(ctx, &named.id) {
            Ok(thread) if there(ctx, &holding(&thread, body)) => {
                let mut message = done.as_ref().map(|done| done["holds"].clone()).unwrap_or_else(|_| json!({"to": argument["to"], "cc": argument["cc"], "subject": argument["subject"]}));
                // The mail that is passed on or quoted is no word of the answer.
                message["body"] = json!(body);
                let state = if draft { "kept as a draft in the conversation, not sent" } else { "sent in the conversation: Gmail shows it there" };
                let url = format!("{ORIGIN}{}#all/{hex}", mailbox(uid));
                return Ok(json!({"verified": true, "message": message, "state": state, "thread": hex, "messages": thread.messages.len(), "url": url}));
            }
            Ok(_) => why = "the conversation does not show it".into(),
            Err(error) => why = error,
        }
    }
    let page = squeeze(&page);
    Err(match draft {
        false => format!("Send was pressed, and it is not proved that the answer went out: {why}. The page said: {page}. Do not send it again before gmail.getThread({uid}, \"{hex}\") shows that it is not there."),
        true => format!("The answer was written, and it is not proved that Gmail kept it as a draft: {why}. {page}"),
    })
}

#[cfg(test)]
mod tests;
