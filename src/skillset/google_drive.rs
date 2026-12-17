//! google-drive (`googleDrive`): the files of the person's Google Drive, with their own login and no tab, from the list
//! Drive's own page holds for its first view: a JavaScript text of JSON, `window['_DRIVE_ivd']`, whose first item holds a
//! row for each file (its id, its folders, its name, its kind, when it was made and changed). A folder's files, My Drive,
//! the recent files and a search each have such a page, as the account the call names (`/drive/u/N/`). A file is read
//! with the skill of its kind (Docs, Sheets, Slides); the list gives each its address.

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::google_docs::refused;
use super::text::{encode, number_arg, text_arg};
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-drive",
    global: "googleDrive",
    sites: &["https://drive.google.com", "https://accounts.google.com"],
    pages: &["drive.google.com"],
    sign_in: "https://accounts.google.com/ServiceLogin?service=wise&continue=https://drive.google.com/drive/",
    changes: None,
    functions: &[
        Function { name: "search", run: search },
        Function { name: "listFolder", run: list_folder },
        Function { name: "myDrive", run: my_drive },
        Function { name: "recent", run: recent },
    ],
    prelude: "",
    app: Some(App {
        title: "Google Drive",
        summary: "Find your files, and read them.",
        group: Group::Google,
        category: Category::Google,
        icon: "https://drive.google.com/",
        signed_in: super::google_accounts::COOKIES,
        account: Some(&super::google_accounts::ACCOUNT),
    }),
};

const ORIGIN: &str = "https://drive.google.com";
/// Where the page sets its list.
const MARK: &str = "window['_DRIVE_ivd'] = '";

/// `googleDrive.search(query, uid)`: the files Drive's search finds, with Drive's own words (`type:pdf`, `owner:me`).
fn search(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let query = text_arg(args.first(), "the search words")?;
    let uid = number_arg(args.get(1), "uid", 0)?;
    list(ctx, uid, &format!("search?q={}", encode(query)), "the search")
}

/// `googleDrive.listFolder(folder, uid)`: a folder's files; the folder is its address (with its `/u/N/`) or its id.
fn list_folder(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let target = text_arg(args.first(), "the folder")?;
    let (id, uid) = folder_of(target)?;
    let uid = match uid {
        Some(uid) => uid,
        None => number_arg(args.get(1), "uid", 0)?,
    };
    list(ctx, uid, &format!("folders/{id}"), "the folder")
}

/// `googleDrive.myDrive(uid)`: the files at the top of My Drive.
fn my_drive(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = number_arg(args.first(), "uid", 0)?;
    list(ctx, uid, "my-drive", "My Drive")
}

/// `googleDrive.recent(uid)`: the files the person opened or changed last.
fn recent(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = number_arg(args.first(), "uid", 0)?;
    list(ctx, uid, "recent", "the recent files")
}

/// A folder's id and account from `drive.google.com/drive/(u/N/)folders/<id>`, or a bare id.
fn folder_of(target: &str) -> Result<(String, Option<u64>), String> {
    let valid = |id: &str| id.len() >= 10 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valid(target) {
        return Ok((target.to_string(), None));
    }
    let url = url::Url::parse(target).map_err(|_| format!("{target:?} is not a Drive folder's address or id"))?;
    let parts: Vec<&str> = url.path_segments().map(|parts| parts.collect()).unwrap_or_default();
    let at = parts.iter().position(|part| *part == "folders").ok_or_else(|| format!("{target} is not a Drive folder's address (drive.google.com/drive/folders/…)"))?;
    let id = parts.get(at + 1).copied().filter(|id| valid(id)).ok_or_else(|| format!("{target} names no folder"))?;
    let uid = parts.iter().position(|part| *part == "u").and_then(|u| parts.get(u + 1)).and_then(|n| n.parse().ok());
    Ok((id.to_string(), uid))
}

/// The files of Drive's page `view` as the account `uid`, or why there are none to give.
fn list(ctx: &mut Ctx<'_>, uid: u64, view: &str, what: &str) -> Result<Value, String> {
    let page = format!("{ORIGIN}/drive/u/{uid}/{view}");
    let reply = ctx.get(&page)?;
    if reply.ok()
        && let Some(files) = files_of(&reply.text, uid)
    {
        return Ok(json!({"count": files.len(), "files": files}));
    }
    if matches!(reply.status, 401 | 403) || refused(&reply.text) {
        if let Some(signed_out) = super::google_accounts::signed_out(ctx, Some(uid)) {
            return Err(ctx.signed_out(&format!("Google Drive did not give {what}: {signed_out}")));
        }
        return Err(format!("Google Drive did not give {what} to uid {uid} (HTTP {}): it may be another account's (pass another uid from googleAccounts.list), or not shared with them.", reply.status));
    }
    Err(format!(
        "Drive's page of {what} for uid {uid} held no list of files (HTTP {}): open {page} in a tab and read it there.",
        reply.status
    ))
}

/// The files of the list a Drive page holds; none when the page holds no list.
pub(super) fn files_of(page: &str, uid: u64) -> Option<Vec<Value>> {
    let start = page.find(MARK)? + MARK.len();
    let data: Value = serde_json::from_str(&js_text(&page[start..])?).ok()?;
    match data.get(0)? {
        Value::Null => Some(Vec::new()),
        Value::Array(rows) => Some(rows.iter().filter_map(|row| file(row, uid)).collect()),
        _ => None,
    }
}

/// A JavaScript text in single quotes, from just after its opening quote: its escapes (`\x5b`, `é`, `\/`, `\'`)
/// read, up to its closing quote.
fn js_text(rest: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => return Some(out),
            '\\' => {
                let escaped = chars.next()?;
                match escaped {
                    'x' | 'u' => {
                        let digits: String = chars.by_ref().take(if escaped == 'x' { 2 } else { 4 }).collect();
                        out.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
                    }
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    other => out.push(other),
                }
            }
            other => out.push(other),
        }
    }
    None
}

/// One row of the list: `[id, [folders], name, mimeType, …, made (ms), changed (ms), …]`.
fn file(row: &Value, uid: u64) -> Option<Value> {
    let id = row.get(0)?.as_str()?;
    let name = row.get(2).and_then(Value::as_str).unwrap_or_default();
    let mime = row.get(3).and_then(Value::as_str).unwrap_or_default();
    let folders: Vec<&str> = row.get(1).and_then(Value::as_array).map(|ids| ids.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let (kind, url) = kind_of(mime, id, uid);
    Some(json!({
        "id": id,
        "name": name,
        "kind": kind,
        "mimeType": mime,
        "folders": folders,
        "created": when(row.get(9)),
        "modified": when(row.get(10)),
        "url": url,
    }))
}

/// A time in milliseconds since 1970, as an RFC 3339 date.
fn when(millis: Option<&Value>) -> Value {
    millis
        .and_then(Value::as_i64)
        .and_then(|ms| OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).ok())
        .and_then(|at| at.format(&Rfc3339).ok())
        .map_or(Value::Null, Value::String)
}

/// What a file is, by its MIME type, and the address that opens it as the account.
fn kind_of(mime: &str, id: &str, uid: u64) -> (&'static str, String) {
    let docs = |kind: &str| format!("https://docs.google.com/{kind}/u/{uid}/d/{id}/edit");
    match mime {
        "application/vnd.google-apps.folder" => ("folder", format!("{ORIGIN}/drive/u/{uid}/folders/{id}")),
        "application/vnd.google-apps.document" => ("document", docs("document")),
        "application/vnd.google-apps.spreadsheet" => ("spreadsheet", docs("spreadsheets")),
        "application/vnd.google-apps.presentation" => ("presentation", docs("presentation")),
        "application/vnd.google-apps.form" => ("form", docs("forms")),
        "application/pdf" => ("pdf", format!("{ORIGIN}/file/d/{id}/view?authuser={uid}")),
        mime if mime.starts_with("image/") => ("image", format!("{ORIGIN}/file/d/{id}/view?authuser={uid}")),
        mime if mime.starts_with("video/") => ("video", format!("{ORIGIN}/file/d/{id}/view?authuser={uid}")),
        _ => ("file", format!("{ORIGIN}/file/d/{id}/view?authuser={uid}")),
    }
}

#[cfg(test)]
mod tests;
