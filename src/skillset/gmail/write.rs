//! Writing mail with no tab: a draft kept, or a message sent, through Gmail's own compose page out of sight
//! (`gmail_compose.js`). Both are the person's to allow (`Ctx::change`), and neither is taken for done until Gmail's own list
//! shows a message that was not there before.

use std::collections::HashSet;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::Ctx;
use super::super::files::ChatFile;
use super::super::text::{addresses, encode};
use super::{ORIGIN, list, mailbox, uid};

pub(super) const COMPOSE: &str = include_str!("../gmail_compose.js");
/// The most the files of one message may hold in all. Gmail takes 25 MB, counted as they travel, and more only by way of Drive.
pub(super) const MOST_FILES: u64 = 18_000_000;
/// How long Gmail may take to have the files, and how long after the first try they are handed over again when none is on its way.
const UP: Duration = Duration::from_secs(150);
/// How long Gmail's list is asked for the new message. Gmail holds a message back for up to thirty seconds, so that the person
/// can undo it, and its page may bring what was written to the server only at its next round, a minute later.
const PROVE: Duration = Duration::from_secs(75);
/// The waits before the first looks at the list, in seconds; the last one goes for all that follow.
const WAITS: [u64; 6] = [0, 1, 1, 1, 2, 3];
/// The days the list is asked for before anything is written. Each later look asks for one less.
const DAYS: u32 = 90;
/// How often the list is asked for before anything is written: its first look sometimes comes before Gmail drew it.
const TRIES: u32 = 3;

/// `gmail.saveDraft(uid, {to, cc, bcc, subject, body, files})`.
pub(super) fn save_draft(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    write(ctx, args, "draft")
}

/// `gmail.send(uid, {to, cc, bcc, subject, body, files})`.
pub(super) fn send(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    write(ctx, args, "send")
}

pub(super) fn squeeze(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The threads Gmail lists for the subject, by their ids. The days make each look a search of its own: the same one again
/// would only show the list that is there.
fn listed(ctx: &mut Ctx<'_>, uid: u64, kind: &str, subject: &str, days: u32) -> Result<Vec<Value>, String> {
    let place = if kind == "send" { "sent" } else { "drafts" };
    let query = format!("in:{place} subject:\"{}\" newer_than:{days}d", subject.replace(['"', '\\'], " "));
    let found = list(ctx, uid, &query, 0)?;
    Ok(found["results"].as_array().into_iter().flatten().filter(|row| squeeze(row["subject"].as_str().unwrap_or_default()) == subject).cloned().collect())
}

/// Hands the message on Gmail's page its files, and waits until Gmail has every one: a message sent before would go without.
/// `argument` keeps their names, for the page to look for them once more before it sends.
pub(super) fn attach(ctx: &mut Ctx<'_>, path: &str, argument: &mut Value, files: &[ChatFile], not: &str) -> Result<(), String> {
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    argument["names"] = json!(names);
    if files.is_empty() {
        return Ok(());
    }
    let from = Instant::now();
    let mut there: Vec<String> = Vec::new();
    while from.elapsed() < UP {
        // Those that are neither up nor on their way: all of them at first, and later one that Gmail lost.
        let left: Vec<Value> = files.iter().filter(|file| !there.contains(&squeeze(&file.name))).map(ChatFile::for_page).collect();
        if !left.is_empty() {
            let mut hand = argument.clone();
            hand["op"] = json!("attach");
            hand["files"] = json!(left);
            hand["singleDispatch"] = json!(true);
            ctx.in_page(ORIGIN, path, COMPOSE, hand)?;
        }
        let mut look = argument.clone();
        look["op"] = json!("attached");
        let found = ctx.in_page(ORIGIN, path, COMPOSE, look)?;
        if found["all"] == true {
            return Ok(());
        }
        there = found["there"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
    }
    Err(format!("{not}: Gmail did not have {} after {} seconds.", names.join(", "), UP.as_secs()))
}

fn write(ctx: &mut Ctx<'_>, args: &[Value], kind: &str) -> Result<Value, String> {
    let uid = uid(args)?;
    let opts = args.get(1).cloned().unwrap_or(Value::Null);
    let words = |field: &str| opts.get(field).and_then(Value::as_str).unwrap_or_default().to_string();
    let (subject, body) = (squeeze(&words("subject")), words("body"));
    let (to, cc, bcc) = (addresses(opts.get("to"), "to")?, addresses(opts.get("cc"), "cc")?, addresses(opts.get("bcc"), "bcc")?);
    if subject.is_empty() || body.trim().is_empty() {
        return Err("a message needs a subject and a body".into());
    }
    if to.is_empty() && (kind == "send" || !cc.is_empty() || !bcc.is_empty()) {
        return Err("a message needs an address in to".into());
    }
    ctx.change()?;
    let not = if kind == "send" { "Nothing was sent" } else { "No draft was made" };
    let files = ctx.files(opts.get("files"), MOST_FILES).map_err(|why| format!("{not}: {why}"))?;

    // What Gmail lists already, so that the new message is told from an old one with the same subject.
    let mut before = listed(ctx, uid, kind, &subject, DAYS);
    for _ in 1..TRIES {
        if before.is_ok() {
            break;
        }
        before = listed(ctx, uid, kind, &subject, DAYS);
    }
    let before: HashSet<String> = match before {
        Ok(rows) => rows.iter().filter_map(|row| row["threadId"].as_str()).map(str::to_string).collect(),
        Err(error) if error.starts_with("Gmail") => return Err(format!("{not}: whether it worked could not be checked afterwards. {error}")),
        Err(error) => return Err(error),
    };

    // The text goes in on the page, not in its address. The mark gives each message a page of its own.
    let mark = body.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    let mut path = format!("{}?view=cm&fs=1&su={}&sidm={mark:x}", mailbox(uid), encode(&subject));
    // One message with other files is another message.
    for file in &files {
        path.push_str(&format!("-{:x}", file.bytes));
    }
    for (name, people) in [("to", &to), ("cc", &cc), ("bcc", &bcc)] {
        if !people.is_empty() {
            path.push_str(&format!("&{name}={}", encode(&people.join(","))));
        }
    }
    let mut argument = json!({"op": "ready", "kind": kind, "uid": uid, "to": to, "cc": cc, "bcc": bcc, "subject": subject, "body": body});
    ctx.in_page(ORIGIN, &path, COMPOSE, argument.clone())?;
    attach(ctx, &path, &mut argument, &files, not)?;

    // From here the platform runs it once, whatever becomes of the page: a message may have gone out.
    let mut again = argument.clone();
    again["op"] = json!("again");
    argument["op"] = json!(kind);
    argument["singleDispatch"] = json!(true);
    let unsure = "Do not send it again before gmail.search(uid, \"in:sent\") shows that it is not there";
    let done = ctx.in_page(ORIGIN, &path, COMPOSE, argument);
    let (left, page, already) = match &done {
        Ok(done) => (done["left"] == true, done["page"].as_str().unwrap_or_default().to_string(), done["already"] == true),
        // Said by the page before it did anything.
        Err(error) if error.starts_with(not) => return Err(error.clone()),
        Err(error) => (true, error.clone(), false),
    };

    let mut why = String::from("Gmail's list does not show it");
    let from = Instant::now();
    for look in 0..DAYS - 1 {
        if look > 0 && from.elapsed() > PROVE {
            break;
        }
        thread::sleep(Duration::from_secs(WAITS[(look as usize).min(WAITS.len() - 1)]));
        // A draft that is not there after some looks is saved once more, which brings it to the server at once.
        if kind == "draft" && look % 5 == 4 {
            let mut again = again.clone();
            again["singleDispatch"] = json!(true);
            let _ = ctx.in_page(ORIGIN, &path, COMPOSE, again);
        }
        match listed(ctx, uid, kind, &subject, DAYS - 1 - look) {
            Ok(rows) => {
                let new = rows.iter().find(|row| already || row["threadId"].as_str().is_some_and(|id| !before.contains(id)));
                if let Some(row) = new {
                    let url = row["legacyId"].as_str().map(|id| format!("{ORIGIN}{}#all/{id}", mailbox(uid)));
                    let state = if kind == "send" { "sent: Gmail lists it under Sent" } else { "kept as a draft, not sent: Gmail lists it under Drafts" };
                    let holds = done.as_ref().map(|done| done["holds"].clone()).unwrap_or_default();
                    return Ok(json!({"verified": true, "message": holds, "state": state, "threadId": row["threadId"], "timestamp": row["timestamp"], "url": url}));
                }
                why = "Gmail's list does not show it".into();
            }
            Err(error) => why = error,
        }
    }
    Err(match (kind, left) {
        ("send", true) => format!("Send was pressed, and it is not proved that the message went out: {why}. The page said: {page}. {unsure}."),
        ("send", false) => format!("Send was pressed, but Gmail's page still shows the message, so it most likely did not go out: {why}. The page said: {page}. {unsure}."),
        _ => {
            let kept = done.is_ok_and(|done| done["kept"] == true);
            format!("The draft was written, and Gmail {}: {why}. {page}", if kept { "said that it saved it, but it is not proved" } else { "did not say that it saved it" })
        }
    })
}
