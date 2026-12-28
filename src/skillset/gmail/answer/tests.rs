//! An answer goes through the box of a conversation, made of answers here, and is done only when the conversation shows it. What the
//! page's own script does was tried on Gmail itself (2026-12-28).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::repl::FetchReply;
use crate::skillset::gmail::{ORIGIN, SKILL};
use crate::skillset::testing::{FakeSite, call, call_with};

const HEX: &str = "18cab5f2a3b4c5d6";

fn message(label: &str, words: &str) -> String {
    format!("<table class=\"message\"><tr><td><b>Ana</b> &lt;ana@example.com&gt;</td></tr><tr><td><font class=\"recipient\"><div>{label}: bo@example.com</div></font></td></tr><tr><td><div style=\"overflow: hidden;\"><font size=-1>{words}</font></div></td></tr></table>")
}

/// A Gmail whose conversation holds one message, and `after` as well once a message was written; `says` answers the page's steps.
fn gmail(after: String, says: impl Fn(&str, &Value) -> Option<Result<Value, String>> + Send + 'static) -> (FakeSite, Arc<Mutex<Vec<Value>>>) {
    let (written, asked) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
    let (done, heard) = (written.clone(), asked.clone());
    let site = FakeSite::new()
        .with(move |call| {
            let text = match call.url.contains("view=pt") {
                true => format!("<title>Gmail - Lunch plans</title>{}{}", message("To", "Shall we meet?"), if done.load(Ordering::SeqCst) { after.as_str() } else { "" }),
                false => r#"["/mail/u/0",2,"0123abcdef"]"#.into(),
            };
            Some(FetchReply { status: 200, text, cut: false })
        })
        .page(ORIGIN, move |call| {
            let op = call.argument["op"].as_str().unwrap().to_string();
            heard.lock().unwrap().push(call.argument.clone());
            if let Some(answer) = says(&op, &call.argument) {
                return answer;
            }
            Ok(match op.as_str() {
                "ready" => json!({"ready": true, "legacy": HEX, "newest": "a1", "to": ["ana@example.com"], "cc": [], "bcc": [], "subject": "Re: Lunch plans", "files": []}),
                "attach" => json!({"given": 1}),
                "attached" => json!({"all": true, "there": call.argument["names"]}),
                "send" | "draft" => {
                    written.store(true, Ordering::SeqCst);
                    json!({"left": true, "kept": true, "page": "", "holds": {"to": ["ana@example.com"], "cc": [], "subject": "Re: Lunch plans", "body": "Noon works. On Monday Ana wrote", "files": []}})
                }
                other => panic!("{other} is no step"),
            })
        });
    (site, asked)
}

#[test]
fn an_answer_goes_to_those_gmail_names_and_is_done_when_the_conversation_shows_it() {
    let (mut site, asked) = gmail(message("To", "Noon works.<br>Bo"), |_, _| None);
    let sent = call(&SKILL, "reply", &[json!(0), json!(HEX), json!("Noon works.\nBo")], &mut site).unwrap();
    assert_eq!((sent["verified"].as_bool(), sent["message"]["to"][0].as_str(), sent["message"]["body"].as_str(), sent["thread"].as_str()), (Some(true), Some("ana@example.com"), Some("Noon works.\nBo"), Some(HEX)));
    assert!(sent["state"].as_str().unwrap().starts_with("sent in the conversation"), "{sent}");
    let asked = asked.lock().unwrap();
    assert_eq!(asked.iter().map(|step| step["op"].as_str().unwrap()).collect::<Vec<_>>(), ["ready", "send"]);
    assert_eq!((asked[0]["answer"].as_str(), asked[0]["query"].as_str(), asked[0].get("singleDispatch")), (Some("reply"), Some("in:anywhere subject:\"Lunch plans\""), None));
    assert_eq!((asked[1]["singleDispatch"].as_bool(), &asked[1]["to"], asked[1]["subject"].as_str()), (Some(true), &json!(["ana@example.com"]), Some("Re: Lunch plans")), "the page checks them again before it sends");
    assert!(!sent.to_string().contains("0123abcdef"), "the account's key is said nowhere");
}

#[test]
fn a_draft_is_told_from_a_message_that_went_out_by_the_line_of_its_people() {
    let (mut site, _) = gmail(message("Draft To", "Noon works."), |_, _| None);
    let kept = call(&SKILL, "reply", &[json!(0), json!({"legacyId": HEX, "threadId": "thread-a:r-12"}), json!("Noon works."), json!({"draft": true})], &mut site).unwrap();
    assert!(kept["verified"] == true && kept["state"].as_str().unwrap().contains("not sent"), "{kept}");
    // Sent, by the page's word, and still a draft in the conversation: it is not said to have gone, nor to be sent again.
    let (mut site, asked) = gmail(message("Draft To", "Noon works."), |_, _| None);
    let error = call(&SKILL, "reply", &[json!(0), json!(HEX), json!("Noon works.")], &mut site).unwrap_err();
    assert!(error.contains("not proved") && error.contains("Do not send it again before gmail.getThread(0, \"18cab5f2a3b4c5d6\")"), "{error}");
    assert_eq!(asked.lock().unwrap().iter().filter(|step| step["op"] == "send").count(), 1);
}

/// A first message that names nobody gives no word to tell a draft by: Gmail's list is asked for the newest message that is none.
#[test]
fn where_the_conversation_leaves_it_open_gmails_list_tells() {
    let odd = |newest: &'static str| {
        gmail(message("An", "Noon works."), move |op, _| (op == "search").then(|| Ok(json!({"results": [{"threadId": "thread-f:1", "legacyId": HEX, "newest": newest}], "hasMore": false}))))
    };
    let (mut site, _) = odd("b2");
    assert_eq!(call(&SKILL, "reply", &[json!(0), json!(HEX), json!("Noon works.")], &mut site).unwrap()["verified"], true);
    let (mut site, _) = odd("a1");
    assert!(call(&SKILL, "reply", &[json!(0), json!(HEX), json!("Noon works.")], &mut site).is_err());
}

#[test]
fn a_mail_is_passed_on_with_words_and_files() {
    let (site, asked) = gmail(message("To", "See below."), |_, _| None);
    let mut site = site.file("menu.pdf", "application/pdf", b"abc");
    let sent = call(&SKILL, "forward", &[json!(0), json!(format!("https://mail.google.com/mail/u/0/#inbox/{HEX}")), json!("cy@example.com"), json!("See below."), json!({"files": "menu.pdf"})], &mut site).unwrap();
    assert_eq!(sent["verified"], true);
    let asked = asked.lock().unwrap();
    assert_eq!(asked.iter().map(|step| step["op"].as_str().unwrap()).collect::<Vec<_>>(), ["ready", "attach", "attached", "send"]);
    assert_eq!((asked[0]["answer"].as_str(), &asked[0]["to"]), (Some("forward"), &json!(["cy@example.com"])));
    assert_eq!(asked[1]["files"], json!([{"name": "menu.pdf", "type": "application/pdf", "data": "YWJj"}]));
    assert_eq!((&asked[3]["names"], asked[3].get("files")), (&json!(["menu.pdf"]), None), "the page looks for them once more, and gets them once");
}

#[test]
fn what_gmail_refuses_before_it_writes_is_the_answer_and_nothing_is_sent() {
    let (mut site, asked) = gmail(String::new(), |op, _| (op == "ready").then(|| Err("Nothing was sent: this conversation already holds a draft of an answer".into())));
    let error = call(&SKILL, "reply", &[json!(0), json!(HEX), json!("Noon works.")], &mut site).unwrap_err();
    assert!(error.starts_with("Nothing was sent: this conversation already holds"), "{error}");
    assert_eq!(asked.lock().unwrap().len(), 1);
    // What came too late is asked for again, for nothing is written yet.
    let (mut site, asked) = gmail(String::new(), |op, _| (op == "ready").then(|| Err("Nothing was sent: Gmail opened no box for the answer yet.".into())));
    assert!(call(&SKILL, "reply", &[json!(0), json!(HEX), json!("Noon works.")], &mut site).is_err());
    assert_eq!(asked.lock().unwrap().len(), 3);
}

#[test]
fn a_call_that_cannot_be_meant_is_refused_before_the_person_is_asked() {
    let refused = |function: &str, args: &[Value]| {
        let mut site = FakeSite::new();
        let (outcome, held) = call_with(&SKILL, function, args, &mut site, false, false);
        assert!(!held && site.sent().is_empty() && site.pages_run().is_empty());
        outcome.unwrap_err()
    };
    assert!(refused("reply", &[json!(0), json!(HEX), json!(" ")]).contains("needs words"));
    assert!(refused("reply", &[json!(0), json!(HEX), json!("Yes"), json!({"to": "cy@example.com"})]).contains("gmail.forward"));
    assert!(refused("forward", &[json!(0), json!(HEX)]).contains("needs an address"));
    assert!(refused("reply", &[json!(0), json!("the last mail"), json!("Yes")]).contains("is not a thread's id"));
    // The account may be left out, and everything given by name.
    let (mut site, asked) = gmail(message("To", "Yes"), |_, _| None);
    assert_eq!(call(&SKILL, "reply", &[json!({"thread": HEX, "body": "Yes", "all": true})], &mut site).unwrap()["verified"], true);
    assert_eq!(asked.lock().unwrap()[0]["answer"], "all");
    let (mut site, _) = gmail(message("To", "Yes"), |_, _| None);
    assert_eq!(call(&SKILL, "reply", &[json!(HEX), json!("Yes")], &mut site).unwrap()["verified"], true);
    // A write waits for the person's leave, and Read only refuses it.
    let mut site = FakeSite::new();
    assert!(call_with(&SKILL, "reply", &[json!(0), json!(HEX), json!("Yes")], &mut site, false, false).1);
    assert!(call_with(&SKILL, "forward", &[json!(0), json!(HEX), json!("cy@example.com")], &mut site, true, true).0.is_err());
    assert!(site.sent().is_empty() && site.pages_run().is_empty());
}
