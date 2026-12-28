//! Drive's files put in order with no tab: into the bin and out of it, under another name, into another folder, copied, and a
//! folder made. Each file is read before, so that a wrong one is refused with nothing done, and again after: what counts is what
//! Drive shows then, not what it answered. Nothing here deletes a file for good.

use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::Ctx;
use super::super::google_service::Call;
use super::super::sign_in::heard;
use super::super::text::encode;
use super::api::{ABOUT, ANYWHERE, FOLDER, Named, Said, folders, read, read_one, said_no, shown};
use super::{SERVICE, query};

/// The waits before the looks at what a change left, in milliseconds.
const LOOKS: [u64; 4] = [0, 300, 1200, 3000];
const TRASH: &str = "googleDrive.trash(file, uid), one file or a list, each as googleDrive.search gave it";
const RESTORE: &str = "googleDrive.restore(file, uid), one file or a list; googleDrive.search(\"is:trashed\") finds them";
const RENAME: &str = "googleDrive.rename(file, \"New name\", uid)";
const MOVE: &str = "googleDrive.move(files, folder, uid), the folder as googleDrive.search(\"type:folder …\") or createFolder gave it, or \"My Drive\"";
const CREATE: &str = "googleDrive.createFolder(\"Name\", {folder, uid})";
const COPY: &str = "googleDrive.copy(file, {name, folder, uid})";

/// `googleDrive.trash(files, uid)`: into Drive's bin, where they stay for thirty days.
pub(super) fn trash(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let mut answer = bin(ctx, args, true, TRASH)?;
    answer["note"] = json!("They are in Drive's bin, which keeps them for 30 days: googleDrive.restore(files) brings them back.");
    Ok(answer)
}

/// `googleDrive.restore(files, uid)`: out of the bin, to where they were.
pub(super) fn restore(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    bin(ctx, args, false, RESTORE)
}

fn bin(ctx: &mut Ctx<'_>, args: &[Value], into: bool, how: &str) -> Result<Value, String> {
    let said = Said::of(args, &["files"]);
    let files = said.files(how)?;
    let uid = said.uid(&files)?;
    let verb = if into { "trash" } else { "untrash" };
    let call = |id: &str, _: &Value| Call { method: "POST", path: format!("/files/{id}/{verb}?{ANYWHERE}&fields=id"), body: None };
    change(ctx, uid, &files, call, |file| file["labels"]["trashed"] == json!(into))
}

/// `googleDrive.rename(file, name, uid)`.
pub(super) fn rename(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let said = Said::of(args, &["file", "name"]);
    let file = said.file(RENAME)?;
    let uid = said.uid([&file])?;
    let name = said.text("name")?.ok_or_else(|| format!("say the new name: {RENAME}"))?;
    let was = read_one(ctx, uid, &file.id, ABOUT)?;
    let call = |id: &str, _: &Value| Call { method: "PATCH", path: format!("/files/{id}?{ANYWHERE}&fields=id"), body: Some(json!({"title": name})) };
    let mut answer = change(ctx, uid, &[file], call, |file| file["title"] == json!(name))?;
    answer["was"] = was["title"].clone();
    Ok(answer)
}

/// `googleDrive.move(files, folder, uid)`: into the folder, and out of the one they were in.
pub(super) fn move_to(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let said = Said::of(args, &["files", "folder"]);
    let files = said.files(MOVE)?;
    let folder = said.folder()?.ok_or_else(|| format!("say the folder: {MOVE}"))?;
    let uid = said.uid(files.iter().chain([&folder]))?;
    let into = folder_of(ctx, uid, &folder)?;
    let to = into["id"].as_str().unwrap_or_default().to_string();
    let call = |id: &str, file: &Value| {
        let out: Vec<&str> = folders(file).into_iter().filter(|parent| *parent != to).collect();
        let out = if out.is_empty() { String::new() } else { format!("&removeParents={}", out.join(",")) };
        Call { method: "PATCH", path: format!("/files/{id}?{ANYWHERE}&fields=id&addParents={to}{out}"), body: Some(json!({})) }
    };
    let mut answer = change(ctx, uid, &files, call, |file| folders(file) == [to.as_str()])?;
    answer["folder"] = shown(&into, uid);
    Ok(answer)
}

/// `googleDrive.createFolder(name, {folder, uid})`: a folder in My Drive, or in `folder`. One of that name that is there already is
/// given instead of a second one beside it, so that a call made twice makes one folder.
pub(super) fn create_folder(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let said = Said::of(args, &["name", "folder"]);
    let name = said.text("name")?.ok_or_else(|| format!("say the folder's name: {CREATE}"))?;
    let folder = said.folder()?.unwrap_or(Named { id: "root".into(), uid: None });
    let uid = said.uid([&folder])?;
    let into = folder_of(ctx, uid, &folder)?;
    let to = into["id"].as_str().unwrap_or_default();
    let answer = |made: &Value, changed: bool| json!({"verified": true, "changed": changed, "folder": shown(made, uid), "in": shown(&into, uid)});
    if let Some(there) = beside(ctx, uid, name, to, Some(FOLDER))? {
        return Ok(answer(&there, false));
    }
    ctx.change()?;
    let body = json!({"title": name, "mimeType": FOLDER, "parents": [{"id": to}]});
    let id = made(ctx, uid, Call { method: "POST", path: format!("/files?{ANYWHERE}&fields=id"), body: Some(body) }, "the folder")?;
    let made = read_one(ctx, uid, &id, ABOUT)?;
    if made["title"] != json!(name) || folders(&made) != [to] {
        return Err(format!("the folder was made and is not as asked: Drive shows it as {}", shown(&made, uid)));
    }
    Ok(answer(&made, true))
}

/// `googleDrive.copy(file, {name, folder, uid})`: a copy beside the file, or in `folder`.
pub(super) fn copy(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let said = Said::of(args, &["file", "name", "folder"]);
    let file = said.file(COPY)?;
    let folder = said.folder()?;
    let uid = said.uid([&file].into_iter().chain(&folder))?;
    let of = read_one(ctx, uid, &file.id, ABOUT)?;
    if of["mimeType"] == FOLDER {
        return Err("Drive copies no folder: make one with googleDrive.createFolder and copy the files of googleDrive.listFolder into it".into());
    }
    let mut body = json!({});
    if let Some(name) = said.text("name")? {
        body["title"] = json!(name);
    }
    if let Some(folder) = &folder {
        body["parents"] = json!([{"id": folder_of(ctx, uid, folder)?["id"]}]);
    }
    ctx.change()?;
    let id = made(ctx, uid, Call { method: "POST", path: format!("/files/{}/copy?{ANYWHERE}&fields=id", file.id), body: Some(body.clone()) }, "the copy")?;
    let made = read_one(ctx, uid, &id, ABOUT)?;
    let there = body["parents"][0]["id"].as_str().is_none_or(|folder| folders(&made) == [folder]);
    if !there || body.get("title").is_some_and(|title| *title != made["title"]) {
        return Err(format!("the copy was made and is not as asked: Drive shows it as {}", shown(&made, uid)));
    }
    Ok(json!({"verified": true, "file": shown(&made, uid), "copyOf": shown(&of, uid)}))
}

/// Sends what changes each file, unless it is as asked already (`fits`), and reads them all again. One that is not as asked in the end
/// is told with why; when none is, that is the error.
fn change(ctx: &mut Ctx<'_>, uid: u64, files: &[Named], call: impl Fn(&str, &Value) -> Call, fits: impl Fn(&Value) -> bool) -> Result<Value, String> {
    let ids: Vec<&str> = files.iter().map(|file| file.id.as_str()).collect();
    let before = read(ctx, uid, &ids, ABOUT)?;
    // A list with a wrong file in it is put right by the script before any of the others is changed.
    let unknown: Vec<&str> = before.iter().filter_map(|file| file.as_ref().err()).map(String::as_str).collect();
    if !unknown.is_empty() {
        return Err(format!("nothing was changed: {}", unknown.join("; ")));
    }
    let before: Vec<Value> = before.into_iter().flatten().collect();
    let left: Vec<usize> = (0..ids.len()).filter(|at| !fits(&before[*at])).collect();
    let mut why: Vec<Option<String>> = vec![None; ids.len()];
    let mut now = before.clone();
    if !left.is_empty() {
        ctx.change()?;
        let calls: Vec<Call> = left.iter().map(|at| call(ids[*at], &before[*at])).collect();
        match SERVICE.ask_all(ctx, uid, &calls) {
            Ok(replies) => left.iter().zip(&replies).filter(|(_, reply)| !reply.ok()).for_each(|(at, reply)| why[*at] = Some(said_no(reply))),
            Err(error) if heard(&error).is_some() => return Err(error),
            // It may have been done all the same: the files say.
            Err(error) => left.iter().for_each(|at| why[*at] = Some(format!("it is not sure that this was done: {error}"))),
        }
        for wait in LOOKS {
            thread::sleep(Duration::from_millis(if cfg!(test) { 0 } else { wait }));
            let open: Vec<usize> = left.iter().copied().filter(|at| !fits(&now[*at])).collect();
            let refused = open.iter().all(|at| why[*at].as_deref().is_some_and(|why| why.starts_with("Drive said no")));
            if open.is_empty() || (wait > 0 && refused) {
                break;
            }
            for (at, file) in open.iter().zip(read(ctx, uid, &open.iter().map(|at| ids[*at]).collect::<Vec<_>>(), ABOUT)?) {
                match file {
                    Ok(file) => now[*at] = file,
                    Err(error) => why[*at] = Some(error),
                }
            }
        }
    }
    let (mut done, mut undone) = (Vec::new(), Vec::new());
    for (at, file) in now.iter().enumerate() {
        let mut told = shown(file, uid);
        if fits(file) {
            if !left.contains(&at) {
                told["changed"] = json!(false);
            }
            done.push(told);
        } else {
            told["why"] = json!(why[at].take().unwrap_or_else(|| "Drive took the change and does not show it yet: look again before you repeat it".into()));
            undone.push(told);
        }
    }
    if done.is_empty() {
        return Err(undone.iter().map(|file| format!("{}: {}", file["name"], file["why"].as_str().unwrap_or_default())).collect::<Vec<_>>().join("; "));
    }
    let mut answer = json!({"verified": undone.is_empty(), "files": done});
    if !undone.is_empty() {
        answer["notDone"] = json!(undone);
    }
    Ok(answer)
}

/// The folder a call names, as Drive shows it: a folder, and not one in the bin.
pub(super) fn folder_of(ctx: &mut Ctx<'_>, uid: u64, folder: &Named) -> Result<Value, String> {
    let found = read_one(ctx, uid, &folder.id, ABOUT)?;
    if found["mimeType"] != FOLDER {
        return Err(format!("{} is no folder", found["title"]));
    }
    if found["labels"]["trashed"] == true {
        return Err(format!("the folder {} is in the bin: googleDrive.restore it first, or name another", found["title"]));
    }
    Ok(found)
}

/// The file of this name in the folder, if one is there.
pub(super) fn beside(ctx: &mut Ctx<'_>, uid: u64, name: &str, folder: &str, kind: Option<&str>) -> Result<Option<Value>, String> {
    let kind = kind.map(|kind| format!(" and mimeType = {}", query::text(kind))).unwrap_or_default();
    let asked = format!("title = {} and {} in parents and trashed = false{kind}", query::text(name), query::text(folder));
    let path = format!("/files?q={}&fields={}&maxResults=10&includeItemsFromAllDrives=true&{ANYWHERE}", encode(&asked), encode(&format!("items({ABOUT},fileSize)")));
    let reply = SERVICE.ask_all(ctx, uid, &[Call::get(path)])?.pop().unwrap_or_default();
    if !reply.ok() {
        return Err(SERVICE.refusal(ctx, uid, "Google Drive did not look into the folder", &reply));
    }
    // Drive takes a name in any case; another writing of it is another name.
    Ok(reply.json()?["items"].as_array().into_iter().flatten().find(|item| item["title"] == json!(name)).cloned())
}

/// The id of what a request made. When nothing is known of it, it may be there: the script is told to look, not to make it again.
fn made(ctx: &mut Ctx<'_>, uid: u64, call: Call, what: &str) -> Result<String, String> {
    let unsure = |why: &str| format!("it is not sure that {what} was made: {why}. Look with googleDrive.recent before you make it again.");
    let reply = match SERVICE.ask_all(ctx, uid, &[call]) {
        Ok(mut replies) => replies.pop().unwrap_or_default(),
        Err(why) if heard(&why).is_some() => return Err(why),
        Err(why) => return Err(unsure(&why)),
    };
    match reply.status {
        200..=299 => reply.json().ok().and_then(|made| made["id"].as_str().map(str::to_string)).ok_or_else(|| unsure("Drive did not say which it is")),
        0 | 500.. => Err(unsure(&said_no(&reply))),
        _ => Err(SERVICE.refusal(ctx, uid, &format!("Google Drive did not make {what}"), &reply)),
    }
}

#[cfg(test)]
mod tests;
