//! The skills' page scripts run in real Chromium, as the platforms run them: in a world of their own on a page of the site the
//! test browser keeps out of sight, the site itself made of fixtures (`browser/browser.mjs`), so that no site of the network is
//! reached. Gmail's list read from its page and a thread from its print view; Slack's call with the token its storage holds,
//! and the token taken out of what leaves the page; X's call with the CSRF token its cookie holds; Google's people lookup with
//! the authorization made from its cookie. Run with:
//!
//! ```sh
//! cargo test --test skill_pages -- --nocapture
//! ```

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};
use sid_harness::browse::{Page, SessionFetch, SitePage};
use sid_harness::repl::{FetchCall, FetchReply, Script, SessionPort, run_script};

#[path = "chromium.rs"]
mod chromium;

use chromium::Chromium;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn browser() -> Option<Chromium> {
    let ready = Command::new("node")
        .arg("-e")
        .arg("import('playwright').then(() => process.exit(0), () => process.exit(1))")
        .current_dir(root().join("tests/browser"))
        .status()
        .is_ok_and(|status| status.success());
    if !ready {
        eprintln!("skipped: Playwright is not installed in tests/browser (npm install there)");
        return None;
    }
    Some(Chromium::launch(&root().join("tests/browser/browser.mjs")).expect("the test browser starts"))
}

/// The test browser as a script's way out.
struct Through<'a>(&'a Chromium);

impl SessionPort for Through<'_> {
    fn fetch(&mut self, call: &FetchCall) -> Result<FetchReply, String> {
        let request = SessionFetch { url: call.url.clone(), method: call.method.clone(), body: call.body.clone(), headers: call.headers.clone() };
        let reply = self.0.session_fetch(request)?;
        Ok(FetchReply { status: reply["status"].as_u64().unwrap_or(0) as u16, text: reply["text"].as_str().unwrap_or_default().to_string(), cut: false })
    }

    fn site_page(&mut self, call: &SitePage) -> Result<Value, String> {
        self.0.site_page(call.clone()).map_err(String::from)
    }
}

fn run(chromium: &Chromium, source: &str, skills: &[&str]) -> Result<Value, String> {
    let names: Vec<String> = skills.iter().map(|name| name.to_string()).collect();
    let script = Script { source: source.into(), skills: names.clone(), allowed: names, ..Script::default() };
    let answer = run_script(&script, &mut Through(chromium))?;
    Ok(serde_json::from_str(&answer).unwrap_or(Value::String(answer)))
}

const MAILBOX: &str = r##"<!DOCTYPE html><html><head><script>var GLOBALS=[null,null,1,"en",[1,2],null,null,"x, y",null,"0123abcdef","ana@example.com"];</script></head>
<body><div role="main"><table><tbody id="rows"></tbody></table><div class="Dj"><span class="ts">1</span>–<span class="ts">2</span> of <span class="ts">2</span></div></div>
<script>
const rows = document.getElementById('rows');
const row = (unread, id, hex, from, email, subject, snippet, date) => `<tr class="zA ${unread ? 'zE' : 'yO'}"><td><span class="yP" email="${email}" name="${from}">${from}</span></td><td><span class="bog"><span data-thread-id="#thread-f:${id}" data-legacy-thread-id="${hex}">${subject}</span></span><span class="y2"> - ${snippet}</span></td><td class="xW"><span title="${date}">${date.slice(-8)}</span></td></tr>`;
const render = () => {
  const view = decodeURIComponent(location.hash.replace(/\+/g, ' '));
  rows.innerHTML = '';
  if (view !== '#search/in:inbox') return;
  setTimeout(() => {
    rows.innerHTML = row(true, '1786000000000000001', '18c9e1d2a3b4c501', 'Ana Kim', 'ana@example.com', 'Lunch plans', 'Shall we meet at noon?', 'Mon, Dec 14, 2026, 9:41 AM')
      + row(false, '1786000000000000002', '18c9e1d2a3b4c502', 'Bo Lee', 'bo@example.com', 'Report', 'Attached is the report', 'Sun, Dec 13, 2026, 6:02 PM');
  }, 400);
};
addEventListener('hashchange', render);
render();
</script></body></html>"##;

/// Gmail's list as a page that names none of Gmail's classes: rows with thread links, the unread in bold, and a view shown
/// before kept hidden. A second account's (`/u/1/`), so that it is a page of its own.
const PLAIN_MAILBOX: &str = r##"<!DOCTYPE html><html><body><div role="main">
<div style="display:none"><table><tbody><tr role="row"><td><span email="old@example.com" name="Old">Old</span></td><td><span data-thread-id="#thread-f:9">An old view</span></td></tr></tbody></table></div>
<table role="grid"><tbody id="rows"></tbody></table></div>
<script>
const rows = document.getElementById('rows');
const row = (unread, id, from, email, subject, snippet, date) => `<tr role="row"><td><span email="${email}" name="${from}">${from}</span></td><td role="gridcell"><span style="font-weight:${unread ? 700 : 400}"><span data-thread-id="#thread-f:${id}">${subject}</span></span> - ${snippet}</td><td><span title="Not starred">*</span></td><td><span title="${date}">${date.slice(-8)}</span></td></tr>`;
setTimeout(() => {
  rows.innerHTML = row(true, '1786000000000000003', 'Cy Park', 'cy@example.com', 'Tickets', 'Two seats for Friday', 'Mon, Dec 14, 2026, 8:15 AM')
    + row(false, '1786000000000000004', 'Dee Han', 'dee@example.com', 'Notes', 'From the meeting', 'Sun, Dec 13, 2026, 7:00 PM');
}, 300);
</script></body></html>"##;

const PRINTED: &str = r##"<html><head><title>Gmail - Lunch plans</title></head><body><div class="bodycontainer"><div class="maincontent"><table width="100%"><tr><td><font size="+1"><b>Lunch plans</b></font><br><font size="-1" color="#777">2 messages</font></td></tr></table><hr>
<table width="100%" cellpadding="0" cellspacing="0" border="0" class="message"><tr><td><font size="-1"><b>Ana Kim </b>&lt;ana@example.com&gt;</font></td><td align="right"><font size="-1">Mon, Dec 14, 2026 at 9:41 AM</font></td></tr><tr><td colspan="2"><font size="-1" class="recipient"><div>To: Bo Lee &lt;bo@example.com&gt;, "Cy, Jr." &lt;cy@example.com&gt;</div><div>Cc: dee@example.com</div></font></td></tr><tr><td colspan="2"><table width="100%" cellpadding="12" cellspacing="0" border="0"><tr><td><div style="overflow: hidden;"><font size="-1"><p>Shall we meet at <b>noon</b>? See <a href="https://example.com/menu">the menu</a>.</p></font></div></td></tr></table></td></tr></table><hr>
<table width="100%" cellpadding="0" cellspacing="0" border="0" class="message"><tr><td><font size="-1"><b>Bo Lee </b>&lt;bo@example.com&gt;</font></td><td align="right"><font size="-1">Mon, Dec 14, 2026 at 10:02 AM</font></td></tr><tr><td colspan="2"><font size="-1" class="recipient"><div>To: Ana Kim &lt;ana@example.com&gt;</div></font></td></tr><tr><td colspan="2"><table width="100%" cellpadding="12" cellspacing="0" border="0"><tr><td><div style="overflow: hidden;"><font size="-1">Noon works.<br>Bo</font></div></td></tr></table></td></tr></table></div></div></body></html>"##;

#[test]
fn the_skills_page_scripts_work_in_real_chromium() {
    let Some(chromium) = browser() else { return };

    // Gmail: the list its page shows for a search, and a thread from its print view, with the account key the page holds.
    chromium.fixture("GET", "https://mail.google.com/mail/u/0/", 200, MAILBOX, "text/html; charset=utf-8").unwrap();
    chromium.fixture("GET", "https://mail.google.com/mail/u/0/?ik=0123abcdef&view=pt&search=all&permthid=thread-f%3A1786000000000000001", 200, PRINTED, "text/html; charset=utf-8").unwrap();
    let inbox = run(&chromium, "return await gmail.getInbox(0);", &["gmail"]).expect("the inbox is read");
    assert_eq!(inbox["results"][0], json!({"threadId": "thread-f:1786000000000000001", "subject": "Lunch plans", "snippet": "Shall we meet at noon?", "timestamp": inbox["results"][0]["timestamp"], "participants": [{"name": "Ana Kim", "email": "ana@example.com"}], "isUnread": true}));
    assert!(inbox["results"][0]["timestamp"].as_str().unwrap().starts_with("2026-12-14T"), "{inbox}");
    assert_eq!((inbox["results"][1]["isUnread"].clone(), inbox["total"].clone(), inbox["hasMore"].clone()), (json!(false), json!(2), json!(false)));
    let thread = run(&chromium, "return await gmail.getThread(0, 'thread-f:1786000000000000001');", &["gmail"]).expect("the thread is read");
    assert_eq!(thread["subject"], "Lunch plans");
    let first = &thread["messages"][0];
    assert_eq!(first["from"], json!({"name": "Ana Kim", "email": "ana@example.com"}));
    assert_eq!(first["to"], json!([{"name": "Bo Lee", "email": "bo@example.com"}, {"name": "Cy, Jr.", "email": "cy@example.com"}]));
    assert_eq!(first["cc"], json!([{"name": "", "email": "dee@example.com"}]));
    assert_eq!(first["body"], "Shall we meet at **noon**? See [the menu][1].\n\n[1]: https://example.com/menu");
    assert_eq!(thread["messages"][1]["body"], "Noon works.\nBo");

    // Another account's list, on a page of its own, read with none of Gmail's classes; and a page that shows no list is an
    // error that says what it held, never an empty inbox.
    chromium.fixture("GET", "https://mail.google.com/mail/u/1/", 200, PLAIN_MAILBOX, "text/html; charset=utf-8").unwrap();
    let plain = run(&chromium, "return await gmail.getInbox(1);", &["gmail"]).expect("the second account's inbox is read");
    assert_eq!(plain["results"][0], json!({"threadId": "thread-f:1786000000000000003", "subject": "Tickets", "snippet": "Two seats for Friday", "timestamp": plain["results"][0]["timestamp"], "participants": [{"name": "Cy Park", "email": "cy@example.com"}], "isUnread": true}));
    assert!(plain["results"][0]["timestamp"].as_str().unwrap().starts_with("2026-12-14T"), "{plain}");
    assert_eq!((plain["results"].as_array().unwrap().len(), plain["results"][1]["isUnread"].clone()), (2, json!(false)), "{plain}");
    chromium.fixture("GET", "https://mail.google.com/mail/u/2/", 200, "<!DOCTYPE html><html><body><div role=\"main\">Loading</div></body></html>", "text/html; charset=utf-8").unwrap();
    let unread = run(&chromium, "return await gmail.getInbox(2);", &["gmail"]).expect_err("no list is no inbox");
    assert!(unread.contains("showed no list Sid could read (0 Gmail rows, 0 rows in all, 0 thread links"), "{unread}");

    // Slack: the workspaces and a call with the token its storage holds; the token goes to Slack and never comes back.
    let config = json!({"teams": {"T1": {"id": "T1", "name": "Acme", "url": "https://acme.slack.com/", "domain": "acme", "token": "xoxc-1111-secret", "user_id": "U1", "icon": {"image_88": "https://a.slack-edge.com/acme.png"}}}, "lastActiveTeamId": "T1"});
    chromium.fixture("GET", "https://app.slack.com/robots.txt", 200, &format!("<script>localStorage.setItem('localConfig_v2', {:?});</script>", config.to_string()), "text/html").unwrap();
    chromium.fixture("POST", "https://acme.slack.com/api/conversations.history", 200, r#"{"ok":true,"messages":[{"user":"U1","text":"hi"}],"echo":"xoxc-1111-secret"}"#, "application/json").unwrap();
    let slack = run(&chromium, "const client = await slack.getClient(); const answer = await client.conversations.history({ channel: 'C1', limit: 5 }); return [(await slack.listWorkspaces()).workspaces[0].name, answer.messages[0].text, answer.echo];", &["slack"]).expect("Slack is called");
    assert_eq!(slack, json!(["Acme", "hi", "[token]"]));
    let sent = chromium.served().into_iter().find(|request| request["url"] == "https://acme.slack.com/api/conversations.history").expect("the call reached Slack");
    let body = sent["body"].as_str().unwrap();
    assert!(body.contains("xoxc-1111-secret") && body.contains("name=\"channel\"") && body.contains("C1"), "the token went to Slack with the form: {body}");

    // X: a GraphQL read by the id its bundle names, with the CSRF token its cookie holds and the bundle's key.
    let bearer = "AAAAAAAAAAAAAAAAAAAAAfixturekey00000000000000000000000000000000000000000000000000000";
    chromium.fixture("GET", "https://x.com/robots.txt", 200, "<script>document.cookie = 'ct0=csrf-777; path=/; secure';</script>", "text/html").unwrap();
    chromium.fixture("GET", "https://x.com/home", 200, "<script src=\"https://abs.twimg.com/responsive-web/client-web/main.f1x.js\"></script>", "text/html").unwrap();
    chromium.fixture("GET", "https://abs.twimg.com/responsive-web/client-web/main.f1x.js", 200, &format!("var k=\"Bearer {bearer}\";e.exports={{queryId:\"Q-User\",operationName:\"UserByScreenName\",operationType:\"query\"}};"), "application/javascript").unwrap();
    chromium.fixture("GET", "https://x.com/i/api/graphql/Q-User/UserByScreenName", 200, r#"{"data":{"user":{"result":{"rest_id":"42","core":{"screen_name":"ana","name":"Ana Kim"},"legacy":{"followers_count":3}}}}}"#, "application/json").unwrap();
    let user = run(&chromium, "return await twitter.getUser('ana');", &["x-twitter"]).expect("X is called");
    assert_eq!((user["id"].clone(), user["screenName"].clone(), user["followersCount"].clone()), (json!("42"), json!("ana"), json!(3)));
    let asked = chromium.served().into_iter().find(|request| request["url"].as_str().unwrap_or_default().starts_with("https://x.com/i/api/graphql/Q-User/")).expect("the read reached X");
    assert_eq!((asked["headers"]["x-csrf-token"].as_str(), asked["headers"]["authorization"].as_str()), (Some("csrf-777"), Some(format!("Bearer {bearer}").as_str())));

    // Google's people lookup: the authorization made from the session's cookie in the page, for the account asked.
    chromium.fixture("GET", "https://photos.google.com/robots.txt", 200, "<script>document.cookie = 'SAPISID=sapi-555; domain=.google.com; path=/; secure';</script>", "text/html").unwrap();
    chromium.fixture("GET", "https://people-pa.clients6.google.com/v2/people/lookup", 200, r#"{"people":{"p1":{"name":[{"displayName":"Ana Kim","givenName":"Ana"}],"photo":[{"url":"https://lh3.googleusercontent.com/a"}]}},"matches":[{"lookupId":"ana@example.com","personId":["p1"]}]}"#, "application/json").unwrap();
    let person = run(&chromium, "return await googlePeople.lookup(1, 'ana@example.com');", &["google-people"]).expect("the lookup is made");
    assert_eq!(person, json!({"email": "ana@example.com", "fullName": "Ana Kim", "firstName": "Ana", "imageUrl": "https://lh3.googleusercontent.com/a"}));
    let looked = chromium.served().into_iter().find(|request| request["url"].as_str().unwrap_or_default().starts_with("https://people-pa.clients6.google.com/")).expect("the lookup reached Google");
    let authorization = looked["headers"]["authorization"].as_str().unwrap_or_default();
    let hash = authorization.strip_prefix("SAPISIDHASH ").expect("Google's authorization");
    let (time, digest) = hash.split_once('_').expect("time_hash");
    assert!(time.parse::<u64>().is_ok() && digest.len() == 40 && digest.chars().all(|c| c.is_ascii_hexdigit()), "{authorization}");
    assert!(!authorization.contains("sapi-555"), "the cookie itself never goes out");
    assert_eq!(looked["headers"]["x-goog-authuser"], "1");
}

#[test]
fn sheets_writes_one_table_in_an_isolated_editor_and_checks_the_export() {
    let Some(chromium) = browser() else { return };
    let origin = "https://docs.google.com";
    let create = r##"<!doctype html><input id="t-name-box" value="A1">
        <div contenteditable="true" class="cell-input"></div>
        <script>
        history.replaceState({}, "", "/spreadsheets/d/Abcdefghijklmnopqrstuvwxyz/edit#gid=0");
        document.addEventListener("paste", event => {
            event.preventDefault();
            fetch("/fixture/save", {method:"POST", body:event.clipboardData.getData("text/plain")});
        });
        </script>"##;
    chromium.fixture("GET",&format!("{origin}/spreadsheets/u/0/create"),200,create,"text/html; charset=utf-8").unwrap();
    chromium.fixture("POST",&format!("{origin}/fixture/save"),200,"saved","text/plain").unwrap();
    let export = format!("{origin}/spreadsheets/u/0/d/Abcdefghijklmnopqrstuvwxyz/export?format=csv&gid=0&sidCheck=");
    chromium.fixture("GET",&format!("{export}0"),200,"","text/csv").unwrap();
    chromium.fixture("GET",&export,200,"Company,Year\nA & B,2024","text/csv").unwrap();
    let result = run(&chromium,r#"return googleSheets.create("Results", [["Company","Year"],["A & B","2024"]])"#,&["google-sheets"]).unwrap();
    assert_eq!(result["verified"], true);
    let sent = chromium.served();
    let saved: Vec<_> = sent.iter().filter(|r| r["method"] == "POST").collect();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["body"], "Company\tYear\nA & B\t2024");
}
