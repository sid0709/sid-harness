//! `gmail.change`: threads sorted as a hand sorts them in Gmail's list (`gmail_change.js`): archived, put in the trash or back in the
//! inbox, marked read or unread, starred, labelled. It is the person's to allow (`Ctx::change`). Afterwards Gmail is asked for the
//! threads that stand as they were asked to stand, and only those it lists are said to be changed.

use std::thread;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::super::Ctx;
use super::view::Views;
use super::{Named, ORIGIN, given_thread, mailbox, subject_query, uid};

const CHANGE: &str = include_str!("../gmail_change.js");
/// How many threads are looked for in one list: their subjects make its search.
const AT_ONCE: usize = 10;
const MOST: usize = 50;
/// The looks at how the threads stand afterwards, and the time between two.
const LOOKS: u64 = 4;
const BETWEEN: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 1500 });
/// How a call is written, for one that is not.
const HOW: &str = "gmail.change(0, [\"18c…\"], {archive: true}): archive, trash or inbox: true; read or star: true or false; label or unlabel: \"name\"";
/// Gmail's own numbers for the buttons of its toolbar.
const READ: u64 = 1;
const UNREAD: u64 = 2;
const ARCHIVE: u64 = 7;
const INBOX: u64 = 8;
const TRASH: u64 = 10;

/// One thing done with the threads: what the page is told, what a search says of a thread it is done with, and how it is told.
struct Step {
    does: Value,
    /// None for a label, which the page is asked for once more.
    stands: Option<&'static str>,
    said: String,
}

fn steps(wanted: &Map<String, Value>) -> Result<Vec<Step>, String> {
    let yes = |names: &[&str]| names.iter().find_map(|name| wanted.get(*name)).map(|value| value.as_bool().ok_or_else(|| format!("{names:?} is true or false: {HOW}"))).transpose();
    let press = |act: u64, stands, said: &str| Step { does: json!({"act": act}), stands: Some(stands), said: said.into() };
    let mut steps = Vec::new();
    let read = match (yes(&["read", "markRead"])?, yes(&["unread", "markUnread"])?) {
        (Some(read), _) => Some(read),
        (None, unread) => unread.map(|unread| !unread),
    };
    match read {
        Some(true) => steps.push(press(READ, "is:read", "marked as read")),
        Some(false) => steps.push(press(UNREAD, "is:unread", "marked as unread")),
        None => {}
    }
    let star = match (yes(&["star"])?, yes(&["unstar"])?) {
        (Some(star), _) => Some(star),
        (None, unstar) => unstar.map(|unstar| !unstar),
    };
    if let Some(on) = star {
        steps.push(Step { does: json!({"what": "star", "on": on}), stands: Some(if on { "is:starred" } else { "-is:starred" }), said: if on { "starred" } else { "without a star" }.into() });
    }
    for (names, on) in [(["label", "addLabel"], true), (["unlabel", "removeLabel"], false)] {
        let given = names.iter().find_map(|name| wanted.get(*name));
        let labels: Vec<&str> = match given {
            Some(Value::Array(labels)) => labels.iter().filter_map(Value::as_str).collect(),
            Some(Value::String(label)) => vec![label],
            None | Some(Value::Null) => Vec::new(),
            Some(_) => return Err(format!("a label is given by its name: {HOW}")),
        };
        for label in labels {
            steps.push(Step { does: json!({"label": label.trim(), "on": on}), stands: None, said: format!("{} the label {label:?}", if on { "with" } else { "without" }) });
        }
    }
    // Where they go comes last: the rest is done where they are.
    let (archive, trash, inbox) = (yes(&["archive"])? == Some(true), yes(&["trash", "delete"])? == Some(true), yes(&["inbox", "restore", "untrash", "unarchive"])? == Some(true));
    match (archive, trash, inbox) {
        (false, false, false) => {}
        (true, false, false) => steps.push(press(ARCHIVE, "-in:inbox", "archived")),
        (false, true, false) => steps.push(press(TRASH, "in:trash", "in the trash")),
        (false, false, true) => steps.push(press(INBOX, "in:inbox", "in the inbox")),
        _ => return Err(format!("a conversation goes to one place: {HOW}")),
    }
    if steps.is_empty() { Err(format!("say what is to be done: {HOW}")) } else { Ok(steps) }
}

/// `gmail.change(uid, threads, {archive, trash, inbox, read, star, label, unlabel})`.
pub(super) fn change(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let threads: Vec<Named> = match args.get(1) {
        Some(Value::Array(threads)) => threads.iter().map(|thread| given_thread(Some(thread))).collect::<Result<_, _>>()?,
        one => vec![given_thread(one).map_err(|why| format!("{why}. {HOW}"))?],
    };
    if threads.is_empty() || threads.len() > MOST {
        return Err(format!("one call changes 1 to {MOST} conversations: {} were given", threads.len()));
    }
    let empty = Map::new();
    let steps = steps(args.get(2).and_then(Value::as_object).unwrap_or(&empty))?;
    ctx.change()?;

    // The list is searched by the subjects: those a row did not bring come from the threads themselves.
    let unknown: Vec<String> = threads.iter().filter(|thread| thread.subject.is_none()).map(|thread| thread.id.clone()).collect();
    let mut read = Vec::new();
    if !unknown.is_empty() {
        read = Views::of(ctx, uid)?.threads(ctx, &unknown)?;
    }
    let mut read = read.into_iter();
    let mut known: Vec<(&Named, String)> = Vec::new();
    let mut left: Vec<Value> = Vec::new();
    for thread in &threads {
        match thread.subject.clone().map(Ok).or_else(|| read.next().map(|printed| printed.map(|printed| printed.subject))) {
            Some(Ok(subject)) => known.push((thread, subject)),
            why => left.push(json!({"thread": thread.id, "why": why.and_then(Result::err).unwrap_or_else(|| "Gmail gave no such conversation".into())})),
        }
    }
    let mut done: Vec<Value> = Vec::new();
    for some in known.chunks(AT_ONCE) {
        match sort(ctx, uid, some, &steps) {
            Ok(stand) => {
                for ((thread, subject), stands) in some.iter().zip(stand) {
                    match stands {
                        true => done.push(json!(subject)),
                        false => left.push(json!({"thread": thread.id, "subject": subject, "why": "Gmail does not list it as changed"})),
                    }
                }
            }
            Err(why) => left.extend(some.iter().map(|(thread, subject)| json!({"thread": thread.id, "subject": subject, "why": why}))),
        }
    }
    let state = steps.iter().map(|step| step.said.as_str()).collect::<Vec<_>>().join(", ");
    if done.is_empty() {
        let why = left.first().and_then(|one| one["why"].as_str()).unwrap_or_default().to_owned();
        return Err(format!("no conversation is proved to be {state}: {why}. Look with gmail.search before it is done again."));
    }
    let mut told = json!({"verified": left.is_empty(), "state": state, "conversations": done});
    if !left.is_empty() {
        told["notDone"] = json!(left);
    }
    Ok(told)
}

/// Does the steps with these threads, all at once, and says which of them Gmail lists as they were to stand.
fn sort(ctx: &mut Ctx<'_>, uid: u64, threads: &[(&Named, String)], steps: &[Step]) -> Result<Vec<bool>, String> {
    let mut subjects: Vec<String> = threads.iter().map(|(_, subject)| subject_query(subject)).collect();
    subjects.sort();
    subjects.dedup();
    let subjects = if subjects.len() == 1 { subjects.remove(0) } else { format!("{{{}}}", subjects.join(" ")) };
    let ids: Vec<&Vec<String>> = threads.iter().map(|(thread, _)| &thread.ids).collect();
    let mut page = |op: &str, query: String, does: &Value| {
        let mut argument = json!({"op": op, "uid": uid, "threads": ids, "query": query});
        for (name, value) in does.as_object().into_iter().flatten() {
            argument[name.as_str()] = value.clone();
        }
        argument["singleDispatch"] = json!(op == "do");
        ctx.in_page(ORIGIN, &mailbox(uid), CHANGE, argument)
    };
    for step in steps {
        page("do", format!("in:anywhere {subjects}"), &step.does)?;
    }
    // Gmail's own search says how they stand. The days make each look a search of its own: the same one would show the old list.
    let stands: Vec<&str> = steps.iter().filter_map(|step| step.stands).collect();
    let mut stand = vec![false; threads.len()];
    for look in 0..LOOKS {
        if look > 0 {
            thread::sleep(BETWEEN);
        }
        let found = page("look", format!("in:anywhere {} {subjects} newer_than:{}d", stands.join(" "), 9000 - look), &Value::Null)?;
        for (at, row) in found["threads"].as_array().into_iter().flatten().enumerate().take(stand.len()) {
            stand[at] = !row.is_null();
        }
        if stand.iter().all(|stands| *stands) {
            break;
        }
    }
    // A label stands when there is nothing left to do for it.
    for step in steps.iter().filter(|step| step.stands.is_none()) {
        let again = page("do", format!("in:anywhere {} {subjects} newer_than:8000d", stands.join(" ")), &step.does)?;
        if again["done"] == true {
            return Err("Gmail did not keep the label at the first try, and it was given once more: look at the conversation".into());
        }
    }
    Ok(stand)
}

#[cfg(test)]
mod tests;
