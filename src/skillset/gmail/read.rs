//! `gmail.read`: whole mails, as text a person would read. The threads are the ones Gmail lists for a search, or those named; each comes
//! from Gmail's print view of it, a plain page that holds every message whole, fetched with the person's login and no page. The
//! skill's text gave this as a script to copy until 2026-12-28, when a run copied one sign of it wrong and read the mail in a tab.

use serde_json::{Value, json};

use super::{ORIGIN, list, mailbox, thread_id, uid};
use crate::skillset::text::{encode, number_arg};
use crate::skillset::{Ctx, google_accounts};
use crate::work::words_of_html;

/// What Gmail's print view begins each message's table with.
const MESSAGE: &str = "class=\"message\"";
/// An address longer than this in a message is told as one, not written out: a mail made by a program is half of them.
const LONG_ADDRESS: usize = 60;

/// `gmail.read(uid, {query, count, ids, each, last})`: the newest `last` messages of each thread, `each` characters of every one.
pub(super) fn read(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let opts = args.get(1).cloned().unwrap_or(Value::Null);
    let number = |name: &str, usual: u64| number_arg(opts.get(name), name, usual).map(|n| n as usize);
    let (count, each, last) = (number("count", 10)?, number("each", 1200)?, number("last", 3)?);
    let query = opts.get("query").and_then(Value::as_str).map(str::trim).filter(|query| !query.is_empty()).unwrap_or("in:inbox");
    let threads = match opts.get("ids").and_then(Value::as_array).filter(|ids| !ids.is_empty()) {
        Some(ids) => ids.iter().map(|id| Ok(json!({"threadId": thread_id(id.as_str().unwrap_or(""))?}))).collect::<Result<Vec<_>, String>>()?,
        None => found(ctx, uid, query, count)?,
    };
    if threads.is_empty() {
        return Ok(json!(format!("No mail found for {query}")));
    }
    let home = format!("{ORIGIN}{}", mailbox(uid));
    let page = ctx.get(&home)?.expect_ok("Gmail")?;
    let Some(key) = key(&page.text) else {
        return Err(match google_accounts::signed_out(ctx, Some(uid)) {
            Some(signed_out) => ctx.signed_out(&format!("Gmail did not open: {signed_out}")),
            None => format!("Gmail's page for uid {uid} did not hold what its print view asks for ({} characters came)", page.text.len()),
        });
    };
    let id = |thread: &Value| thread["threadId"].as_str().unwrap_or("").to_string();
    let addresses: Vec<String> = threads.iter().map(|thread| format!("{home}?ik={key}&view=pt&search=all&permthid={}", encode(&id(thread)))).collect();
    let mut read = 0;
    let mut out = String::new();
    for (at, (thread, printed)) in threads.iter().zip(ctx.get_all(&addresses)?).enumerate() {
        let (html, why) = match printed {
            Ok(reply) => (reply.text, format!("Gmail answered HTTP {}", reply.status)),
            // The address holds the key, which is the account's and no word of a mail.
            Err(why) => (String::new(), why.replace(key, "…")),
        };
        let messages = messages(&html);
        let subject = thread["subject"].as_str().map(str::to_string).unwrap_or_else(|| subject(&html));
        out.push_str(&format!("\n\n== {}. {subject} ({}{}", at + 1, id(thread), if thread["isUnread"] == true { ", unread" } else { "" }));
        if messages.is_empty() {
            out.push_str(&format!(")\nNOT READ: {why}. Gmail's list shows of it: {}", thread["snippet"].as_str().unwrap_or("nothing")));
            continue;
        }
        read += 1;
        out.push_str(&format!(", messages: {})", messages.len()));
        for (at, message) in messages.iter().enumerate().rev().take(last.max(1)) {
            out.push_str(&format!("\n-- message {}\n{}", at + 1, cut(message, each)));
        }
        if messages.len() > last.max(1) {
            out.push_str(&format!("\n[{} earlier messages: last says how many are given]", messages.len() - last.max(1)));
        }
    }
    Ok(json!(format!("READ {read} of {} threads, uid {uid}{out}", threads.len())))
}

/// The first `count` threads Gmail lists for a search, over as many of its pages as they take.
fn found(ctx: &mut Ctx<'_>, uid: u64, query: &str, count: usize) -> Result<Vec<Value>, String> {
    let mut threads: Vec<Value> = Vec::new();
    while threads.len() < count {
        let page = list(ctx, uid, query, threads.len() as u64)?;
        let shown = page["results"].as_array().cloned().unwrap_or_default();
        let more = page["hasMore"] == true && !shown.is_empty();
        threads.extend(shown);
        if !more {
            break;
        }
    }
    threads.truncate(count);
    Ok(threads)
}

/// The account's key as Gmail's page holds it, which the print view asks for: beside the account's path in what the page sets
/// (`"/mail/u/0",2,"0a1b2c"`), else in one of its links.
fn key(page: &str) -> Option<&str> {
    fn hex(text: &str) -> Option<&str> {
        let end = text.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(text.len());
        (6..=16).contains(&end).then(|| &text[..end])
    }
    let set = page.match_indices("\"/mail/u/").find_map(|(at, mark)| {
        let rest = page[at + mark.len()..].trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix("\",")?;
        hex(rest.trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix(",\"")?)
    });
    set.or_else(|| ["?ik=", "&ik="].iter().find_map(|mark| page.match_indices(mark).find_map(|(at, _)| hex(&page[at + mark.len()..]))))
}

/// The subject a print view has in its title, after the mail's name (`Gmail - Lunch plans`, `Acme Mail - Lunch plans`).
fn subject(html: &str) -> String {
    let title = html.split_once("<title").and_then(|(_, rest)| rest.split_once('>')).and_then(|(_, rest)| rest.split_once('<')).map_or("", |(title, _)| title);
    let title = words_of_html(title);
    title.split_once(" - ").map_or(title.as_str(), |(_, subject)| subject).trim().to_string()
}

/// The messages of a print view, the oldest first: who sent each and when, to whom, and what it says.
fn messages(html: &str) -> Vec<String> {
    let starts: Vec<usize> = html.match_indices(MESSAGE).map(|(at, _)| at).collect();
    (0..starts.len())
        .map(|n| {
            // Up to the tag the next message begins with, and from the end of its own.
            let end = starts.get(n + 1).and_then(|next| html[..*next].rfind('<')).unwrap_or(html.len());
            let own = html[starts[n]..end.max(starts[n])].split_once('>').map_or("", |(_, rest)| rest);
            readable(&words_of_html(own))
        })
        .collect()
}

/// A message's words as lines to read: without the signs nobody sees, the cells that only lay a page out, and long addresses.
fn readable(words: &str) -> String {
    let unseen = |c: char| matches!(c, '\u{ad}' | '\u{34f}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}');
    let mut lines: Vec<String> = Vec::new();
    for line in words.lines() {
        let seen: String = line.chars().filter(|c| !unseen(*c)).collect();
        let cells: Vec<String> = seen.split('|').map(|cell| cell.split_whitespace().map(short).collect::<Vec<_>>().join(" ")).filter(|cell| !cell.is_empty()).collect();
        if !cells.is_empty() {
            lines.push(cells.join(" | "));
        }
    }
    lines.join("\n")
}

/// A word, with a long web address in it told as one.
fn short(word: &str) -> String {
    match ["https://", "http://"].iter().filter_map(|start| word.find(start)).min() {
        Some(at) if word[at..].chars().count() > LONG_ADDRESS => format!("{}[link]", &word[..at]),
        _ => word.to_string(),
    }
}

/// The first `each` characters of a message, saying what is left when there is more.
fn cut(message: &str, each: usize) -> String {
    match message.char_indices().nth(each) {
        Some((at, _)) => format!("{}\n[cut here, {} more characters: each says how many are given]", message[..at].trim_end(), message[at..].chars().count()),
        None => message.to_string(),
    }
}
