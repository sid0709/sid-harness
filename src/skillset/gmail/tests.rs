//! The Gmail skill asks Gmail's own page, kept out of sight, for what its list shows and for a thread's print view; what it
//! gives the script is that, shaped as the skill's text says.

use serde_json::{Value, json};

use super::*;
use crate::skillset::testing::{FakeSite, call};

fn row(id: &str, subject: &str) -> Value {
    json!({"threadId": id, "subject": subject, "snippet": "Hello", "timestamp": "2026-12-14T09:41:00.000Z", "participants": [{"name": "Ana", "email": "ana@example.com"}], "isUnread": true})
}

#[test]
fn a_search_runs_in_the_accounts_gmail_page_and_says_where_the_next_page_starts() {
    let mut site = FakeSite::new().page(ORIGIN, |call| {
        assert_eq!(call.argument["op"], "search");
        Ok(json!({"results": [row("thread-f:1", "One"), row("thread-f:2", "Two"), row("thread-f:3", "Three")], "total": 120, "hasMore": true}))
    });
    let found = call(&SKILL, "search", &[json!(1), json!("from:ana subject:\"plan\""), json!({"offset": 50})], &mut site).unwrap();
    assert_eq!(found["results"].as_array().unwrap().len(), 3);
    assert_eq!((found["total"].clone(), found["hasMore"].clone(), found["nextOffset"].clone()), (json!(120), json!(true), json!(53)));
    let ran = &site.pages_run()[0];
    assert_eq!((ran.origin.as_str(), ran.path.as_str()), (ORIGIN, "/mail/u/1/"));
    assert_eq!(ran.argument, json!({"op": "search", "uid": 1, "query": "from:ana subject:\"plan\"", "offset": 50, "pageSize": 50}));
    assert!(ran.function.contains("print view") && ran.function.starts_with("// Gmail's own page"), "the page script is the skill's own");
    assert!(site.sent().is_empty(), "no request goes out with no page");
}

#[test]
fn the_inbox_is_a_search_of_the_inbox_and_an_empty_one_has_nothing_more() {
    let mut site = FakeSite::new().page(ORIGIN, |call| {
        assert_eq!((call.argument["query"].as_str(), call.argument["uid"].as_u64()), (Some("in:inbox"), Some(0)));
        Ok(json!({"results": [], "hasMore": false}))
    });
    let found = call(&SKILL, "getInbox", &[json!(0)], &mut site).unwrap();
    assert_eq!(found, json!({"results": [], "hasMore": false, "total": 0, "nextOffset": 0}));
}

#[test]
fn a_thread_is_asked_for_by_its_permanent_id_whatever_form_the_script_gives() {
    assert_eq!(thread_id("thread-f:1786439238591233442").unwrap(), "thread-f:1786439238591233442");
    assert_eq!(thread_id("#thread-f:1786439238591233442").unwrap(), "thread-f:1786439238591233442");
    assert_eq!(thread_id("18cab5f2a3b4c5d6").unwrap(), format!("thread-f:{}", u64::from_str_radix("18cab5f2a3b4c5d6", 16).unwrap()));
    assert!(thread_id("FMfcgzQXJWDsKmlbz").is_err());
    let mut site = FakeSite::new().page(ORIGIN, |call| {
        assert_eq!((call.argument["op"].as_str(), call.argument["bodyFormat"].as_str()), (Some("thread"), Some("raw")));
        Ok(json!({"threadId": call.argument["threadId"], "subject": "Plan", "messages": []}))
    });
    let thread = call(&SKILL, "getThread", &[json!("2"), json!("#thread-f:42"), json!({"bodyFormat": "raw"})], &mut site).unwrap();
    assert_eq!(thread["threadId"], "thread-f:42");
    assert_eq!(site.pages_run()[0].path, "/mail/u/2/");
}

#[test]
fn what_the_page_could_not_read_is_the_scripts_error() {
    let mut site = FakeSite::new().page(ORIGIN, |_| Ok(json!({"failed": "Gmail is not signed in for uid 0 in Sid"})));
    let error = call(&SKILL, "getInbox", &[json!(0)], &mut site).unwrap_err();
    assert!(error.contains("not signed in"), "{error}");
    let mut site = FakeSite::new();
    assert!(call(&SKILL, "search", &[json!(0)], &mut site).unwrap_err().contains("the query is missing"));
}

#[test]
fn writing_is_an_address_for_the_persons_tab_and_sends_nothing() {
    let mut site = FakeSite::new();
    let compose = call(&SKILL, "composeUrl", &[json!(1), json!({"to": ["a@x.com", "b@x.com"], "subject": "Lunch & plans", "body": "Line one\nLine two"})], &mut site).unwrap();
    assert_eq!(compose["url"], "https://mail.google.com/mail/u/1/?view=cm&fs=1&to=a%40x.com%2Cb%40x.com&su=Lunch%20%26%20plans&body=Line%20one%0ALine%20two");
    let thread = call(&SKILL, "threadUrl", &[json!(0), json!("thread-f:255")], &mut site).unwrap();
    assert_eq!(thread["url"], "https://mail.google.com/mail/u/0/#all/ff");
    assert!(site.sent().is_empty() && site.pages_run().is_empty());
}
