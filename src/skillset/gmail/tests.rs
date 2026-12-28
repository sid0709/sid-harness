//! The Gmail skill asks Gmail's own page, kept out of sight, for what its list shows and for a thread's print view; what it
//! gives the script is that, shaped as the skill's text says.

use serde_json::{Value, json};

use super::*;
use crate::skillset::testing::{FakeSite, call};

fn row(id: &str, subject: &str) -> Value {
    json!({"threadId": id, "subject": subject, "snippet": "Hello", "timestamp": "2026-12-14T09:41:00.000Z", "participants": [{"name": "Ana", "email": "ana@example.com"}], "isUnread": true})
}

/// Gmail's print view of a thread of two messages.
const PRINTED: &str = r##"<html><head><title>Gmail - Lunch plans</title></head><body><div class="bodycontainer"><div class="maincontent"><table width="100%"><tr><td><font size="+1"><b>Lunch plans</b></font><br><font size="-1" color="#777">2 messages</font></td></tr></table><hr>
<table width="100%" cellpadding="0" cellspacing="0" border="0" class="message"><tr><td><font size="-1"><b>Ana Kim </b>&lt;ana@example.com&gt;</font></td><td align="right"><font size="-1">Mon, Dec 14, 2026 at 9:41 AM</font></td></tr><tr><td colspan="2"><font size="-1" class="recipient"><div>To: Bo Lee &lt;bo@example.com&gt;, "Cy, Jr." &lt;cy@example.com&gt;</div><div>Cc: dee@example.com</div></font></td></tr><tr><td colspan="2"><table width="100%" cellpadding="12" cellspacing="0" border="0"><tr><td><div style="overflow: hidden;"><font size="-1"><p>Shall we meet at <b>noon</b>? See <a href="https://example.com/menu">the menu</a>.</p></font></div></td></tr></table></td></tr></table><hr>
<table width="100%" cellpadding="0" cellspacing="0" border="0" class="message"><tr><td><font size="-1"><b>Bo Lee </b>&lt;bo@example.com&gt;</font></td><td align="right"><font size="-1">Mon, Dec 14, 2026 at 10:02 AM</font></td></tr><tr><td colspan="2"><font size="-1" class="recipient"><div>To: Ana Kim &lt;ana@example.com&gt;</div></font></td></tr><tr><td colspan="2"><table width="100%" cellpadding="12" cellspacing="0" border="0"><tr><td><div style="overflow: hidden;"><font size="-1">Noon works.<br>Bo</font></div></td></tr></table></td></tr></table></div></div></body></html>"##;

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
    assert!(ran.function.starts_with("// Gmail's own page"), "the page script is the skill's own");
    assert!(site.sent().is_empty(), "no request goes out with no page");
    // The words among the options, as `read` takes them.
    call(&SKILL, "search", &[json!(1), json!({"query": "from:ana subject:\"plan\"", "offset": 50})], &mut site).unwrap();
    assert_eq!(site.pages_run()[1].argument, site.pages_run()[0].argument);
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
}

/// The mails come from the print view with no page, a thread's newest message first; what could not be read says so beside the rest.
#[test]
fn mails_are_read_whole_from_the_print_view_with_no_page() {
    let home = |uid: u64| format!("{ORIGIN}/mail/u/{uid}/");
    let own = r#"<script>var GLOBALS=[null,null,"/mail/u/0",2,"0123abcdef",[]];</script>"#;
    let mut site = FakeSite::new()
        .get(&format!("{}?ik=0123abcdef&view=pt&search=all&permthid=thread-f%3A1", home(0)), 200, PRINTED)
        .get(&format!("{}?ik=0123abcdef&view=pt&search=all&permthid=thread-f%3A2", home(0)), 404, "")
        .get(&home(0), 200, own)
        .page(ORIGIN, |_| Ok(json!({"results": [row("thread-f:1", "Lunch plans"), row("thread-f:2", "Gone")], "hasMore": false})));
    let read = call(&SKILL, "read", &[json!(0), json!({"each": 110})], &mut site).unwrap();
    let read = read.as_str().unwrap();
    assert!(read.starts_with("READ 1 of 2 threads, uid 0\n\n== 1. Lunch plans (thread-f:1, unread, messages: 2)\n-- message 2\nBo Lee <bo@example.com> | Mon, Dec 14, 2026 at 10:02 AM\nTo: Ana Kim <ana@example.com>\nNoon works."), "{read}");
    assert!(read.contains("\n-- message 1\nAna Kim <ana@example.com> | Mon, Dec 14, 2026 at 9:41 AM\n") && read.contains("[cut here, "), "{read}");
    assert!(read.contains("== 2. Gone (thread-f:2, unread)\nNOT READ: Gmail answered HTTP 404. Gmail's list shows of it: Hello"), "{read}");
    // One thread by its id, whole, with its subject from the print view; and the key is said nowhere.
    let thread = call(&SKILL, "getThread", &[json!(0), json!("#thread-f:1")], &mut site).unwrap();
    assert!(thread.as_str().unwrap().contains("== 1. Lunch plans (thread-f:1, messages: 2)") && thread.as_str().unwrap().contains("Shall we meet at noon? See the menu."), "{thread}");
    assert!(!thread.to_string().contains("0123abcdef") && !read.contains("0123abcdef"));
    // A page with no key: Gmail as it is with nobody signed in is said so, in the words the run asks the person on.
    let mut site = FakeSite::new().get(&home(1), 200, "<html>Sign in</html>").on("POST", "https://accounts.google.com/", 500, "");
    let error = call(&SKILL, "read", &[json!(1), json!({"ids": ["thread-f:1"]})], &mut site).unwrap_err();
    assert!(error.contains("did not hold what its print view asks for"), "{error}");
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
