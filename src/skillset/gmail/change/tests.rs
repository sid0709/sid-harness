//! What is asked of Gmail's list for a change, and what is said of it afterwards; the page's own script was tried on Gmail itself.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::skillset::gmail::{ORIGIN, SKILL};
use crate::skillset::testing::{FakeSite, call, call_with};

/// A Gmail that does what is asked and lists the threads whose id `stands` says yes to.
fn gmail(stands: fn(&str) -> bool) -> (FakeSite, Arc<Mutex<Vec<Value>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let heard = asked.clone();
    let site = FakeSite::new().page(ORIGIN, move |call| {
        let first = !heard.lock().unwrap().iter().any(|step: &Value| step["op"] == "do" && step.get("label").is_some());
        heard.lock().unwrap().push(call.argument.clone());
        let rows: Vec<Value> = call.argument["threads"].as_array().unwrap().iter().map(|ids| if stands(ids[0].as_str().unwrap()) { json!({"unread": false}) } else { Value::Null }).collect();
        Ok(if call.argument["op"] == "do" { json!({"done": call.argument.get("label").is_none() || first}) } else { json!({"threads": rows}) })
    });
    (site, asked)
}

fn row(id: &str, subject: &str) -> Value {
    json!({"threadId": id, "subject": subject, "isUnread": true})
}

#[test]
fn rows_of_a_search_are_sorted_together_and_gmail_is_asked_how_they_stand() {
    let (mut site, asked) = gmail(|_| true);
    let done = call(&SKILL, "change", &[json!(0), json!([row("thread-f:255", "Lunch \"plans\""), row("thread-f:16", "Sale")]), json!({"read": true, "archive": true})], &mut site).unwrap();
    assert_eq!(done, json!({"verified": true, "state": "marked as read, archived", "conversations": ["Lunch \"plans\"", "Sale"]}));
    let asked = asked.lock().unwrap();
    assert_eq!((asked.len(), asked[0]["act"].as_u64(), asked[1]["act"].as_u64(), asked[2]["op"].as_str()), (3, Some(1), Some(7), Some("look")));
    assert_eq!(asked[0]["threads"], json!([["thread-f:255", "ff"], ["thread-f:16", "10"]]));
    assert_eq!(asked[0]["query"], "in:anywhere {subject:\"Lunch plans\" subject:\"Sale\"}");
    assert_eq!(asked[2]["query"], "in:anywhere is:read -in:inbox {subject:\"Lunch plans\" subject:\"Sale\"} newer_than:9000d");
    assert_eq!((asked[1]["singleDispatch"].as_bool(), asked[2]["singleDispatch"].as_bool()), (Some(true), Some(false)));
    assert!(site.sent().is_empty(), "the rows said the subjects");
}

#[test]
fn a_thread_named_by_its_id_alone_is_found_by_the_subject_it_has() {
    let (site, asked) = gmail(|id| id == "thread-f:255");
    let mut site = site
        .get("https://mail.google.com/mail/u/0/?ik=0123abcdef&view=pt&search=all&permthid=thread-f%3A255", 200, "<title>Gmail - Lunch plans</title><table class=\"message\"><tr><td>Hello</td></tr></table>")
        .get("https://mail.google.com/mail/u/0/?ik=", 404, "")
        .get("https://mail.google.com/mail/u/0/", 200, r#"["/mail/u/0",2,"0123abcdef"]"#);
    let done = call(&SKILL, "change", &[json!(0), json!("ff"), json!({"trash": true})], &mut site).unwrap();
    assert_eq!((done["state"].as_str(), done["conversations"][0].as_str()), (Some("in the trash"), Some("Lunch plans")));
    assert_eq!(asked.lock().unwrap()[1]["query"], "in:anywhere in:trash subject:\"Lunch plans\" newer_than:9000d");
    // One that is gone, and one Gmail does not list afterwards, are named beside the one that is done.
    let some = call(&SKILL, "change", &[json!(0), json!(["ff", "10", row("thread-f:17", "Sale")]), json!({"star": true})], &mut site).unwrap();
    assert_eq!((some["verified"].as_bool(), some["conversations"].as_array().map(Vec::len), some["notDone"].as_array().map(Vec::len)), (Some(false), Some(1), Some(2)), "{some}");
    assert!(!some.to_string().contains("0123abcdef"));
}

#[test]
fn a_label_is_done_when_nothing_is_left_to_do_for_it() {
    let (mut site, asked) = gmail(|_| true);
    let done = call(&SKILL, "change", &[json!(0), json!([row("thread-f:255", "Lunch")]), json!({"label": "Family"})], &mut site).unwrap();
    assert_eq!(done["state"], "with the label \"Family\"");
    let asked = asked.lock().unwrap();
    assert_eq!(asked.iter().map(|step| (step["op"].as_str().unwrap(), step["label"].as_str().unwrap_or("-"), step["on"].as_bool())).collect::<Vec<_>>(), [("do", "Family", Some(true)), ("look", "-", None), ("do", "Family", Some(true))]);
}

#[test]
fn a_change_that_cannot_be_meant_is_refused_before_the_person_is_asked() {
    let mut site = FakeSite::new();
    let one = json!([row("thread-f:255", "Lunch")]);
    for (threads, wanted, why) in [(&one, json!({}), "say what is to be done"), (&one, json!({"archive": true, "trash": true}), "one place"), (&one, json!({"read": "yes"}), "true or false"), (&json!([]), json!({"archive": true}), "1 to 50"), (&json!("the newest"), json!({"archive": true}), "is not a thread's id")] {
        let (outcome, held) = call_with(&SKILL, "change", &[json!(0), threads.clone(), wanted], &mut site, false, false);
        let error = outcome.unwrap_err();
        assert!(!held && error.contains(why), "{error}");
    }
    assert!(call_with(&SKILL, "change", &[json!(0), one, json!({"archive": true})], &mut site, false, false).1);
    assert!(site.pages_run().is_empty() && site.sent().is_empty());
}
