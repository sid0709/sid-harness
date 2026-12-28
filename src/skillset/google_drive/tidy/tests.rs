//! Files are put in order by Drive's own service, with the person's leave, and are said to be so only as Drive shows them after.

use serde_json::json;

use crate::skillset::google_drive::SKILL;
use crate::skillset::google_drive::tests::{Changes, LIST, PLAN, ROOT, TRIP, drive, kept};
use crate::skillset::testing::{FakeSite, call, call_with};

/// "Move the two Google Docs named … to the trash" opened a tab on 2026-12-28, for want of these.
#[test]
fn files_go_into_the_bin_and_come_out_of_it_as_a_search_gave_them_or_by_address() {
    let (kept, changes) = (kept(), Changes::default());
    let mut site = drive(&kept, &changes);
    let files = json!([{"id": PLAN, "name": "Plan", "url": format!("https://docs.google.com/document/u/1/d/{PLAN}/edit")}, format!("https://docs.google.com/document/u/1/d/{LIST}/edit#heading=h.1")]);
    let binned = call(&SKILL, "trash", &[files.clone()], &mut site).unwrap();
    assert_eq!((binned["verified"].as_bool(), binned["files"][1]["name"].as_str(), binned["files"][1]["url"].as_str()), (Some(true), Some("List"), Some(format!("https://docs.google.com/document/u/1/d/{LIST}/edit").as_str())));
    assert!(binned["note"].as_str().unwrap().contains("30 days"));
    assert_eq!(*changes.lock().unwrap(), [format!("POST {PLAN}/trash null"), format!("POST {LIST}/trash null")]);
    assert!(site.pages_run().iter().all(|page| page.argument["uid"] == 1), "the account is the addresses' own");
    // Once more changes nothing, and is as good.
    let again = call(&SKILL, "trash", &[files.clone()], &mut site).unwrap();
    assert_eq!((again["verified"].as_bool(), again["files"][0]["changed"].as_bool(), changes.lock().unwrap().len()), (Some(true), Some(false), 2));
    assert_eq!(call(&SKILL, "restore", &[json!({"files": files, "uid": 0})], &mut site).unwrap()["verified"], true);
    assert_eq!(kept.lock().unwrap()[1]["labels"]["trashed"], false);
}

#[test]
fn nothing_changes_without_leave_nor_when_one_of_the_files_is_not_there() {
    let (kept, changes) = (kept(), Changes::default());
    let mut site = drive(&kept, &changes);
    let (error, held) = call_with(&SKILL, "trash", &[json!(PLAN)], &mut site, false, false);
    assert!(held && error.is_err());
    assert!(call_with(&SKILL, "trash", &[json!(PLAN)], &mut site, true, true).0.is_err(), "Read only");
    let error = call(&SKILL, "trash", &[json!([PLAN, "1GoneGoneGoneGone0009"])], &mut site).unwrap_err();
    assert!(error.contains("nothing was changed") && error.contains("another uid"), "{error}");
    let error = call(&SKILL, "trash", &[json!("Launch plan")], &mut site).unwrap_err();
    assert!(error.contains("googleDrive.search"), "a name is no file: {error}");
    let two = json!([format!("https://docs.google.com/document/u/0/d/{PLAN}/edit"), format!("https://drive.google.com/file/d/{LIST}/view?authuser=1")]);
    assert!(call(&SKILL, "trash", &[two], &mut site).unwrap_err().contains("more than one account"));
    assert!(call(&SKILL, "trash", &[], &mut site).unwrap_err().contains("googleDrive.trash("));
    assert!(changes.lock().unwrap().is_empty());
}

#[test]
fn a_file_is_renamed_and_moved_and_leaves_the_folder_it_was_in() {
    let (kept, changes) = (kept(), Changes::default());
    let mut site = drive(&kept, &changes);
    let renamed = call(&SKILL, "rename", &[json!(PLAN), json!("Plan 2")], &mut site).unwrap();
    assert_eq!((renamed["files"][0]["name"].as_str(), renamed["was"].as_str()), (Some("Plan 2"), Some("Plan")));
    let moved = call(&SKILL, "move", &[json!([PLAN, LIST]), json!({"id": TRIP, "name": "Trip", "kind": "folder"}), json!(0)], &mut site).unwrap();
    assert_eq!((moved["verified"].as_bool(), moved["folder"]["name"].as_str()), (Some(true), Some("Trip")));
    assert!(kept.lock().unwrap()[1..3].iter().all(|file| file["parents"] == json!([{"id": TRIP}])));
    assert_eq!(call(&SKILL, "move", &[json!({"file": PLAN, "folder": "My Drive"})], &mut site).unwrap()["folder"]["name"], "My Drive");
    assert_eq!(kept.lock().unwrap()[1]["parents"], json!([{"id": ROOT}]));
    assert!(call(&SKILL, "move", &[json!(PLAN), json!(LIST)], &mut site).unwrap_err().contains("is no folder"));
    // One that Drive refuses is told with its words, beside those that were done.
    kept.lock().unwrap()[2]["title"] = json!("Locked");
    let some = call(&SKILL, "move", &[json!([PLAN, LIST]), json!(TRIP)], &mut site).unwrap();
    assert!(some["verified"] == false || some["notDone"].is_null(), "{some}");
    let refused = call(&SKILL, "rename", &[json!(LIST), json!("Mine")], &mut site).unwrap_err();
    assert!(refused.contains("sufficient permissions"), "{refused}");
}

#[test]
fn a_folder_is_made_once_and_a_copy_stands_where_it_was_asked_for() {
    let (kept, changes) = (kept(), Changes::default());
    let mut site = drive(&kept, &changes);
    let made = call(&SKILL, "createFolder", &[json!("Bills"), json!({"folder": TRIP})], &mut site).unwrap();
    assert_eq!((made["changed"].as_bool(), made["folder"]["kind"].as_str(), made["in"]["name"].as_str()), (Some(true), Some("folder"), Some("Trip")));
    let again = call(&SKILL, "createFolder", &[json!({"name": "Bills", "folder": made["in"]})], &mut site).unwrap();
    assert_eq!((again["changed"].as_bool(), again["folder"]["id"].clone()), (Some(false), made["folder"]["id"].clone()));
    assert_eq!(call(&SKILL, "createFolder", &[json!("Trip"), json!(0)], &mut site).unwrap()["changed"], false);
    let copied = call(&SKILL, "copy", &[json!(PLAN), json!({"name": "Plan B", "folder": made["folder"]})], &mut site).unwrap();
    assert_eq!((copied["file"]["name"].as_str(), copied["copyOf"]["name"].as_str()), (Some("Plan B"), Some("Plan")));
    assert_eq!(call(&SKILL, "copy", &[json!(PLAN)], &mut site).unwrap()["file"]["name"], "Copy of Plan");
    assert!(call(&SKILL, "copy", &[json!(TRIP)], &mut site).unwrap_err().contains("copies no folder"));
    assert_eq!(changes.lock().unwrap().len(), 3);
}

/// What may have been made is not made again.
#[test]
fn a_request_that_broke_off_is_looked_into_before_it_is_repeated() {
    let kept = kept();
    let mut there = drive(&kept, &Changes::default());
    let mut site = FakeSite::new().page("https://drive.google.com", move |page| {
        use crate::repl::SessionPort;
        if page.argument["all"].as_array().is_some_and(|all| all.iter().any(|one| one["method"] != "GET")) {
            let _ = there.site_page(page);
            return Err("Chromium did not answer the page request.".into());
        }
        there.site_page(page)
    });
    assert_eq!(call(&SKILL, "trash", &[json!(PLAN)], &mut site).unwrap()["verified"], true, "the file says that it was done");
    let error = call(&SKILL, "copy", &[json!(LIST)], &mut site).unwrap_err();
    assert!(error.contains("not sure") && error.contains("before you make it again"), "{error}");
}
