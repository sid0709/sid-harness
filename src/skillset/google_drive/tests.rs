use serde_json::json;

use super::*;
use crate::skillset::testing::{FakeSite, call};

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
fn search_my_drive_recent_and_a_folder_are_drives_own_pages_for_the_account() {
    let mut site = FakeSite::new()
        .get("https://drive.google.com/drive/u/1/search?q=plan%20%C3%A9t%C3%A9", 200, PAGE)
        .get("https://drive.google.com/drive/u/0/my-drive", 200, PAGE)
        .get("https://drive.google.com/drive/u/0/recent", 200, PAGE)
        .get("https://drive.google.com/drive/u/2/folders/15uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl", 200, PAGE);
    assert_eq!(call(&SKILL, "search", &[json!("plan été"), json!(1)], &mut site).unwrap()["count"], 2);
    assert_eq!(call(&SKILL, "myDrive", &[], &mut site).unwrap()["files"][1]["kind"], "document");
    assert_eq!(call(&SKILL, "recent", &[json!(0)], &mut site).unwrap()["count"], 2);
    let folder = call(&SKILL, "listFolder", &[json!("https://drive.google.com/drive/u/2/folders/15uNXeRBIhVvZJIhL4yTw4IsStMhUaaxl?usp=sharing")], &mut site).unwrap();
    assert_eq!(folder["count"], 2);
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
