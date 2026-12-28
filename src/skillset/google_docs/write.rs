//! Google Docs made and changed with no tab. A new document is made of Markdown by Drive's own service, which gives it the
//! document's own headings, lists and tables. One that is there is changed in Docs' own editor, on a page out of sight
//! (`editor.js`). Both are the person's to allow (`Ctx::change`), and neither is said to be done before the document, exported
//! afresh, shows it.

use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::Ctx;
use super::super::google_drive::WEB_KEY;
use super::super::google_service::{Ask, Service};
use super::super::sign_in::heard;
use super::super::text::{encode, number_arg, query_value, text_arg};
use super::looks::{blocks, formatted};
use super::{BUSY, Doc, address, doc_of, exported};
use crate::browse::markdown::{spaced, written};

const ORIGIN: &str = "https://docs.google.com";
const EDITOR: &str = include_str!("editor.js");
/// The waits before the looks at the saved document, in milliseconds. Google gives few exports in a short time, so they are few.
const LOOKS: [u64; 5] = [100, 1200, 2500, 4000, 6000];
/// How a document that could not be read again is spoken of.
const UNREAD: &str = "it could not be read again";
/// The most changed lines a script is told, and the longest document it is given whole beside them, in characters.
const TOLD: usize = 40;
const WHOLE: usize = 6000;

/// Drive's service as it takes a new file, asked from a page of Docs' with Drive's key.
static SERVICE: Service = Service {
    origin: ORIGIN,
    base: "https://clients6.google.com/upload/drive/v2internal",
    key: WEB_KEY,
    app: "https://drive.google.com/drive/u/{uid}/my-drive",
    found: Mutex::new(None),
};

/// `googleDocs.create(title, markdown, uid)`: a new document, with the text in Docs' own headings, lists and tables. The last
/// argument may be `{uid, folder}`, the folder by its id.
pub(super) fn create(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let title = text_arg(args.first(), "the document's title")?;
    let text = match args.get(1) {
        None | Some(Value::Null) => "",
        Some(text) => text.as_str().ok_or("give the document's text as Markdown")?,
    };
    let (uid, folder) = match args.get(2) {
        Some(Value::Object(options)) => (options.get("uid"), options.get("folder").and_then(Value::as_str)),
        uid => (uid, None),
    };
    let uid = number_arg(uid, "uid", 0)?;
    ctx.change()?;
    let mut about = json!({"title": title, "mimeType": "application/vnd.google-apps.document"});
    if let Some(folder) = folder {
        about["parents"] = json!([{"id": folder}]);
    }
    // The line between the parts must stand in neither of them.
    let line = (0..).map(|n| format!("sid-part-{n}")).find(|line| !text.contains(line.as_str())).unwrap_or_default();
    let body = format!("--{line}\r\ncontent-type: application/json; charset=UTF-8\r\n\r\n{about}\r\n--{line}\r\ncontent-type: text/markdown; charset=UTF-8\r\n\r\n{}\r\n--{line}--", spaced(text));
    let ask = Ask { uid, method: "POST", path: "/files?uploadType=multipart&convert=true&supportsAllDrives=true&fields=id", body: Some((&format!("multipart/related; boundary={line}"), body)), own_zone: None };
    let reply = SERVICE.ask(ctx, &ask).map_err(|why| match heard(&why) {
        Some(_) => why,
        None => format!("It is not sure that the document was made: {why} Look with googleDrive.search before you make it again."),
    })?;
    if !reply.ok() {
        return Err(SERVICE.refusal(ctx, uid, "Google did not make the document", &reply));
    }
    let made = reply.json()?;
    let doc = Doc { id: made["id"].as_str().ok_or("Google made the document and did not say which it is: look with googleDrive.recent")?.to_string(), uid: Some(uid) };
    let url = address("document", &doc, "edit");
    let written = written(text);
    let lines: Vec<String> = written.pieces.into_iter().chain(written.tables.into_iter().flatten().flatten()).map(|line| squeeze(&line)).filter(|line| !line.is_empty()).collect();
    match shows(ctx, &doc, "", &lines, None, &LOOKS[..3]) {
        Ok(saved) => Ok(json!({"verified": true, "docId": doc.id, "title": title, "url": url, "saved": whole(&saved)})),
        // Google made it and named it: that it gives no export for the moment is no reason to doubt that it is there.
        Err(why) if why.starts_with(UNREAD) => Ok(json!({"verified": true, "docId": doc.id, "title": title, "url": url, "saved": "Google made the document of this text. It gave no copy of it to read back for the moment."})),
        Err(why) => Err(format!("The document was made ({url}), but {why}. Read it with googleDocs.getDocumentText and put right what is missing with googleDocs.edit: do not make it again.")),
    }
}

/// `googleDocs.edit(document, changes, {suggest})`: the changes one after the other, all of them or none. Each is
/// `{find, replace, all}`, `{after, insert}`, `{before, insert}`, `{append}` or `{find, style, all}`.
pub(super) fn edit(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let doc = doc_of(args.first(), "document")?;
    let tab = args.first().and_then(Value::as_str).and_then(|address| query_value(address, "tab"));
    let changes: Vec<&Value> = match args.get(1) {
        Some(Value::Array(all)) => all.iter().collect(),
        Some(one @ Value::Object(_)) => vec![one],
        _ => Vec::new(),
    };
    if changes.is_empty() {
        return Err(format!("say what to change. {SHAPES}"));
    }
    // What is wrong in the call is said before the person is asked for anything.
    let blocks_come = changes.iter().map(|change| Ok(asked(change, "")?.1)).collect::<Result<Vec<bool>, String>>()?.contains(&true);
    let suggest = args.get(2).is_some_and(|options| options["suggest"] == true);
    ctx.change()?;

    // What the document says and how it looks, from its export. Neither is worth a wait when Google gives none for the moment: the
    // editor has the text itself, and blocks have the looks of a new document.
    let mut told = |format: &str| exported(ctx, &doc, format, tab.as_deref(), &[0]).or_else(|why| if why.starts_with(BUSY) { Ok(String::new()) } else { Err(why) });
    let before = pictureless(&told("md")?);
    let looks = if blocks_come { told("html")? } else { String::new() };
    let edits = changes.iter().map(|change| Ok(asked(change, &looks)?.0)).collect::<Result<Vec<Value>, String>>()?;
    let last = before.lines().rev().map(plainly).find(|line| !line.is_empty()).unwrap_or_default();
    let last = last.split(' ').rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ");
    let part = tab.as_deref().map(|tab| format!("?tab={}", encode(tab))).unwrap_or_default();
    let url = format!("{}{part}", address("document", &doc, "edit"));
    let argument = json!({"singleDispatch": true, "suggest": suggest, "last": last, "edits": edits.clone()});
    let done = ctx.in_page(ORIGIN, &url[ORIGIN.len()..], EDITOR, argument).map_err(|why| match why.starts_with("Nothing was changed") || why.starts_with("The document may") || heard(&why).is_some() {
        true => why,
        false => format!("It is not sure whether the document was changed: {why} Read it before anything else."),
    })?;

    let lines: Vec<String> = done["lines"].as_array().into_iter().flatten().filter_map(Value::as_str).map(squeeze).collect();
    // Docs' server took the changes, or a fresh export shows them.
    let saved = if done["kept"] == true {
        shows(ctx, &doc, &before, &lines, tab.as_deref(), &LOOKS[..1]).unwrap_or_else(|_| done["text"].as_str().unwrap_or_default().to_string())
    } else {
        shows(ctx, &doc, &before, &lines, tab.as_deref(), &LOOKS).map_err(|why| format!("Docs' editor took the changes, but {why}. Read the document before you change it again."))?
    };
    let mut answer = json!({"verified": true, "url": url, "changes": done["changes"], "lines": lines.iter().take(TOLD).collect::<Vec<_>>(), "saved": whole(&saved)});
    // Docs' toolbar said so of the words when they were selected: an underline, say, is in no export.
    let styled: Vec<String> = edits.iter().filter(|edit| edit["op"] == "dress").map(|edit| format!("{} is {} now", edit["find"], edit["styles"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(" and "))).collect();
    if !styled.is_empty() {
        answer["styled"] = json!(styled);
    }
    if suggest {
        answer["state"] = json!("suggested: the changes stand in the document for its people to accept");
    }
    Ok(answer)
}

const SHAPES: &str = "A change is {find: \"words there\", replace: \"words\", all: true for every place}, {after: \"words of a paragraph\", insert: \"Markdown\"}, {before: …, insert: …}, {append: \"Markdown\"} or {find: \"words there\", style: \"bold\"}.";
const STYLES: &[&str] = &["bold", "italic", "underline", "normal", "bullets", "numbers", "heading 1", "heading 2", "heading 3", "heading 4", "heading 5", "heading 6"];

/// A change as the editor's script takes it, and whether it brings blocks that need the document's looks.
fn asked(change: &Value, looks: &str) -> Result<(Value, bool), String> {
    let words = |key: &str| change.get(key).filter(|words| !words.is_null()).map(|words| words.as_str().map(|words| words.replace("\r\n", "\n")).ok_or_else(|| format!("{key} must be text. {SHAPES}"))).transpose();
    let there = |key: &str| words(key)?.filter(|words| !words.trim().is_empty()).ok_or_else(|| format!("{key} must be words that stand in the document. {SHAPES}"));
    let all = change["all"] == true;
    let put = |at: &str, find: String, markdown: String| {
        let some = blocks(&markdown, looks);
        if some.words.is_empty() {
            return Err(format!("there is nothing to put in. {SHAPES}"));
        }
        Ok((json!({"op": "insert", "at": at, "find": find, "html": some.html, "plain": some.plain, "words": some.words, "list": some.list}), formatted(&markdown)))
    };
    if let Some(markdown) = words("append")? {
        return put("end", String::new(), markdown);
    }
    if let Some(markdown) = words("insert")? {
        let at = if change.get("before").is_some() { "before" } else { "after" };
        return put(at, there(at)?, markdown);
    }
    let find = there("find")?;
    if let Some(style) = change.get("style").filter(|style| !style.is_null()) {
        let given: Vec<&str> = match style {
            Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
            one => one.as_str().into_iter().collect(),
        };
        let styles: Vec<String> = given
            .iter()
            .map(|style| style.trim().to_ascii_lowercase())
            .map(|style| match style.trim_start_matches("heading").trim_start_matches('h').trim().parse::<u8>() {
                Ok(level) if style.starts_with('h') => format!("heading {level}"),
                _ => style,
            })
            .collect();
        if styles.is_empty() || styles.iter().any(|style| !STYLES.contains(&style.as_str())) {
            return Err(format!("a style is one of {}, or a list of them", STYLES.join(", ")));
        }
        return Ok((json!({"op": "dress", "find": find, "styles": styles, "all": all}), false));
    }
    let replace = words("replace")?.ok_or_else(|| format!("say what to do with the words. {SHAPES}"))?;
    if replace == find {
        return Err(format!("find and replace are the same words: {find:?}"));
    }
    Ok((json!({"op": "replace", "find": find, "words": replace, "all": all}), false))
}

fn squeeze(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The Markdown of a document without the data of its pictures, which stands at its end.
fn pictureless(markdown: &str) -> String {
    markdown.lines().filter(|line| !(line.starts_with("[image") && line.contains("]: <data:"))).map(str::trim_end).collect::<Vec<_>>().join("\n")
}

/// Markdown as the words a reader sees, to look for lines in: links by their words, with no marks of comments and none of Markdown's.
fn plainly(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(at) = rest.find('[') {
        out.push_str(&rest[..at]);
        let inner = &rest[at + 1..];
        let end = inner.find(']');
        let comment = end.filter(|end| (1..=3).contains(end) && inner[..*end].bytes().all(|byte| byte.is_ascii_lowercase()));
        let link = end.filter(|end| inner[end + 1..].starts_with('(')).and_then(|end| Some((end, inner[end..].find(')')? + end)));
        rest = match (link, comment) {
            (Some((end, close)), _) => {
                out.push_str(&inner[..end]);
                &inner[close + 1..]
            }
            (None, Some(end)) => &inner[end + 1..],
            (None, None) => {
                out.push('[');
                inner
            }
        };
    }
    out.push_str(rest);
    out.retain(|c| !matches!(c, '\\' | '*' | '_' | '`' | '~' | '#'));
    squeeze(&out)
}

/// The saved document for the script, so that it need not read it again: whole, unless it is long.
fn whole(saved: &str) -> Value {
    if saved.chars().count() > WHOLE { json!("a long document: read it with googleDocs.getDocumentText when you need more of it than the lines") } else { json!(saved) }
}

/// Waits until the saved document shows each of the lines, and is not as it was `before`, with a look after each of `waits`; gives it
/// as it is then. It is read as Markdown, which has the looks of the words too, and what is only suggested.
fn shows(ctx: &mut Ctx<'_>, doc: &Doc, before: &str, lines: &[String], tab: Option<&str>, waits: &[u64]) -> Result<String, String> {
    let mut why = String::new();
    for wait in waits {
        thread::sleep(Duration::from_millis(if cfg!(test) { 0 } else { *wait }));
        let text = match exported(ctx, doc, "md", tab, &[0]) {
            Ok(text) => pictureless(&text),
            Err(error) => {
                why = format!("{UNREAD}: {error}");
                continue;
            }
        };
        let now = plainly(&text);
        why = match lines.iter().find(|line| !now.contains(&plainly(line))) {
            Some(line) => format!("the saved document does not show \"{}\"", line.chars().take(80).collect::<String>()),
            None if !before.is_empty() && text == before => "the saved document is as it was".into(),
            None => return Ok(text),
        };
    }
    Err(why)
}

#[cfg(test)]
mod tests;
