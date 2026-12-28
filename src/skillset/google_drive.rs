//! google-drive (`googleDrive`): the files of the person's Google Drive, with their own login and no tab, from the list
//! Drive's own page holds for its first view: a JavaScript text of JSON, `window['_DRIVE_ivd']`, whose first item holds a
//! row for each file (its id, its folders, its name, its kind, when it was made and changed). A folder's files, My Drive and
//! the recent files each have such a page, as the account the call names (`/drive/u/N/`). The page of a search comes with no
//! list, so a search is asked of Drive's service (`google_service.rs`). The same service puts the files in order
//! (`google_drive/tidy.rs`) and says and changes who a file is shared with (`google_drive/share.rs`). A file is read
//! with the skill of its kind (Docs, Sheets, Slides); the list gives each its address.

mod api;
mod query;
mod share;
mod tidy;

use std::sync::Mutex;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::ctx::{brief, parse_json};
use super::google_docs::refused;
use super::google_service::{Ask, Service};
use super::text::{encode, number_arg, text_arg};
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-drive",
    global: "googleDrive",
    sites: &["https://drive.google.com", "https://clients6.google.com", "https://accounts.google.com"],
    pages: &["drive.google.com"],
    sign_in: "https://accounts.google.com/ServiceLogin?service=wise&continue=https://drive.google.com/drive/",
    changes: Some("move, rename, copy and share your Google Drive files, make folders, and put files in Drive's bin"),
    functions: &[
        Function { name: "search", run: search },
        Function { name: "listFolder", run: list_folder },
        Function { name: "myDrive", run: my_drive },
        Function { name: "recent", run: recent },
        Function { name: "info", run: share::info },
        Function { name: "createFolder", run: tidy::create_folder },
        Function { name: "move", run: tidy::move_to },
        Function { name: "rename", run: tidy::rename },
        Function { name: "copy", run: tidy::copy },
        Function { name: "trash", run: tidy::trash },
        Function { name: "restore", run: tidy::restore },
        Function { name: "share", run: share::share },
        Function { name: "unshare", run: share::unshare },
    ],
    prelude: "",
    app: Some(App {
        title: "Google Drive",
        summary: "Find, move, share and tidy your files.",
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
/// Drive's service, and the key Drive's web app asks it with.
static SERVICE: Service = Service {
    origin: ORIGIN,
    base: "https://clients6.google.com/drive/v2internal",
    key: WEB_KEY,
    app: "https://drive.google.com/drive/u/{uid}/my-drive",
    found: Mutex::new(None),
};
pub(super) const WEB_KEY: &str = "AIzaSyD_InbmSFufIEps5UAt2NmB_3LvBH3Sz_8";
/// What is asked of each file found, and how many are, unless the call says how many, up to the most Drive gives at once.
const FIELDS: &str = "nextPageToken,incompleteSearch,items(id,title,mimeType,parents(id),createdDate,modifiedDate,ownedByMe,owners(emailAddress))";
const SHOWN: u64 = 50;
const MOST: u64 = 500;

/// `googleDrive.search(query, uid)`, or `({query, uid, limit})` as a script writes as readily: the files Drive finds, with the words
/// its search box takes (`type:pdf`, `owner:me`, `created:2026-12`). What it finds nothing for is said with what was looked through:
/// a run asked six more ways when no spreadsheet was there, for it could not tell an empty Drive from a search that failed.
fn search(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (words, options) = match args.first() {
        Some(options @ Value::Object(_)) => (options.get("query").or_else(|| options.get("q")), Some(options)),
        words => (words, args.get(1).filter(|options| options.is_object())),
    };
    let words = text_arg(words, "the search words").map_err(|error| format!("{error}: googleDrive.search(\"budget type:spreadsheet\", uid)"))?;
    let uid = number_arg(options.map_or_else(|| args.get(1), |options| options.get("uid")), "uid", 0)?;
    let most = number_arg(options.and_then(|options| options.get("limit")), "limit", SHOWN)?.clamp(1, MOST);
    let asked = query::asked(words, &offset())?;
    let mut path = format!("/files?q={}&fields={}&maxResults={most}&spaces=drive", encode(&asked.query), encode(FIELDS));
    path.push_str("&corpora=allDrives&includeItemsFromAllDrives=true&supportsAllDrives=true");
    if !asked.words {
        path.push_str("&orderBy=modifiedDate%20desc");
    }
    let answer = SERVICE.ask(ctx, &Ask { uid, method: "GET", path: &path, body: None, own_zone: None })?;
    let (status, text) = (answer.status, answer.text.as_str());
    match status {
        200 => {}
        401 | 403 => {
            if let Some(signed_out) = super::google_accounts::signed_out(ctx, Some(uid)) {
                return Err(ctx.signed_out(&format!("Google Drive did not give the search: {signed_out}")));
            }
            return Err(format!("Google Drive did not search for uid {uid} (HTTP {status}): pass another uid from googleAccounts.list.{}", brief(text)));
        }
        _ => return Err(format!("Google Drive did not search (HTTP {status}){}", brief(text))),
    }
    let found = parse_json(text)?;
    let files: Vec<Value> = found["items"].as_array().into_iter().flatten().filter_map(|item| found_file(item, uid)).collect();
    let mut notes = Vec::new();
    if files.is_empty() {
        let place = if asked.bin { "" } else { ", but not the bin (is:trashed)" };
        notes.push(match asked.words {
            true => format!("No file has all of these words in its name or its text. The whole Drive of uid {uid} was asked{place}. Fewer words may find more."),
            false => format!("No file fits, and this is the whole answer: all of uid {uid}'s Drive was asked, with what is shared with them{place}. Asking again in other words gives nothing else."),
        });
    }
    if asked.changed {
        notes.push("after: and before: go by a file's last change; created:2026-12 goes by when it was made.".into());
    }
    if found["incompleteSearch"] == true {
        notes.push("Drive says that it did not get through every shared drive.".into());
    }
    let mut answer = json!({"count": files.len(), "files": files, "hasMore": found["nextPageToken"].is_string()});
    if !notes.is_empty() {
        answer["asked"] = json!(asked.query);
        answer["note"] = json!(notes.join(" "));
    }
    Ok(answer)
}

/// How far the computer's clock is from UTC, as Drive's queries write it: a day the person names is a day of theirs.
fn offset() -> String {
    let (hours, minutes, _) = crate::tools::clock::local_now().offset().as_hms();
    format!("{}{:02}:{:02}", if hours < 0 || minutes < 0 { '-' } else { '+' }, hours.abs(), minutes.abs())
}

/// A file as Drive's service gives it, in the shape of the lists.
fn found_file(item: &Value, uid: u64) -> Option<Value> {
    let id = item["id"].as_str()?;
    let mime = item["mimeType"].as_str().unwrap_or_default();
    let folders: Vec<&str> = item["parents"].as_array().into_iter().flatten().filter_map(|parent| parent["id"].as_str()).collect();
    let (kind, url) = kind_of(mime, id, uid);
    Some(json!({
        "id": id,
        "name": item["title"],
        "kind": kind,
        "mimeType": mime,
        "folders": folders,
        "created": item["createdDate"],
        "modified": item["modifiedDate"],
        "owner": if item["ownedByMe"] == true { json!("me") } else { item["owners"][0]["emailAddress"].clone() },
        "url": url,
    }))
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
