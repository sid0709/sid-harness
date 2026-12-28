//! Files of the chat go into Drive as they are or as Google's documents, and Drive's come into the chat.

use serde_json::json;

use super::*;
use crate::skillset::google_drive::SKILL;
use crate::skillset::google_drive::tests::{Changes, LIST, PLAN, TRIP, drive, kept};
use crate::skillset::testing::{call, call_with};

#[test]
fn a_file_of_the_chat_goes_into_a_folder_once_and_is_read_again() {
    let (kept, changes) = (kept(), Changes::default());
    let mut site = drive(&kept, &changes).file("rent.pdf", "application/pdf", b"%PDF-1.7 rent").file("prices.csv", "text/csv", b"item,price\nlamp,12\n");
    assert!(call_with(&SKILL, "upload", &[json!("rent.pdf")], &mut site, false, false).1, "held for the person's leave");
    let sent = call(&SKILL, "upload", &[json!(["rent.pdf", "prices.csv"]), json!({"folder": TRIP})], &mut site).unwrap();
    assert_eq!((sent["verified"].as_bool(), sent["files"][0]["name"].as_str(), sent["files"][0]["bytes"].as_u64(), sent["in"]["name"].as_str()), (Some(true), Some("rent.pdf"), Some(13), Some("Trip")));
    let again = call(&SKILL, "upload", &[json!("rent.pdf"), json!({"folder": TRIP})], &mut site).unwrap();
    assert_eq!((again["files"][0]["changed"].as_bool(), changes.lock().unwrap().len()), (Some(false), 2));
    call(&SKILL, "upload", &[json!({"files": "rent.pdf", "folder": TRIP, "again": true, "name": "Rent.pdf"})], &mut site).unwrap();
    assert_eq!(changes.lock().unwrap().len(), 3);
    // Made into a document of Google's, it goes by its name without the ending.
    let sheet = call(&SKILL, "upload", &[json!("prices.csv"), json!({"convert": true})], &mut site).unwrap();
    assert_eq!((sheet["files"][0]["kind"].as_str(), sheet["files"][0]["name"].as_str(), sheet["in"]["name"].as_str()), (Some("spreadsheet"), Some("prices"), Some("My Drive")));
    assert!(call(&SKILL, "upload", &[json!("rent.pdf"), json!({"convert": true})], &mut site).unwrap_err().contains("no document of rent.pdf"));
    assert!(call(&SKILL, "upload", &[json!("gone.pdf")], &mut site).unwrap_err().contains("gone.pdf"));
    assert!(call(&SKILL, "upload", &[], &mut site).unwrap_err().contains("googleDrive.upload("));
}

#[test]
fn a_file_of_drives_comes_into_the_chat_in_the_format_that_was_asked_for() {
    let (kept, changes) = (kept(), Changes::default());
    {
        let mut files = kept.lock().unwrap();
        files[2]["mimeType"] = json!("application/pdf");
        files[2]["title"] = json!("Rent.pdf");
        files[2]["fileSize"] = json!("13");
    }
    // The browser gives the file whose name the address holds: here the ids.
    let mut site = drive(&kept, &changes).file(PLAN, "", b"a document").file(LIST, "", b"%PDF-1.7 rent");
    let both = call(&SKILL, "download", &[json!([PLAN, LIST])], &mut site).unwrap();
    assert_eq!((both["verified"].as_bool(), both["files"][1]["bytes"].as_u64(), both["files"][1]["of"].as_str()), (Some(true), Some(13), Some("Rent.pdf")));
    kept.lock().unwrap()[2]["fileSize"] = json!("99");
    let short = call(&SKILL, "download", &[json!([PLAN, LIST])], &mut site).unwrap();
    assert!(short["verified"] == false && short["notDone"][0]["why"].as_str().unwrap().contains("not the 99"), "{short}");
    assert!(call(&SKILL, "download", &[json!(TRIP)], &mut site).unwrap_err().contains("googleDrive.listFolder"));
    assert!(call(&SKILL, "download", &[json!(PLAN), json!("xlsx")], &mut site).unwrap_err().contains("as docx, pdf"));
    assert!(call(&SKILL, "download", &[json!(LIST), json!({"as": "docx"})], &mut site).unwrap_err().contains("only as it is"));
    let file = |kind: &str| json!({"id": PLAN, "title": "Plan", "mimeType": format!("{GOOGLE}{kind}")});
    assert_eq!(address(&file("document"), 1, Some("pdf")).unwrap(), format!("https://docs.google.com/document/u/1/d/{PLAN}/export?format=pdf"));
    assert_eq!(address(&file("spreadsheet"), 0, None).unwrap(), format!("https://docs.google.com/spreadsheets/u/0/d/{PLAN}/export?format=xlsx"));
    assert_eq!(address(&file("presentation"), 0, None).unwrap(), format!("https://docs.google.com/presentation/u/0/d/{PLAN}/export/pptx"));
    assert_eq!(address(&json!({"id": LIST, "title": "Rent.pdf", "mimeType": "application/pdf"}), 2, Some("pdf")).unwrap(), format!("https://drive.google.com/uc?id={LIST}&export=download&authuser=2"));
    assert!(changes.lock().unwrap().is_empty());
}
