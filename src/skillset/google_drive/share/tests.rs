//! A file is shared with the people a call names, in the role it says, and with everyone only when that is said.

use serde_json::json;

use super::*;
use crate::skillset::google_drive::SKILL;
use crate::skillset::google_drive::tests::{Changes, LIST, PLAN, TRIP, drive, kept};
use crate::skillset::testing::{call, call_with};

#[test]
fn a_file_is_shared_in_a_role_and_taken_back() {
    let (kept, changes) = (kept(), Changes::default());
    let mut site = drive(&kept, &changes);
    let shared = call(&SKILL, "share", &[json!(PLAN), json!({"email": "bo@example.com", "role": "commenter", "message": "Please read"})], &mut site).unwrap();
    assert_eq!((shared["verified"].as_bool(), shared["wroteToThem"].as_bool(), shared["link"].as_str()), (Some(true), Some(true), Some("only the people above")));
    assert_eq!(shared["sharedWith"], json!([{"name": null, "email": "bo@example.com", "role": "commenter"}]));
    assert_eq!(changes.lock().unwrap()[1], "notify=true message=Please read");
    // The same once more asks for nothing; another role changes the one that is there and writes to nobody.
    assert_eq!(call(&SKILL, "share", &[json!(PLAN), json!({"email": "Bo@Example.com", "role": "commenter"})], &mut site).unwrap()["changed"], false);
    let more = call(&SKILL, "share", &[json!({"file": PLAN, "email": ["bo@example.com"], "role": "editor"})], &mut site).unwrap();
    assert_eq!((more["sharedWith"][0]["role"].as_str(), more["wroteToThem"].as_bool()), (Some("writer"), Some(false)));
    assert_eq!(changes.lock().unwrap().len(), 3);
    let back = call(&SKILL, "unshare", &[json!(PLAN), json!("bo@example.com")], &mut site).unwrap();
    assert_eq!((back["changed"].as_bool(), back["sharedWith"].clone()), (Some(true), json!([])));
    assert_eq!(call(&SKILL, "unshare", &[json!(PLAN), json!("bo@example.com")], &mut site).unwrap()["changed"], false);
}

#[test]
fn only_an_option_of_its_own_opens_a_file_to_everyone_with_its_link() {
    let (kept, changes) = (kept(), Changes::default());
    let mut site = drive(&kept, &changes);
    for wrong in [json!({"role": "reader"}), json!({"email": "anyone"}), json!({"email": "bo@example.com", "role": "owner"}), json!({"anyoneWithLink": "all"})] {
        assert!(call(&SKILL, "share", &[json!(PLAN), wrong.clone()], &mut site).is_err(), "{wrong}");
    }
    assert!(call_with(&SKILL, "share", &[json!(PLAN), json!({"email": "bo@example.com"})], &mut site, false, false).1, "held for the person's leave");
    assert!(changes.lock().unwrap().is_empty());
    let open = call(&SKILL, "share", &[json!(PLAN), json!({"anyoneWithLink": true})], &mut site).unwrap();
    assert_eq!((open["link"].as_str(), open["sharedWith"].clone(), open["wroteToThem"].as_bool()), (Some("everyone who has it: reader"), json!([]), Some(false)));
    assert_eq!(changes.lock().unwrap()[1], "notify=false message=");
    assert_eq!(call(&SKILL, "unshare", &[json!(PLAN), json!({"anyoneWithLink": true})], &mut site).unwrap()["link"], "only the people above");
    assert!(call(&SKILL, "unshare", &[json!(PLAN), json!("ana@example.com")], &mut site).unwrap_err().contains("keeps its owner"));
}

#[test]
fn what_is_known_of_a_file_is_told_with_its_folders_by_name() {
    let (kept, changes) = (kept(), Changes::default());
    {
        let mut files = kept.lock().unwrap();
        files[1]["parents"] = json!([{"id": TRIP}]);
        files[1]["fileSize"] = json!("2048");
        files[2]["permissions"] = Value::Null;
    }
    let mut site = drive(&kept, &changes);
    let plan = call(&SKILL, "info", &[json!(PLAN)], &mut site).unwrap();
    assert_eq!((plan["name"].as_str(), plan["in"][0]["name"].as_str(), plan["bytes"].as_u64(), plan["inBin"].as_bool()), (Some("Plan"), Some("Trip"), Some(2048), Some(false)));
    assert_eq!(plan["owner"], json!({"name": "Ana Kim", "email": "ana@example.com", "me": true}));
    let both = call(&SKILL, "info", &[json!([LIST, "1GoneGoneGoneGone0009"])], &mut site).unwrap();
    assert!(both[0]["sharedWith"].as_str().unwrap().contains("only to those") && both[1]["why"].as_str().unwrap().contains("another uid"), "{both}");
    assert!(call(&SKILL, "info", &[json!("1GoneGoneGoneGone0009")], &mut site).is_err());
    assert!(changes.lock().unwrap().is_empty());
}
