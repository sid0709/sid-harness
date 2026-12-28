//! Who a file of Drive's is shared with: told with what else Drive knows of the file, and changed with no tab, one person or
//! the link at a time. A file is opened to everyone who has its link only by an option that says so, and its owner stays its owner.

use serde_json::{Map, Value, json};

use super::super::Ctx;
use super::super::google_service::Call;
use super::super::sign_in::heard;
use super::super::text::{addresses, encode};
use super::api::{ANYWHERE, Said, folders, read, read_one, said_no, shown};
use super::SERVICE;

const INFO: &str = "googleDrive.info(file, uid), one file or a list, each as googleDrive.search gave it";
const SHARE: &str = "googleDrive.share(file, {email: \"ana@example.com\", role: \"reader\" | \"commenter\" | \"writer\", notify: true, message, uid})";
const UNSHARE: &str = "googleDrive.unshare(file, {email: \"ana@example.com\", uid})";
/// Everything `info` tells of a file, and what sharing reads of it.
const ALL: &str = "id,title,mimeType,parents(id),labels(trashed,starred),createdDate,modifiedDate,fileSize,ownedByMe,owners(displayName,emailAddress),capabilities(canEdit,canShare),permissions(id,name,emailAddress,role,additionalRoles,type,deleted)";
/// What Drive calls the access of everyone who has the link.
const LINK: &str = "anyoneWithLink";

/// `googleDrive.info(files, uid)`: for one file its name, its folders by name, its owner, its size, its times, and who can open it;
/// for a list of them a list.
pub(super) fn info(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let said = Said::of(args, &["files"]);
    let files = said.files(INFO)?;
    let uid = said.uid(&files)?;
    let found = read(ctx, uid, &files.iter().map(|file| file.id.as_str()).collect::<Vec<_>>(), ALL)?;
    let mut parents: Vec<&str> = found.iter().flatten().flat_map(folders).collect();
    parents.sort_unstable();
    parents.dedup();
    let names: Vec<(String, Value)> = parents.iter().map(|id| (*id).to_string()).zip(read(ctx, uid, &parents, "id,title,mimeType")?.into_iter().map(|folder| folder.map_or(Value::Null, |folder| shown(&folder, uid)))).collect();
    let mut told: Vec<Value> = found.into_iter().map(|file| file.map_or_else(|why| json!({"why": why}), |file| all_of(&file, uid, &names))).collect();
    let one = !said.get("files").or_else(|| said.get("file")).is_some_and(Value::is_array);
    match told.pop() {
        Some(file) if one => file["why"].as_str().map_or_else(|| Ok(file.clone()), |why| Err(why.to_string())),
        last => Ok(Value::Array(told.into_iter().chain(last).collect())),
    }
}

fn all_of(file: &Value, uid: u64, names: &[(String, Value)]) -> Value {
    let mut told = shown(file, uid);
    // A folder that is another person's shows no name.
    let within: Vec<Value> = folders(file).iter().filter_map(|id| names.iter().find(|(known, folder)| known == id && !folder.is_null())).map(|(_, folder)| json!({"name": folder["name"], "url": folder["url"]})).collect();
    let owner = &file["owners"][0];
    told["in"] = json!(within);
    told["owner"] = json!({"name": owner["displayName"], "email": owner["emailAddress"], "me": file["ownedByMe"]});
    told["created"] = file["createdDate"].clone();
    told["modified"] = file["modifiedDate"].clone();
    // A folder has no size.
    if let Some(bytes) = file["fileSize"].as_str().and_then(|bytes| bytes.parse::<u64>().ok()) {
        told["bytes"] = json!(bytes);
    }
    told["inBin"] = file["labels"]["trashed"].clone();
    told["starred"] = file["labels"]["starred"].clone();
    told["canEdit"] = file["capabilities"]["canEdit"].clone();
    access(file).into_iter().for_each(|(name, value)| told[name] = value);
    told
}

/// Who can open the file: each person with their role, and what everyone who has the link may do. Drive tells it to those who may
/// share the file.
fn access(file: &Value) -> Map<String, Value> {
    let Some(all) = file["permissions"].as_array() else {
        return Map::from_iter([("sharedWith".to_string(), json!("Drive tells this only to those who may share the file"))]);
    };
    let given: Vec<&Value> = all.iter().filter(|one| one["deleted"] != true && one["role"] != "owner").collect();
    let people: Vec<Value> = given
        .iter()
        .filter(|one| one["type"] != "anyone")
        .map(|one| json!({"name": one["name"], "email": one["emailAddress"], "role": role_of(one)}))
        .collect();
    let link = given.iter().find(|one| one["type"] == "anyone").map_or_else(|| json!("only the people above"), |one| json!(format!("everyone who has it: {}", role_of(one))));
    Map::from_iter([("sharedWith".to_string(), json!(people)), ("link".to_string(), link)])
}

/// A role in the words a call takes: Drive keeps "commenter" beside a reader's role.
fn role_of(permission: &Value) -> &str {
    let role = permission["role"].as_str().unwrap_or_default();
    match role == "reader" && permission["additionalRoles"].as_array().is_some_and(|more| more.contains(&json!("commenter"))) {
        true => "commenter",
        false => role,
    }
}

/// A role as Drive's service takes it.
fn role(name: &str) -> Result<Value, String> {
    match name.trim().to_lowercase().as_str() {
        "reader" | "viewer" | "view" | "read" => Ok(json!({"role": "reader"})),
        "commenter" | "comment" => Ok(json!({"role": "reader", "additionalRoles": ["commenter"]})),
        "writer" | "editor" | "edit" | "write" => Ok(json!({"role": "writer"})),
        _ => Err(format!("{name:?} is no role a file is shared with: reader, commenter or writer. A file is given to another owner in Drive itself.")),
    }
}

/// The access a call is about: that of a person, by address, or that of the link.
enum Who {
    Person(String),
    Link,
}

impl Who {
    fn of(&self, file: &Value) -> Option<Value> {
        let all = file["permissions"].as_array().into_iter().flatten().filter(|one| one["deleted"] != true);
        all.into_iter()
            .find(|one| match self {
                Who::Person(address) => one["type"] != "anyone" && one["emailAddress"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(address)),
                Who::Link => one["type"] == "anyone",
            })
            .cloned()
    }
}

/// The people a call names, each once.
fn people(said: &Said<'_>) -> Result<Vec<Who>, String> {
    let named = said.get("email").or_else(|| said.get("emails")).or_else(|| said.get("with"));
    Ok(addresses(named, "email")?.into_iter().map(Who::Person).collect())
}

/// `googleDrive.share(file, {email, role, notify, message, uid})`: the people of `email` may open the file, as readers unless `role`
/// says more, and Google writes to them unless `notify` is false. `{anyoneWithLink: "reader"}` opens it to everyone who has its link.
pub(super) fn share(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let said = Said::of(args, &["file", "email", "role"]);
    let file = said.file(SHARE)?;
    let uid = said.uid([&file])?;
    let link = match said.get(LINK) {
        None | Some(Value::Bool(false)) => None,
        Some(Value::Bool(true)) => Some(role("reader")?),
        Some(given) => Some(role(given.as_str().unwrap_or_default())?),
    };
    let wanted = role(said.text("role")?.unwrap_or("reader"))?;
    let mut to: Vec<(Who, Value)> = people(&said)?.into_iter().map(|who| (who, wanted.clone())).collect();
    to.extend(link.map(|role| (Who::Link, role)));
    if to.is_empty() {
        return Err(format!("say with whom: {SHARE}"));
    }
    let notify = said.get("notify") != Some(&json!(false));
    let message = said.text("message")?;
    let before = read_one(ctx, uid, &file.id, ALL)?;
    if before["capabilities"]["canShare"] == false {
        return Err(format!("{} is not theirs to share: only its owner or an editor can", before["title"]));
    }
    ctx.change()?;
    let mut calls = Vec::new();
    for (who, role) in &to {
        let there = who.of(&before);
        if there.as_ref().is_some_and(|there| role_of(there) == role_of(role) || there["role"] == "owner") {
            continue;
        }
        calls.push(match (there, who) {
            (Some(there), _) => Call { method: "PATCH", path: format!("/files/{}/permissions/{}?{ANYWHERE}", file.id, there["id"].as_str().unwrap_or_default()), body: Some(role.clone()) },
            (None, Who::Person(address)) => {
                let mut body = role.clone();
                body["type"] = json!("user");
                body["value"] = json!(address);
                let words = message.filter(|_| notify).map(|words| format!("&emailMessage={}", encode(words))).unwrap_or_default();
                Call { method: "POST", path: format!("/files/{}/permissions?{ANYWHERE}&sendNotificationEmails={notify}{words}", file.id), body: Some(body) }
            }
            (None, Who::Link) => {
                let mut body = role.clone();
                body["type"] = json!("anyone");
                body["withLink"] = json!(true);
                Call { method: "POST", path: format!("/files/{}/permissions?{ANYWHERE}&sendNotificationEmails=false", file.id), body: Some(body) }
            }
        });
    }
    let new = calls.iter().filter(|call| call.method == "POST").count();
    let why = sent(ctx, uid, &calls)?;
    let now = read_one(ctx, uid, &file.id, ALL)?;
    let missing: Vec<&str> = to.iter().filter(|(who, role)| !who.of(&now).is_some_and(|there| role_of(&there) == role_of(role) || there["role"] == "owner")).map(|(who, _)| name(who)).collect();
    if !missing.is_empty() {
        return Err(format!("{} is not shared as asked with {}: {}", now["title"], missing.join(", "), why.unwrap_or_else(|| "Drive took it and does not show it".into())));
    }
    let mut told = json!({"verified": true, "file": shown(&now, uid), "changed": !calls.is_empty(), "wroteToThem": notify && new > usize::from(to.iter().any(|(who, _)| matches!(who, Who::Link)))});
    access(&now).into_iter().for_each(|(name, value)| told[name] = value);
    Ok(told)
}

fn name(who: &Who) -> &str {
    match who {
        Who::Person(address) => address,
        Who::Link => "everyone who has the link",
    }
}

/// `googleDrive.unshare(file, {email, uid})`: the people of `email` have it no more; `{anyoneWithLink: true}` closes the link.
pub(super) fn unshare(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let said = Said::of(args, &["file", "email"]);
    let file = said.file(UNSHARE)?;
    let uid = said.uid([&file])?;
    let mut from = people(&said)?;
    if said.get(LINK).is_some_and(|given| *given != json!(false)) {
        from.push(Who::Link);
    }
    if from.is_empty() {
        return Err(format!("say who shall have it no more: {UNSHARE}, or {{{LINK}: true}}"));
    }
    let before = read_one(ctx, uid, &file.id, ALL)?;
    let there: Vec<Value> = from.iter().filter_map(|who| who.of(&before)).collect();
    if there.iter().any(|one| one["role"] == "owner") {
        return Err("a file keeps its owner: no one else's access is taken by naming them".into());
    }
    let calls: Vec<Call> = there.iter().map(|one| Call { method: "DELETE", path: format!("/files/{}/permissions/{}?{ANYWHERE}", file.id, one["id"].as_str().unwrap_or_default()), body: None }).collect();
    let mut why = None;
    if !calls.is_empty() {
        ctx.change()?;
        why = sent(ctx, uid, &calls)?;
    }
    let now = read_one(ctx, uid, &file.id, ALL)?;
    let left: Vec<&str> = from.iter().filter(|who| who.of(&now).is_some()).map(name).collect();
    if !left.is_empty() {
        return Err(format!("{} is still open to {}: {}", now["title"], left.join(", "), why.unwrap_or_else(|| "Drive took it and still shows it".into())));
    }
    let mut told = json!({"verified": true, "file": shown(&now, uid), "changed": !calls.is_empty()});
    access(&now).into_iter().for_each(|(name, value)| told[name] = value);
    Ok(told)
}

/// Sends the changes; what went wrong with one, for the words that go with what the file shows afterwards.
fn sent(ctx: &mut Ctx<'_>, uid: u64, calls: &[Call]) -> Result<Option<String>, String> {
    match SERVICE.ask_all(ctx, uid, calls) {
        Ok(replies) => Ok(replies.iter().find(|reply| !reply.ok()).map(said_no)),
        Err(why) if heard(&why).is_some() => Err(why),
        Err(why) => Ok(Some(why)),
    }
}

#[cfg(test)]
mod tests;
