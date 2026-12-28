//! The files a script names, and what Drive's service tells of them now: a file by its address, its id or what a search gave of
//! it, one or a list, in a call written either way (`(file, "name", uid)`, `({file, name, uid})`).

use serde_json::{Map, Value, json};

use super::super::Ctx;
use super::super::google_accounts::signed_out;
use super::super::google_service::Call;
use super::super::text::{encode, number_arg};
use super::{SERVICE, kind_of};

/// The most files one call takes.
const MOST: usize = 100;
/// What is asked of a file, to name it and to say where it stands.
pub(super) const ABOUT: &str = "id,title,mimeType,parents(id),labels(trashed)";
/// What every request about a file says of the shared drives: theirs count too.
pub(super) const ANYWHERE: &str = "supportsAllDrives=true";
pub(super) const FOLDER: &str = "application/vnd.google-apps.folder";
/// The keys an object may name a file with, as the other skills give theirs.
const IDS: [&str; 6] = ["id", "fileId", "folderId", "docId", "spreadsheetId", "presentationId"];

/// A file a script names: its id, and the account when its address says one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Named {
    pub(super) id: String,
    pub(super) uid: Option<u64>,
}

/// What a call says, by name.
pub(super) struct Said<'a> {
    options: Vec<(&'a str, &'a Value)>,
}

impl<'a> Said<'a> {
    /// `names` are the arguments in their order. An object that is no file holds options, and a number is the account wherever it
    /// stands.
    pub(super) fn of(args: &'a [Value], names: &[&'a str]) -> Self {
        let mut options = Vec::new();
        let mut names = names.iter();
        for arg in args {
            match arg {
                Value::Object(fields) if !is_file(fields) => options.extend(fields.iter().map(|(name, value)| (name.as_str(), value))),
                Value::Number(_) => options.push(("uid", arg)),
                arg => options.extend(names.next().map(|name| (*name, arg))),
            }
        }
        Said { options }
    }

    pub(super) fn get(&self, name: &str) -> Option<&'a Value> {
        self.options.iter().find(|(known, value)| *known == name && !value.is_null()).map(|(_, value)| *value)
    }

    pub(super) fn text(&self, name: &str) -> Result<Option<&'a str>, String> {
        match self.get(name) {
            None => Ok(None),
            Some(value) => value.as_str().map(str::trim).filter(|text| !text.is_empty()).map(Some).ok_or_else(|| format!("{name} must be a text")),
        }
    }

    /// The files of the call, each once; `how` shows how it is written.
    pub(super) fn files(&self, how: &str) -> Result<Vec<Named>, String> {
        let given = self.get("files").or_else(|| self.get("file")).ok_or_else(|| format!("say which file: {how}"))?;
        let given = given.as_array().map_or_else(|| vec![given], |all| all.iter().collect());
        if given.is_empty() || given.len() > MOST {
            return Err(format!("{} files were given, and one call takes 1 to {MOST}: {how}", given.len()));
        }
        let mut files: Vec<Named> = Vec::new();
        for file in given {
            let file = named(file)?;
            if !files.iter().any(|known| known.id == file.id) {
                files.push(file);
            }
        }
        Ok(files)
    }

    /// The one file of the call.
    pub(super) fn file(&self, how: &str) -> Result<Named, String> {
        let mut files = self.files(how)?;
        if files.len() > 1 {
            return Err(format!("this is done to one file at a time: {how}"));
        }
        Ok(files.remove(0))
    }

    /// The folder of the call: its address, its id, what a search gave, or My Drive itself.
    pub(super) fn folder(&self) -> Result<Option<Named>, String> {
        match self.get("folder") {
            None => Ok(None),
            Some(Value::String(name)) if ["root", "my drive", "my-drive", "mydrive"].contains(&name.trim().to_lowercase().as_str()) => Ok(Some(Named { id: "root".into(), uid: None })),
            Some(folder) => named(folder).map(Some),
        }
    }

    /// The account: the one the files' addresses name, else the call's `uid`, else the first.
    pub(super) fn uid<'n>(&self, named: impl IntoIterator<Item = &'n Named>) -> Result<u64, String> {
        let mut uids: Vec<u64> = named.into_iter().filter_map(|one| one.uid).collect();
        uids.sort_unstable();
        uids.dedup();
        match uids[..] {
            [] => number_arg(self.get("uid"), "uid", 0),
            [one] => Ok(one),
            _ => Err(format!("these files are of more than one account (uid {}): make one call for each account", uids.iter().map(u64::to_string).collect::<Vec<_>>().join(" and "))),
        }
    }
}

fn is_file(fields: &Map<String, Value>) -> bool {
    fields.contains_key("url") || IDS.iter().any(|key| fields.contains_key(*key))
}

/// The file `value` names.
pub(super) fn named(value: &Value) -> Result<Named, String> {
    match value {
        Value::String(text) => of_text(text),
        Value::Object(fields) => {
            let said = |key: &str| fields.get(key).and_then(Value::as_str);
            let mut file = match said("url") {
                Some(url) => of_text(url)?,
                None => of_text(IDS.iter().find_map(|key| said(key)).ok_or("give a file as googleDrive.search gave it, or its address")?)?,
            };
            file.uid = file.uid.or_else(|| fields.get("uid").and_then(Value::as_u64));
            Ok(file)
        }
        _ => Err("give a file as its address, its id, or as googleDrive.search gave it".into()),
    }
}

fn of_text(text: &str) -> Result<Named, String> {
    let text = text.trim();
    let id = |id: &str, least: usize| id.len() >= least && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    // A name can look like an id, but for the digits every id has.
    if id(text, 15) && text.contains(|c: char| c.is_ascii_digit()) {
        return Ok(Named { id: text.to_string(), uid: None });
    }
    let unknown = || format!("{text:?} is no Drive file's address or id. Look for it with googleDrive.search('title:\"…\"') and pass what that gave.");
    let url = url::Url::parse(text).map_err(|_| unknown())?;
    if !matches!(url.host_str(), Some("drive.google.com" | "docs.google.com")) {
        return Err(unknown());
    }
    let parts: Vec<&str> = url.path_segments().map(Iterator::collect).unwrap_or_default();
    let after = |name: &str| parts.iter().position(|part| *part == name).and_then(|at| parts.get(at + 1)).map(|part| (*part).to_string());
    let asked = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
    let found = after("d").or_else(|| after("folders")).or_else(|| asked("id")).filter(|found| id(found, 10)).ok_or_else(unknown)?;
    let uid = after("u").or_else(|| asked("authuser")).and_then(|uid| uid.parse().ok());
    Ok(Named { id: found, uid })
}

/// What Drive tells of each file now, in their order: `fields` of it, or why it tells nothing.
pub(super) fn read(ctx: &mut Ctx<'_>, uid: u64, ids: &[&str], fields: &str) -> Result<Vec<Result<Value, String>>, String> {
    let calls: Vec<Call> = ids.iter().map(|id| Call::get(format!("/files/{id}?{ANYWHERE}&fields={}", encode(fields)))).collect();
    let replies = SERVICE.ask_all(ctx, uid, &calls)?;
    if replies.iter().any(|reply| matches!(reply.status, 401 | 403))
        && let Some(none) = signed_out(ctx, Some(uid))
    {
        return Err(ctx.signed_out(&format!("Google Drive did not give the file: {none}")));
    }
    Ok(replies
        .into_iter()
        .zip(ids)
        .map(|(reply, id)| match reply.status {
            200 => reply.json(),
            404 => Err(format!("Drive shows uid {uid} no file {id}: it may be another account's (pass another uid from googleAccounts.list), or gone")),
            _ => Err(said_no(&reply)),
        })
        .collect())
}

/// As `read`, for one file that has to be there.
pub(super) fn read_one(ctx: &mut Ctx<'_>, uid: u64, id: &str, fields: &str) -> Result<Value, String> {
    read(ctx, uid, &[id], fields)?.pop().unwrap_or_else(|| Err("Drive told nothing of the file".into()))
}

/// Why Drive did not do what was asked, in its own words.
pub(super) fn said_no(reply: &super::super::Reply) -> String {
    let said = reply.json().ok().and_then(|answer: Value| answer["error"]["message"].as_str().map(str::to_string));
    match (said, reply.status) {
        (Some(said), status) => format!("Drive said no (HTTP {status}): {said}"),
        (None, 0) => format!("the request broke off: {}", reply.text),
        (None, status) => format!("Drive answered HTTP {status}"),
    }
}

/// A file as a change tells of it: enough to name it in an answer.
pub(super) fn shown(file: &Value, uid: u64) -> Value {
    let id = file["id"].as_str().unwrap_or_default();
    let (kind, url) = kind_of(file["mimeType"].as_str().unwrap_or_default(), id, uid);
    json!({"id": id, "name": file["title"], "kind": kind, "url": url})
}

/// The ids of the folders a file stands in.
pub(super) fn folders(file: &Value) -> Vec<&str> {
    file["parents"].as_array().into_iter().flatten().filter_map(|parent| parent["id"].as_str()).collect()
}
