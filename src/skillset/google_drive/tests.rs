use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::skillset::testing::{FakeSite, call};

/// The files of a made-up Drive, as its service tells of them, and every request that was to change something.
pub(super) type Kept = Arc<Mutex<Vec<Value>>>;
pub(super) type Changes = Arc<Mutex<Vec<String>>>;
/// Ids as long as Drive's.
pub(super) const ROOT: &str = "0AMyDriveRoot00001";
pub(super) const PLAN: &str = "1PlanPlanPlanPlan0001";
pub(super) const LIST: &str = "1ListListListList0002";
pub(super) const TRIP: &str = "1TripTripTripTrip0003";

/// A Drive with two documents and a folder at its top.
pub(super) fn kept() -> Kept {
    let file = |id: &str, title: &str, kind: &str, parents: Value| json!({
        "id": id, "title": title, "mimeType": format!("application/vnd.google-apps.{kind}"), "parents": parents, "labels": {"trashed": false, "starred": false},
        "ownedByMe": true, "owners": [{"displayName": "Ana Kim", "emailAddress": "ana@example.com"}], "capabilities": {"canEdit": true, "canShare": true},
        "permissions": [{"id": "1", "type": "user", "role": "owner", "emailAddress": "ana@example.com", "name": "Ana Kim"}],
    });
    let top = json!([{"id": ROOT}]);
    Arc::new(Mutex::new(vec![file(ROOT, "My Drive", "folder", json!([])), file(PLAN, "Plan", "document", top.clone()), file(LIST, "List", "document", top.clone()), file(TRIP, "Trip", "folder", top)]))
}

/// Drive's service, which keeps what it is asked for as the real one does.
pub(super) fn drive(kept: &Kept, changes: &Changes) -> FakeSite {
    let (kept, changes) = (kept.clone(), changes.clone());
    let answer = move |one: &Value| -> Value {
        let (method, url) = (one["method"].as_str().unwrap(), url::Url::parse(one["url"].as_str().unwrap()).unwrap());
        let query = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
        assert_eq!(query("supportsAllDrives").as_deref(), Some("true"), "{url}");
        let body: Value = one["body"].as_str().map_or(Value::Null, |body| serde_json::from_str(body).unwrap());
        let parts: Vec<String> = url.path().trim_start_matches("/upload").trim_start_matches("/drive/v2internal/files").split('/').filter(|part| !part.is_empty()).map(str::to_string).collect();
        let mut files = kept.lock().unwrap();
        if method != "GET" {
            changes.lock().unwrap().push(format!("{method} {} {body}", parts.join("/")));
        }
        let ok = |value: Value| json!({"status": 200, "text": value.to_string()});
        let no = |status: u16, said: &str| json!({"status": status, "text": json!({"error": {"message": said}}).to_string()});
        let Some(id) = parts.first() else {
            if method == "GET" {
                let q = query("q").unwrap();
                let found: Vec<Value> = files.iter().filter(|file| q.contains(&format!("title = '{}'", file["title"].as_str().unwrap())) && file["labels"]["trashed"] == false && file["parents"].as_array().unwrap().iter().any(|parent| q.contains(&format!("'{}' in parents", parent["id"].as_str().unwrap())))).cloned().collect();
                return ok(json!({"items": found}));
            }
            let id = format!("1NewNewNewNewNew{:05}", files.len());
            let mut new = json!({"id": id, "labels": {"trashed": false}, "ownedByMe": true, "permissions": []});
            body.as_object().unwrap().iter().for_each(|(name, value)| new[name] = value.clone());
            if let Some(data) = one["file"]["data"].as_str() {
                assert_eq!(query("uploadType").as_deref(), Some("multipart"));
                use base64::Engine;
                new["fileSize"] = json!(base64::engine::general_purpose::STANDARD.decode(data).unwrap().len().to_string());
            }
            files.push(new);
            return ok(json!({"id": id}));
        };
        let id = if id == "root" { ROOT } else { id.as_str() };
        let Some(at) = files.iter().position(|file| file["id"] == json!(id)) else { return no(404, "File not found") };
        match (method, parts.get(1).map(String::as_str)) {
            ("GET", None) => ok(files[at].clone()),
            ("POST", Some(verb @ ("trash" | "untrash"))) => {
                files[at]["labels"]["trashed"] = json!(verb == "trash");
                ok(json!({"id": id}))
            }
            ("POST", Some("copy")) => {
                let mut copy = files[at].clone();
                let new = format!("1CopyCopyCopyCopy{:04}", files.len());
                copy["id"] = json!(new);
                copy["title"] = body.get("title").cloned().unwrap_or_else(|| json!(format!("Copy of {}", copy["title"].as_str().unwrap())));
                if let Some(parents) = body.get("parents") {
                    copy["parents"] = parents.clone();
                }
                files.push(copy);
                ok(json!({"id": new}))
            }
            ("PATCH", None) => {
                if files[at]["title"] == "Locked" {
                    return no(403, "The user does not have sufficient permissions for this file.");
                }
                if let Some(title) = body.get("title") {
                    files[at]["title"] = title.clone();
                }
                if let Some(out) = query("removeParents") {
                    files[at]["parents"].as_array_mut().unwrap().retain(|parent| !out.contains(parent["id"].as_str().unwrap()));
                }
                if let Some(into) = query("addParents") {
                    files[at]["parents"].as_array_mut().unwrap().push(json!({"id": into}));
                }
                ok(json!({"id": id}))
            }
            ("POST", Some("permissions")) => {
                changes.lock().unwrap().push(format!("notify={} message={}", query("sendNotificationEmails").unwrap(), query("emailMessage").unwrap_or_default()));
                let mut new = body.clone();
                new["emailAddress"] = body["value"].clone();
                new["id"] = json!(if body["type"] == "anyone" { "anyoneWithLink".to_string() } else { format!("p{}", files[at]["permissions"].as_array().unwrap().len()) });
                files[at]["permissions"].as_array_mut().unwrap().push(new);
                ok(json!({}))
            }
            ("PATCH", Some("permissions")) => {
                let one = files[at]["permissions"].as_array_mut().unwrap().iter_mut().find(|one| one["id"] == json!(parts[2])).unwrap();
                one["role"] = body["role"].clone();
                one["additionalRoles"] = body.get("additionalRoles").cloned().unwrap_or(json!([]));
                ok(json!({}))
            }
            ("DELETE", Some("permissions")) => {
                files[at]["permissions"].as_array_mut().unwrap().retain(|one| one["id"] != json!(parts[2]));
                json!({"status": 204, "text": ""})
            }
            other => panic!("Drive was asked {other:?}"),
        }
    };
    FakeSite::new().page(ORIGIN, move |call| {
        Ok(match call.argument["all"].as_array() {
            Some(all) => json!({"all": all.iter().map(&answer).collect::<Vec<_>>()}),
            None => answer(&call.argument),
        })
    })
}

/// A Drive page as it held its list on 2026-12-17 (a public folder's, two rows cut short): the list escaped as `\x5b`
/// and `\x22`, a slash as `\/`.
const PAGE: &str = r#"<html><script nonce="n">window['_DRIVE_ivd'] = '\x5b\x5b\x5b\x221oow464Z4Et95RAwtRZn6dLOFb_YYpLwL\x22,\x5b\x2215uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl\x22\x5d,\x22deep_folder\x22,\x22application\/vnd.google-apps.folder\x22,0,null,0,0,0,1656151122200,1656151226873\x5d,\x5b\x221DocIdDocIdDocIdDocId\x22,\x5b\x22root\x22\x5d,\x22Plan été\x22,\x22application\/vnd.google-apps.document\x22,0,null,0,0,0,1656151122200,1656151226873\x5d\x5d,null,null,null,\x5b\x5d\x5d';</script></html>"#;

#[test]
fn the_list_of_a_drive_page_is_read_from_its_escaped_text() {
    let files = files_of(PAGE, 1).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["name"], "deep_folder");
    assert_eq!(files[0]["kind"], "folder");
    assert_eq!(files[0]["folders"], json!(["15uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl"]));
    assert_eq!(files[0]["url"], "https://drive.google.com/drive/u/1/folders/1oow464Z4Et95RAwtRZn6dLOFb_YYpLwL");
    assert_eq!(files[0]["created"], "2022-06-25T09:58:42.2Z");
    assert_eq!(files[1]["name"], "Plan été");
    assert_eq!(files[1]["kind"], "document");
    assert_eq!(files[1]["url"], "https://docs.google.com/document/u/1/d/1DocIdDocIdDocIdDocId/edit");
    assert!(files_of("<html>no list</html>", 0).is_none());
    assert_eq!(files_of("window['_DRIVE_ivd'] = '\\x5bnull\\x5d';", 0), Some(Vec::new()), "an empty folder");
}

#[test]
fn a_search_is_asked_of_drives_service_in_its_page_for_the_account() {
    let answer = json!({"nextPageToken": "more", "items": [
        {"id": "1SheetSheetSheet", "title": "Budget", "mimeType": "application/vnd.google-apps.spreadsheet", "parents": [{"id": "root"}], "ownedByMe": true, "createdDate": "2026-12-01T09:00:00.000Z", "modifiedDate": "2026-12-02T09:00:00.000Z"},
        {"title": "no id"},
    ]});
    let mut site = FakeSite::new().page("https://drive.google.com", move |call| {
        let url = call.argument["url"].as_str().unwrap();
        assert_eq!((call.path.as_str(), call.argument["uid"].as_u64()), ("/robots.txt", Some(1)));
        assert!(url.starts_with("https://clients6.google.com/drive/v2internal/files?q=mimeType%20%3D"), "{url}");
        assert!(url.contains("orderBy=modifiedDate%20desc"), "a search for no word comes the last changed first: {url}");
        assert!(call.function.contains("SAPISIDHASH"), "the page script is the skill's own");
        Ok(json!({"status": 200, "text": answer.to_string()}))
    });
    let found = call(&SKILL, "search", &[json!("type:pdf"), json!(1)], &mut site).unwrap();
    assert_eq!(found, json!({"count": 1, "hasMore": true, "files": [{
        "id": "1SheetSheetSheet", "name": "Budget", "kind": "spreadsheet", "mimeType": "application/vnd.google-apps.spreadsheet", "folders": ["root"], "owner": "me",
        "created": "2026-12-01T09:00:00.000Z", "modified": "2026-12-02T09:00:00.000Z", "url": "https://docs.google.com/spreadsheets/u/1/d/1SheetSheetSheet/edit",
    }]}));
    // The words among the options, as a script writes them as readily; and with none, how to call it.
    assert_eq!(call(&SKILL, "search", &[json!({"query": "type:pdf", "uid": 1})], &mut site).unwrap()["count"], 1);
    assert!(call(&SKILL, "search", &[json!({"title": "Budget"})], &mut site).unwrap_err().contains("googleDrive.search(\"budget"));
    let mut site = FakeSite::new().page("https://drive.google.com", |_| Ok(json!({"status": 400, "text": "{\"error\": \"Invalid query\"}"})));
    let error = call(&SKILL, "search", &[json!("plan")], &mut site).unwrap_err();
    assert!(error.contains("HTTP 400") && error.contains("Invalid query"), "{error}");
}

/// A run of 2026-12-28 asked for the spreadsheets of the month, was told of none, and asked six more ways, 55 seconds in all.
#[test]
fn nothing_found_is_said_with_what_was_looked_through() {
    let mut site = FakeSite::new().page("https://drive.google.com", |call| {
        let url = call.argument["url"].as_str().unwrap();
        assert!(url.contains("maxResults=50&") || url.contains("maxResults=500&"), "{url}");
        Ok(json!({"status": 200, "text": "{\"items\": []}"}))
    });
    let none = call(&SKILL, "search", &[json!("type:spreadsheet created:2026-12"), json!(1)], &mut site).unwrap();
    let note = none["note"].as_str().unwrap();
    assert!(none["count"] == 0 && note.contains("the whole answer") && note.contains("uid 1") && note.contains("not the bin"), "{none}");
    assert!(none["asked"].as_str().unwrap().contains("creationDate >= '2026-12-01T00:00:00"), "{none}");
    let words = call(&SKILL, "search", &[json!("rent"), json!({"uid": 1, "limit": 5000})], &mut site).unwrap();
    assert!(words["note"].as_str().unwrap().contains("Fewer words"), "{words}");
    let binned = call(&SKILL, "search", &[json!("is:trashed after:2026-12-01")], &mut site).unwrap();
    let note = binned["note"].as_str().unwrap();
    assert!(!note.contains("not the bin") && note.contains("last change"), "{binned}");
}

#[test]
fn my_drive_recent_and_a_folder_are_drives_own_pages_for_the_account() {
    let mut site = FakeSite::new()
        .get("https://drive.google.com/drive/u/0/my-drive", 200, PAGE)
        .get("https://drive.google.com/drive/u/0/recent", 200, PAGE)
        .get("https://drive.google.com/drive/u/2/folders/15uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl", 200, PAGE);
    assert_eq!(call(&SKILL, "myDrive", &[], &mut site).unwrap()["files"][1]["kind"], "document");
    assert_eq!(call(&SKILL, "recent", &[json!(0)], &mut site).unwrap()["count"], 2);
    let folder = call(&SKILL, "listFolder", &[json!("https://drive.google.com/drive/u/2/folders/15uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl?usp=sharing")], &mut site).unwrap();
    assert_eq!(folder["count"], 2);
    let found = json!({"id": "15uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl", "name": "Trip", "kind": "folder", "url": "https://drive.google.com/drive/u/2/folders/15uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl"});
    assert_eq!(call(&SKILL, "listFolder", &[found], &mut site).unwrap()["count"], 2, "a folder as a search gave it");
    assert!(site.sent().iter().all(|call| call.method == "GET"));
}

#[test]
fn a_page_with_no_list_says_to_read_drive_in_a_tab_and_no_login_asks_for_the_sign_in() {
    let mut site = FakeSite::new().get("https://drive.google.com/drive/u/0/recent", 200, "<html>a page of Drive</html>");
    let error = call(&SKILL, "recent", &[], &mut site).unwrap_err();
    assert!(error.contains("held no list") && error.contains("in a tab"), "{error}");
    let heard = |error: &str| crate::skillset::sign_in::heard(error).map(|skill| skill.name);
    let mut site = FakeSite::new()
        .get("https://drive.google.com/drive/u/0/my-drive", 200, "<a href=\"https://accounts.google.com/ServiceLogin?service=wise\">")
        .on("POST", "https://accounts.google.com/ListAccounts", 200, r#"["gaia.l.a.r",[]]"#);
    let error = call(&SKILL, "myDrive", &[], &mut site).unwrap_err();
    assert_eq!(heard(&error), Some("google-drive"), "{error}");
}

#[test]
fn a_folder_is_named_by_its_address_or_its_id() {
    assert_eq!(folder_of("15uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl").unwrap(), ("15uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl".into(), None));
    assert_eq!(folder_of("https://drive.google.com/drive/u/3/folders/abcdefghij12").unwrap(), ("abcdefghij12".into(), Some(3)));
    assert!(folder_of("https://drive.google.com/file/d/abcdefghij12/view").is_err());
}
