//! `gmail.read`: whole mails, as text a person would read. The threads are the ones Gmail lists for a search, or those named; each comes
//! from Gmail's print view of it (`view.rs`). The skill's text gave this as a script to copy until 2026-12-28, when a run copied one
//! sign of it wrong and read the mail in a tab. `gmail.saveFile` keeps a file that hangs on a mail among those of the chat.

use serde_json::{Value, json};

use super::view::Views;
use super::{ORIGIN, asked, given_thread, list, mailbox, uid};
use crate::skillset::Ctx;
use crate::skillset::text::{number_arg, text_arg};

/// The most a file of a mail may hold to be brought through a page.
const MOST_FILE: u64 = 20_000_000;

/// `gmail.read(uid, {query, count, ids, each, last})`: the newest `last` messages of each thread, `each` characters of every one.
pub(super) fn read(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let (query, opts) = asked(args);
    let number = |name: &str, usual: u64| number_arg(opts.get(name), name, usual).map(|n| n as usize);
    let (count, each, last) = (number("count", 10)?, number("each", 1200)?, number("last", 3)?);
    let query = query.and_then(Value::as_str).map(str::trim).filter(|query| !query.is_empty()).unwrap_or("in:inbox");
    let threads = match opts.get("ids").and_then(Value::as_array).filter(|ids| !ids.is_empty()) {
        Some(ids) => ids.iter().map(|id| Ok(json!({"threadId": given_thread(Some(id))?.id}))).collect::<Result<Vec<_>, String>>()?,
        None => found(ctx, uid, query, count)?,
    };
    if threads.is_empty() {
        return Ok(json!(format!("No mail found for {query}")));
    }
    let views = Views::of(ctx, uid)?;
    let id = |thread: &Value| thread["threadId"].as_str().unwrap_or("").to_string();
    let ids: Vec<String> = threads.iter().map(id).collect();
    let mut read = 0;
    let mut out = String::new();
    for (at, (thread, printed)) in threads.iter().zip(views.threads(ctx, &ids)?).enumerate() {
        // The id that every call takes: a thread the person began has one of another kind beside it.
        let known = thread["legacyId"].as_str().map_or_else(|| id(thread), str::to_string);
        let unread = if thread["isUnread"] == true { ", unread" } else { "" };
        let subject = |printed: &str| thread["subject"].as_str().map_or_else(|| printed.to_string(), str::to_string);
        let printed = match printed {
            Ok(printed) => printed,
            Err(why) => {
                out.push_str(&format!("\n\n== {}. {} ({known}{unread})\nNOT READ: {why}. Gmail's list shows of it: {}", at + 1, subject(""), thread["snippet"].as_str().unwrap_or("nothing")));
                continue;
            }
        };
        read += 1;
        let messages = &printed.messages;
        out.push_str(&format!("\n\n== {}. {} ({known}{unread}, messages: {})", at + 1, subject(&printed.subject), messages.len()));
        for (at, message) in messages.iter().enumerate().rev().take(last.max(1)) {
            out.push_str(&format!("\n-- message {}\n{}", at + 1, cut(&message.text, each)));
            if !message.files.is_empty() {
                let files: Vec<String> = message.files.iter().map(|file| format!("{} ({})", file.name, file.size)).collect();
                out.push_str(&format!("\n[attached: {}]", files.join(", ")));
            }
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

/// The first `each` characters of a message, saying what is left when there is more.
fn cut(message: &str, each: usize) -> String {
    match message.char_indices().nth(each) {
        Some((at, _)) => format!("{}\n[cut here, {} more characters: each says how many are given]", message[..at].trim_end(), message[at..].chars().count()),
        None => message.to_string(),
    }
}

/// Reads a file where Gmail gives it, and hands it back in base64.
const FETCH: &str = r#"async (argument) => {
  if (location.hostname !== 'mail.google.com') return { signedOut: `Gmail sent its page to ${location.hostname}, as it does with no Google login` };
  const response = await fetch(argument.path, { credentials: 'include', cache: 'no-store' }).catch(() => ({ status: 'no answer', headers: new Headers() }));
  if (!response.ok || !(response.headers.get('content-disposition') || '').startsWith('attachment')) return { failed: `Gmail did not give the file (${response.status})` };
  const file = await response.blob();
  if (file.size > argument.most) return { failed: `the file is too large to be brought this way: ${Math.ceil(file.size / 1e6)} MB` };
  const data = await new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(',')[1] || '');
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
  return { data, bytes: file.size };
}"#;

/// `gmail.saveFile(uid, thread, name)`: a file that hangs on a mail of the thread, kept among the files of the chat. Without a name,
/// every file of its newest message that has any.
pub(super) fn save_file(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let thread = given_thread(args.get(1))?;
    let name = args.get(2).filter(|name| !name.is_null()).map(|name| text_arg(Some(name), "the file's name")).transpose()?;
    let printed = Views::of(ctx, uid)?.thread(ctx, &thread.id)?;
    let all: Vec<_> = printed.messages.iter().rev().flat_map(|message| &message.files).collect();
    let chosen = match name {
        Some(name) => all.iter().find(|file| file.name.eq_ignore_ascii_case(name.trim())).map(|file| vec![(*file).clone()]).unwrap_or_default(),
        None => printed.messages.iter().rev().map(|message| message.files.clone()).find(|files| !files.is_empty()).unwrap_or_default(),
    };
    if chosen.is_empty() {
        let names: Vec<&str> = all.iter().map(|file| file.name.as_str()).collect();
        return Err(match names.is_empty() {
            true => "no file hangs on this conversation".into(),
            false => format!("no file of this conversation has that name. Its files: {}", names.join(", ")),
        });
    }
    let mut kept = Vec::new();
    for file in chosen {
        let argument = json!({"path": format!("{}{}", mailbox(uid), file.path), "most": MOST_FILE});
        let got = ctx.in_page(ORIGIN, "/robots.txt", FETCH, argument).map_err(|why| format!("{}: {why}", file.name))?;
        let name = ctx.keep_file(&file.name, got["data"].as_str().unwrap_or_default(), &format!("from the mail \"{}\"", printed.subject))?;
        kept.push(json!({"file": name, "bytes": got["bytes"]}));
    }
    Ok(json!({"verified": true, "files": kept, "from": printed.subject}))
}
