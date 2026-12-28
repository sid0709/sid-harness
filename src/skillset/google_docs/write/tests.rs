//! A document is made by Drive's service and changed in Docs' editor, both made of answers here; what the editor's own script does
//! on Docs' page is tried in real Chromium (`tests/skill_pages.rs`) and on Docs itself.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::repl::FetchReply;
use crate::skillset::google_docs::SKILL;
use crate::skillset::testing::{FakeSite, call, call_with};

const ID: &str = "1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
const DOCS: &str = "https://docs.google.com";

/// A site whose document reads `before` until it was changed, and `after` from the second look on, as Docs keeps a change a moment later.
fn changed(before: &str, after: &str, answer: Value) -> (FakeSite, Arc<Mutex<Vec<Value>>>) {
    let (edits, looks) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicUsize::new(0)));
    let (kept, seen, before, after) = (edits.clone(), edits.clone(), before.to_string(), after.to_string());
    let site = FakeSite::new()
        .page(DOCS, move |page| {
            assert!(page.function.contains("docs-texteventtarget-iframe"), "the script is the skill's own");
            kept.lock().unwrap().push(json!({"path": page.path, "argument": page.argument}));
            Ok(answer.clone())
        })
        .with(move |request| {
            let done = !seen.lock().unwrap().is_empty() && (request.url.contains("format=html") || looks.fetch_add(1, Ordering::SeqCst) > 0);
            request.url.contains("/export?format=").then(|| FetchReply { status: 200, text: if done { after.clone() } else { before.clone() }, cut: false })
        });
    (site, edits)
}

#[test]
fn a_document_is_made_of_markdown_and_read_back() {
    let mut site = FakeSite::new()
        .page(DOCS, |page| {
            let argument = &page.argument;
            assert!(argument["url"].as_str().unwrap().starts_with("https://clients6.google.com/upload/drive/v2internal/files?uploadType=multipart&convert=true&"), "{argument}");
            let (kind, body) = (argument["type"].as_str().unwrap(), argument["body"].as_str().unwrap());
            assert_eq!((page.path.as_str(), argument["uid"].as_u64(), kind, argument["singleDispatch"].as_bool()), ("/robots.txt", Some(1), "multipart/related; boundary=sid-part-1", Some(true)));
            assert!(body.contains("{\"title\":\"Notes \\\"A\\\"\",\"mimeType\":\"application/vnd.google-apps.document\",\"parents\":[{\"id\":\"folder1\"}]}"), "{body}");
            assert!(body.contains("content-type: text/markdown; charset=UTF-8\r\n\r\n# Plan\n\nsid-part-0 one\n\nTwo\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\r\n--sid-part-1--"), "{body}");
            Ok(json!({"status": 200, "text": json!({"id": ID}).to_string()}))
        })
        .get(&format!("{DOCS}/document/u/1/d/{ID}/export?format=md"), 200, "\u{feff}# Plan\n\nsid-part-0 **one**  \nTwo[a]\n\n| A | B |\n| :---- | :---- |\n| 1 | 2 |\n\n[image1]: <data:image/png;base64,iVBORw0KGgo>");
    let made = call(&SKILL, "create", &[json!("Notes \"A\""), json!("# Plan\nsid-part-0 one\nTwo\n| A | B |\n|---|---|\n| 1 | 2 |"), json!({"uid": 1, "folder": "folder1"})], &mut site).unwrap();
    assert_eq!(made, json!({"verified": true, "docId": ID, "title": "Notes \"A\"", "url": format!("{DOCS}/document/u/1/d/{ID}/edit"), "saved": "# Plan\n\nsid-part-0 **one**\nTwo[a]\n\n| A | B |\n| :---- | :---- |\n| 1 | 2 |\n"}), "as Markdown, so that its looks are seen, and without the data of a picture");
    // A document that was made and is not whole is never made again.
    let mut site = FakeSite::new().page(DOCS, |_| Ok(json!({"status": 200, "text": json!({"id": ID}).to_string()}))).get(&format!("{DOCS}/document/u/0/d/{ID}/export"), 200, "Other");
    let error = call(&SKILL, "create", &[json!("Notes"), json!("Words")], &mut site).unwrap_err();
    assert!(error.contains(&format!("/d/{ID}/edit), but the saved document does not show \"Words\"")) && error.contains("do not make it again"), "{error}");
    // One that Google made and gives no copy of for the moment is there.
    let mut site = FakeSite::new().page(DOCS, |_| Ok(json!({"status": 200, "text": json!({"id": ID}).to_string()}))).get(&format!("{DOCS}/document/u/0/d/{ID}/export"), 429, "<!DOCTYPE html>");
    let made = call(&SKILL, "create", &[json!("Notes"), json!("Words")], &mut site).unwrap();
    assert!(made["verified"] == true && made["docId"] == ID && made["saved"].as_str().unwrap().contains("gave no copy"), "{made}");
    let mut site = FakeSite::new().page(DOCS, |_| Err("Chromium did not answer the page request.".into()));
    assert!(call(&SKILL, "create", &[json!("Notes"), json!("Words")], &mut site).unwrap_err().contains("not sure that the document was made"));
}

#[test]
fn changes_go_to_docs_editor_in_one_call_and_are_done_when_the_saved_document_shows_them() {
    let (mut site, edits) = changed("Plan\n\nWe meet on Monday.\n\n- One\n- Two", "## **Plan**\n\nWe meet on [Friday](https://example.com/a_b).\n\n- One\n- Two\n\n## Next\n\nDone", json!({"changes": 3, "lines": ["We meet on Friday.", "Next", "Done"]}));
    let url = format!("{DOCS}/document/u/1/d/{ID}/edit?tab=t.0#heading=h.1");
    let changes = json!([{"find": "Monday", "replace": "Friday"}, {"after": "Two", "insert": "## Next\n\nDone"}, {"find": "Plan", "style": ["Bold", "h2"], "all": true}]);
    let done = call(&SKILL, "edit", &[json!(url), changes], &mut site).unwrap();
    assert_eq!(done, json!({"verified": true, "url": format!("{DOCS}/document/u/1/d/{ID}/edit?tab=t.0"), "changes": 3, "lines": ["We meet on Friday.", "Next", "Done"], "saved": "## **Plan**\n\nWe meet on [Friday](https://example.com/a_b).\n\n- One\n- Two\n\n## Next\n\nDone", "styled": ["\"Plan\" is bold and heading 2 now"]}));
    let edits = edits.lock().unwrap();
    assert_eq!((edits.len(), edits[0]["path"].as_str()), (1, Some(format!("/document/u/1/d/{ID}/edit?tab=t.0").as_str())));
    let argument = &edits[0]["argument"];
    assert_eq!((&argument["last"], &argument["singleDispatch"], &argument["suggest"]), (&json!("- Two"), &json!(true), &json!(false)));
    assert_eq!(argument["edits"][0], json!({"op": "replace", "find": "Monday", "words": "Friday", "all": false}));
    assert_eq!((&argument["edits"][1]["at"], &argument["edits"][1]["words"], &argument["edits"][1]["list"]), (&json!("after"), &json!("Next Done"), &json!(false)));
    assert!(argument["edits"][1]["html"].as_str().unwrap().starts_with("<h2 style="));
    assert_eq!(argument["edits"][2], json!({"op": "dress", "find": "Plan", "styles": ["bold", "heading 2"], "all": true}));
    assert!(site.sent().iter().all(|request| request.url.contains("&tab=t.0")), "the tab the address names is the one read");
}

#[test]
fn a_change_that_is_only_suggested_is_said_to_be_so() {
    let (mut site, edits) = changed("Old words", "Old words New\\_words", json!({"changes": 1, "lines": ["Old words New_words"]}));
    let done = call(&SKILL, "edit", &[json!(ID), json!({"append": "New_words"}), json!({"suggest": true})], &mut site).unwrap();
    assert!(done["state"].as_str().unwrap().starts_with("suggested") && edits.lock().unwrap()[0]["argument"]["suggest"] == true, "{done}");
    assert!(site.sent().iter().all(|request| request.url.contains("export?format=md")), "the one export that shows suggestions");
}

/// Google gave no more exports after some reads in a few seconds (HTTP 429), and the change was made by hand in a tab (2026-12-28).
#[test]
fn a_change_goes_on_when_google_gives_no_export_for_the_moment() {
    let answer = |kept: bool| json!({"changes": 1, "kept": kept, "lines": ["New line."], "text": "Old.\nNew line.\n"});
    let busy = |kept: bool| FakeSite::new().page(DOCS, move |_| Ok(answer(kept))).get(&format!("{DOCS}/document/d/{ID}/export"), 429, "<!DOCTYPE html>");
    let mut site = busy(true);
    let done = call(&SKILL, "edit", &[json!(ID), json!({"append": "## New\n\nNew line."})], &mut site).unwrap();
    assert_eq!((&done["verified"], &done["saved"]), (&json!(true), &json!("Old.\nNew line.\n")), "Docs' server took it, and the editor says how the text stands");
    assert_eq!((site.sent().len(), site.pages_run()[0].argument["last"].as_str()), (3, Some("")), "the text, the looks and the look afterwards are asked for once each");
    // Nobody said that it was kept: then only the document itself can.
    let error = call(&SKILL, "edit", &[json!(ID), json!({"append": "New line."})], &mut busy(false)).unwrap_err();
    assert!(error.contains("took the changes, but it could not be read again") && error.contains("429"), "{error}");
}

#[test]
fn what_went_wrong_is_said_as_it_was() {
    let edit = |answer: Result<Value, String>, saved: &str| {
        let mut site = FakeSite::new().page(DOCS, move |_| answer.clone()).get(&format!("{DOCS}/document/d/{ID}/export"), 200, saved);
        call(&SKILL, "edit", &[json!(ID), json!({"find": "a", "replace": "b"})], &mut site).unwrap_err()
    };
    let refused = edit(Ok(json!({"failed": "Nothing was changed: \"a\" does not stand in the document."})), "x");
    assert!(refused.contains("Nothing was changed") && !refused.contains("not sure"), "{refused}");
    assert!(edit(Err("Chromium did not answer the page request.".into()), "x").contains("not sure whether the document was changed"));
    assert!(edit(Ok(json!({"changes": 1, "lines": ["b"]})), "a").contains("does not show \"b\""));
    assert!(edit(Ok(json!({"changes": 1, "lines": []})), "a").contains("is as it was"));
}

#[test]
fn a_wrong_change_is_told_before_the_person_is_asked_and_none_goes_out_without_their_leave() {
    let mut site = FakeSite::new();
    for wrong in [json!([]), json!({"find": "a"}), json!({"replace": "b"}), json!({"insert": "x"}), json!({"after": "a", "insert": "  "}), json!({"find": "a", "style": "purple"}), json!({"find": 3, "replace": "x"}), json!("text")] {
        let (outcome, held) = call_with(&SKILL, "edit", &[json!(ID), wrong.clone()], &mut site, false, false);
        assert!(outcome.is_err() && !held, "{wrong}");
    }
    for function in ["edit", "create"] {
        let args = if function == "edit" { [json!(ID), json!({"append": "x"})] } else { [json!("Title"), json!("x")] };
        assert!(call_with(&SKILL, function, &args, &mut site, false, false).1, "{function} waits for the person");
        assert!(call_with(&SKILL, function, &args, &mut site, true, true).0.is_err(), "{function} does nothing in Read only");
    }
    assert!(site.sent().is_empty() && site.pages_run().is_empty());
}
