//! Gmail's answers and its sorted list, run as the platforms run them: the skill's own functions, their page scripts in real Chromium
//! on a stand-in for Gmail's page (`pages/gmail.html`), and Gmail's print view made of what that page says it sent. Run with:
//!
//! ```sh
//! cargo test --test gmail_pages -- --nocapture
//! ```

use std::path::PathBuf;
use std::process::Command;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sid_harness::base64;
use sid_harness::browse::{Page, SitePage, SkillRequest};
use sid_harness::repl::{FetchCall, FetchReply, Script, SessionPort, run_script};

#[path = "chromium.rs"]
mod chromium;

use chromium::Chromium;

const MAIL: &str = "https://mail.google.com";

/// What the page keeps of the messages it sent, and the draft that stands in it, asked of it as a skill asks.
const SENT: &str = "async () => JSON.parse(document.documentElement.dataset.sent || '[]')";
const DRAFT: &str = "async () => document.documentElement.dataset.draft || null";

struct Gmail<'a>(&'a Chromium);

impl Gmail<'_> {
    fn kept(&self, what: &str) -> Value {
        let ask = SitePage { origin: MAIL.into(), path: "/mail/u/0/".into(), function: what.into(), argument: Value::Null, timeout_ms: 5_000 };
        self.0.site_page(ask).unwrap()
    }

    fn sent(&self) -> Vec<Value> {
        self.kept(SENT).as_array().cloned().unwrap_or_default()
    }
}

impl SessionPort for Gmail<'_> {
    /// Gmail's page for its key, and the print view: the first message, and those that were sent since.
    fn fetch(&mut self, call: &FetchCall) -> Result<FetchReply, String> {
        let message = |who: &str, words: &str| format!("<table class=\"message\"><tr><td><b>Ana</b> &lt;ana@example.com&gt;</td></tr><tr><td><font class=\"recipient\"><div>{who}</div></font><div style=\"overflow: hidden;\"><font>{words}</font></div></td></tr></table>");
        let text = match call.url.contains("view=pt") {
            true => {
                let sent: String = self.sent().iter().map(|sent| message(&format!("To: {}", sent["to"][0].as_str().unwrap_or_default()), &sent["body"].as_str().unwrap_or_default().replace('\n', "<br>"))).collect();
                let draft = self.kept(DRAFT).as_str().map(|words| message("Draft To: ana@example.com", &words.replace('\n', "<br>"))).unwrap_or_default();
                format!("<title>Gmail - Lunch plans</title>{}{sent}{draft}", message("To: me@example.com", "Shall we meet?"))
            }
            false => r#"["/mail/u/0",2,"0123abcdef"]"#.into(),
        };
        Ok(FetchReply { status: 200, text, cut: false })
    }

    fn site_page(&mut self, call: &SitePage) -> Result<Value, String> {
        self.0.site_page(call.clone()).map_err(String::from)
    }

    fn native(&mut self, call: &SkillRequest) -> Result<Value, String> {
        match call {
            SkillRequest::File { name, .. } => Ok(json!({"name": name, "media": "text/plain", "bytes": 4, "data": STANDARD.encode("menu")})),
            _ => Ok(Value::Null),
        }
    }
}

fn run(chromium: &Chromium, source: &str) -> Result<Value, String> {
    let script = Script { source: source.into(), skills: vec!["gmail".into()], allowed: vec!["gmail".into()], ..Script::default() };
    let answer = run_script(&script, &mut Gmail(chromium))?;
    Ok(serde_json::from_str(&answer).unwrap_or(Value::String(answer)))
}

#[test]
fn mail_is_answered_passed_on_and_sorted_on_gmails_own_page() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let ready = Command::new("node").args(["-e", "import('playwright').then(() => process.exit(0), () => process.exit(1))"]).current_dir(root.join("tests/browser")).status().is_ok_and(|status| status.success());
    if !ready {
        eprintln!("skipped: Playwright is not installed in tests/browser (npm install there)");
        return;
    }
    let chromium = Chromium::launch(&root.join("tests/browser/browser.mjs")).expect("the test browser starts");
    let page = std::fs::read_to_string(root.join("tests/pages/gmail.html")).unwrap();
    chromium.fixture("GET", &format!("{MAIL}/mail/u/0/"), 200, &page, "text/html; charset=utf-8").unwrap();

    // An answer with a copy and a file, in the conversation Gmail opens from its row.
    let sent = run(&chromium, r#"return await gmail.reply(0, "18c9e1d2a3b4c501", "Noon works.\nSee the menu.", { cc: "bo@example.com", files: ["menu.txt"] });"#).expect("the answer goes out");
    assert_eq!((sent["verified"].as_bool(), &sent["message"]["to"], &sent["message"]["cc"], &sent["message"]["files"]), (Some(true), &json!(["ana@example.com"]), &json!(["bo@example.com"]), &json!(["menu.txt"])), "{sent}");
    let went = Gmail(&chromium).sent();
    assert_eq!((went.len(), &went[0]["cc"], went[0]["subject"].as_str(), &went[0]["files"]), (1, &json!(["bo@example.com"]), Some("Re: Lunch plans"), &json!(["menu"])), "{went:?}");
    assert!(went[0]["body"].as_str().unwrap().starts_with("Noon works.\nSee the menu."), "{went:?}");

    // Passed on to somebody else, above the mail it holds.
    run(&chromium, r#"return await gmail.forward(0, "18c9e1d2a3b4c501", "cy@example.com", "For you.");"#).expect("the mail is passed on");
    let went = Gmail(&chromium).sent();
    assert_eq!((went.len(), &went[1]["to"], went[1]["subject"].as_str()), (2, &json!(["cy@example.com"]), Some("Fwd: Lunch plans")));
    assert!(went[1]["body"].as_str().unwrap().starts_with("For you.") && went[1]["body"].as_str().unwrap().contains("Shall we meet?"), "{went:?}");

    // A draft that stands in a conversation is not written over, until that is asked for.
    let held = run(&chromium, r#"return await gmail.reply(0, "18c9e1d2a3b4c502", "Here it is.");"#).unwrap_err();
    assert!(held.contains("Nothing was sent") && held.contains("already holds a draft") && held.contains("My own words"), "{held}");
    run(&chromium, r#"return await gmail.reply(0, "18c9e1d2a3b4c502", "Here it is.", { over: true });"#).expect("the draft is written over and sent");
    let went = Gmail(&chromium).sent();
    assert_eq!((went.len(), went[2]["subject"].as_str()), (3, Some("Re: Report")));
    assert!(went[2]["body"].as_str().unwrap().starts_with("Here it is.") && !went[2]["body"].as_str().unwrap().contains("My own words"), "{went:?}");

    // An answer kept as a draft is a draft like any other, in the page that wrote it too: other words are not written into it.
    let kept = run(&chromium, r#"return await gmail.reply(0, "18c9e1d2a3b4c501", "First words.", { draft: true });"#).expect("the draft is kept");
    assert_eq!((kept["verified"].as_bool(), Gmail(&chromium).sent().len()), (Some(true), 3), "{kept}");
    let held = run(&chromium, r#"return await gmail.reply(0, "18c9e1d2a3b4c501", "Other words.");"#).unwrap_err();
    assert!(held.contains("Nothing was sent") && held.contains("First words.") && held.contains("over: true"), "{held}");
    // Words the draft only begins with are not the draft: the rest of it would go out with them.
    let held = run(&chromium, r#"return await gmail.reply(0, "18c9e1d2a3b4c501", "First");"#).unwrap_err();
    assert!(held.contains("already holds a draft"), "{held}");
    run(&chromium, r#"return await gmail.reply(0, "18c9e1d2a3b4c501", "Other words.", { over: true });"#).expect("the draft is written over and sent");
    run(&chromium, r#"await gmail.reply(0, "18c9e1d2a3b4c501", "As it stands.", { draft: true }); return await gmail.reply(0, "18c9e1d2a3b4c501", "As it stands.");"#).expect("the draft is sent as it stands");
    let went: Vec<String> = Gmail(&chromium).sent().iter().skip(3).map(|sent| sent["body"].as_str().unwrap().trim().to_owned()).collect();
    assert_eq!(went, ["Other words.", "As it stands."]);

    // A draft that passes the mail on to somebody else is no place for an answer: neither its people nor its file go with one.
    let forward = r#"await gmail.forward(0, "18c9e1d2a3b4c501", "cy@example.com", "For you.", { draft: true, files: ["menu.txt"] });"#;
    let held = run(&chromium, &format!(r#"{forward} return await gmail.reply(0, "18c9e1d2a3b4c501", "For you.");"#)).unwrap_err();
    assert!(held.contains("Nothing was sent") && held.contains("is a forward to cy@example.com"), "{held}");
    run(&chromium, r#"return await gmail.reply(0, "18c9e1d2a3b4c501", "Noon is fine.", { over: true });"#).expect("the forward is thrown away and the answer goes out");
    let went = Gmail(&chromium).sent();
    assert_eq!((went.len(), &went[5]["to"], went[5]["subject"].as_str(), &went[5]["files"], went[5]["body"].as_str().unwrap().trim()), (6, &json!(["ana@example.com"]), Some("Re: Lunch plans"), &json!([]), "Noon is fine."));

    // Rows sorted all at once, each thing proved by a search that finds them so; a label that is not there is said so.
    let list = run(&chromium, r#"return await gmail.change(0, [{ threadId: "thread-a:r-12", legacyId: "18c9e1d2a3b4c501", subject: "Lunch plans" }, { threadId: "thread-f:1786000000000000002", subject: "Report" }], { read: true, star: true, label: "Family", archive: true });"#).expect("the mail is sorted");
    assert_eq!((list["verified"].as_bool(), list["conversations"].as_array().map(Vec::len)), (Some(true), Some(2)), "{list}");
    let missing = run(&chromium, r#"return await gmail.change(0, [{ threadId: "thread-f:1786000000000000002", subject: "Report" }], { label: "Work" });"#).unwrap_err();
    assert!(missing.contains("no label \"Work\"") && missing.contains("Family"), "{missing}");
}
