//! Files between the chat and Drive: one of the chat's put into Drive, as it is or made into a document of Google's, and one of
//! Drive's brought into the chat, a document of Google's in the format the call names. No tab opens for either.

use std::sync::Mutex;

use serde_json::{Value, json};

use super::super::Ctx;
use super::super::google_service::{Ask, File, Service};
use super::super::sign_in::heard;
use super::api::{ABOUT, ANYWHERE, Named, Said, read, read_one, said_no, shown};
use super::tidy::{beside, folder_of};
use super::{ORIGIN, WEB_KEY};
use base64::{Engine, engine::general_purpose::STANDARD};

/// Drive's service as it takes a new file.
static UPLOADS: Service = Service {
    origin: ORIGIN,
    base: "https://clients6.google.com/upload/drive/v2internal",
    key: WEB_KEY,
    app: "https://drive.google.com/drive/u/{uid}/my-drive",
    found: Mutex::new(None),
};
/// The most bytes one call puts into Drive: they go through a page out of sight, which is given up after half a minute.
const MOST: u64 = 25 * 1024 * 1024;
/// The most files one call brings.
const BROUGHT: usize = 10;
const UPLOAD: &str = "googleDrive.upload(\"report.pdf\", {folder, uid}), one or a list of the files of this chat, named as the files tool names them";
const DOWNLOAD: &str = "googleDrive.download(file, {as: \"pdf\"}), one file or a list, each as googleDrive.search gave it";

/// Each kind of document Google makes: what files become one (by their endings), and the formats it is given in, the first when the
/// call names none, with the address that gives it.
const GOOGLES: [(&str, &[&str], &[&str], &str); 4] = [
    ("document", &["docx", "doc", "odt", "rtf", "txt", "html", "htm", "md"], &["docx", "pdf", "odt", "rtf", "txt", "html", "epub", "md"], "export?format="),
    ("spreadsheet", &["xlsx", "xls", "xlsm", "csv", "tsv", "ods"], &["xlsx", "pdf", "csv", "tsv", "ods"], "export?format="),
    ("presentation", &["pptx", "ppt", "odp"], &["pptx", "pdf", "odp", "txt"], "export/"),
    ("drawing", &[], &["png", "pdf", "jpg", "svg"], "export/"),
];

fn ending(name: &str) -> String {
    name.rsplit_once('.').map(|(_, ending)| ending.to_lowercase()).unwrap_or_default()
}

/// `googleDrive.upload(files, {folder, name, convert, again, uid})`: files of the chat into My Drive or `folder`. With `convert` an
/// office file, a CSV or a Markdown text becomes a document of Google's. A file that is there already, of this name and size, is not
/// put there twice unless `again` is true.
pub(super) fn upload(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let said = Said::of(args, &["files", "folder"]);
    let given = said.get("files").or_else(|| said.get("file"));
    let files = ctx.files(given, MOST)?;
    if files.is_empty() {
        return Err(format!("say which files: {UPLOAD}"));
    }
    let name = said.text("name")?;
    if name.is_some() && files.len() > 1 {
        return Err("a name is for one file at a time: leave it out, or make a call for each file".into());
    }
    let (convert, again) = (said.get("convert") == Some(&json!(true)), said.get("again") == Some(&json!(true)));
    let folder = said.folder()?.unwrap_or(Named { id: "root".into(), uid: None });
    let uid = said.uid([&folder])?;
    let mut planned = Vec::new();
    for file in &files {
        let ending = ending(&file.name);
        let becomes = match convert {
            true => Some(GOOGLES.iter().find(|(_, from, ..)| from.contains(&ending.as_str())).map(|(kind, ..)| *kind).ok_or_else(|| format!("Google makes no document of {}: upload it as it is, without convert", file.name))?),
            false => None,
        };
        // A document of Google's has no ending.
        let own = if convert { file.name.strip_suffix(&format!(".{ending}")).unwrap_or(&file.name) } else { &file.name };
        planned.push((file, name.unwrap_or(own).to_string(), becomes));
    }
    let into = folder_of(ctx, uid, &folder)?;
    let to = into["id"].as_str().unwrap_or_default().to_string();
    let mut told = Vec::new();
    for (file, title, becomes) in planned {
        let there = if again { None } else { beside(ctx, uid, &title, &to, None)? };
        if let Some(there) = there.filter(|there| becomes.is_none() && size_of(there) == Some(file.bytes)) {
            let mut one = shown(&there, uid);
            one["changed"] = json!(false);
            told.push(one);
            continue;
        }
        ctx.change()?;
        let mut about = json!({"title": title, "parents": [{"id": to}]});
        let media = if file.media.is_empty() { "application/octet-stream" } else { &file.media };
        about["mimeType"] = json!(becomes.map_or_else(|| media.to_string(), |kind| format!("application/vnd.google-apps.{kind}")));
        let bytes = STANDARD.decode(&file.data).map_err(|error| format!("{} could not be read: {error}", file.name))?;
        let path = format!("/files?uploadType=multipart&convert={convert}&{ANYWHERE}&fields=id");
        let ask = Ask { uid, method: "POST", path: &path, body: Some(("application/json", about.to_string())), own_zone: None };
        // Markdown is known to Google by its own type alone.
        let kind = if ending(&file.name) == "md" { "text/markdown" } else { media };
        let done = |told: &[Value]| if told.is_empty() { String::new() } else { format!(" Uploaded before it: {}.", told.iter().filter_map(|one| one["name"].as_str()).collect::<Vec<_>>().join(", ")) };
        let unsure = |why: &str, told: &[Value]| format!("it is not sure that {title:?} was uploaded: {why}. Look with googleDrive.recent before you do it again.{}", done(told));
        let reply = match UPLOADS.ask_with(ctx, &ask, Some(&File { kind, bytes: &bytes })) {
            Ok(reply) => reply,
            Err(why) if heard(&why).is_some() => return Err(why),
            Err(why) => return Err(unsure(&why, &told)),
        };
        if !reply.ok() {
            return Err(match reply.status {
                0 | 500.. => unsure(&said_no(&reply), &told),
                _ => format!("{}{}", UPLOADS.refusal(ctx, uid, &format!("Google Drive did not take {title:?}"), &reply), done(&told)),
            });
        }
        let id = reply.json()?["id"].as_str().map(str::to_string).ok_or_else(|| unsure("Drive did not say which it is", &told))?;
        let made = read_one(ctx, uid, &id, &format!("{ABOUT},fileSize"))?;
        if made["title"] != json!(title) || (becomes.is_none() && size_of(&made) != Some(file.bytes)) {
            return Err(format!("{title:?} was uploaded and is not as it was sent: Drive shows {} of {} bytes. {}", size_of(&made).unwrap_or_default(), file.bytes, shown(&made, uid)));
        }
        let mut one = shown(&made, uid);
        one["bytes"] = json!(file.bytes);
        told.push(one);
    }
    Ok(json!({"verified": true, "files": told, "in": shown(&into, uid)}))
}

fn size_of(file: &Value) -> Option<u64> {
    file["fileSize"].as_str().and_then(|bytes| bytes.parse().ok())
}

/// `googleDrive.download(files, {as, uid})`: files of Drive's into the files of the chat, as they are; a document of Google's as the
/// format `as` names, else as the office file of its kind.
pub(super) fn download(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let said = Said::of(args, &["files", "as"]);
    let files = said.files(DOWNLOAD)?;
    if files.len() > BROUGHT {
        return Err(format!("one call brings {BROUGHT} files at most: {DOWNLOAD}"));
    }
    let uid = said.uid(&files)?;
    let format = said.text("as")?.or(said.text("format")?).map(|format| format.trim_start_matches('.').to_lowercase());
    let found = read(ctx, uid, &files.iter().map(|file| file.id.as_str()).collect::<Vec<_>>(), &format!("{ABOUT},fileSize"))?;
    let mut addresses = Vec::new();
    for file in found {
        let file = file?;
        addresses.push((address(&file, uid, format.as_deref())?, file));
    }
    let (mut told, mut undone) = (Vec::new(), Vec::new());
    for (address, file) in addresses {
        let whole = |bytes: u64| file["mimeType"].as_str().is_some_and(|kind| kind.starts_with(GOOGLE)) || size_of(&file) == Some(bytes);
        match ctx.download(&address) {
            Ok((name, bytes)) if whole(bytes) => told.push(json!({"file": name, "bytes": bytes, "of": file["title"]})),
            Ok((name, bytes)) => undone.push(json!({"of": file["title"], "why": format!("{name} has {bytes} bytes and not the {} it has in Drive", size_of(&file).unwrap_or_default())})),
            Err(why) => undone.push(json!({"of": file["title"], "why": why})),
        }
    }
    if told.is_empty() {
        return Err(undone.iter().map(|one| format!("{}: {}", one["of"], one["why"].as_str().unwrap_or_default())).collect::<Vec<_>>().join("; "));
    }
    let mut answer = json!({"verified": undone.is_empty(), "files": told, "note": "They are among the files of this chat now, under the name in `file`."});
    if !undone.is_empty() {
        answer["notDone"] = json!(undone);
    }
    Ok(answer)
}

const GOOGLE: &str = "application/vnd.google-apps.";

/// The address that gives a file to the browser.
fn address(file: &Value, uid: u64, format: Option<&str>) -> Result<String, String> {
    let (id, name) = (file["id"].as_str().unwrap_or_default(), &file["title"]);
    let Some(kind) = file["mimeType"].as_str().and_then(|kind| kind.strip_prefix(GOOGLE)) else {
        // Any other file comes as it is; asked for in another format it would not be what the call says.
        return match format.filter(|format| ending(name.as_str().unwrap_or_default()) != *format) {
            Some(format) => Err(format!("{name} is no document of Google's, and comes only as it is, not as {format}: leave `as` out")),
            None => Ok(format!("{ORIGIN}/uc?id={id}&export=download&authuser={uid}")),
        };
    };
    let Some((_, _, formats, way)) = GOOGLES.iter().find(|(known, ..)| *known == kind) else {
        return Err(format!("Google gives no file of {name}, a {kind}{}", if kind == "folder" { ": download the files of googleDrive.listFolder" } else { "" }));
    };
    let format = format.unwrap_or(formats[0]);
    if !formats.contains(&format) {
        return Err(format!("Google gives a {kind} as {}, not as {format}", formats.join(", ")));
    }
    let part = match kind {
        "document" => "document",
        "spreadsheet" => "spreadsheets",
        other => if other == "drawing" { "drawings" } else { other },
    };
    Ok(format!("https://docs.google.com/{part}/u/{uid}/d/{id}/{way}{format}"))
}

#[cfg(test)]
mod tests;
