use super::*;
use crate::observe::{Observation, Shell};
use crate::prompt::observation_text;

const ORIGIN: &str = "https://www.example.com";
const API: &str = "https://www.example.com/api";

/// Runs `source` with `write`, answering every request with `text`; what it answered, and the requests that went out.
fn run_with(source: &str, write: bool, text: &str) -> (Result<String, String>, Vec<FetchCall>) {
    let mut sent = Vec::new();
    let outcome = run(ORIGIN, source, write, &mut |call: &FetchCall| {
        sent.push(call.clone());
        Ok(FetchReply { status: 200, text: text.to_string(), cut: false })
    });
    (outcome, sent)
}

#[test]
fn a_script_reads_the_answer_and_sends_no_login_of_its_own() {
    let source = r#"// The site's own search, as its page asks for it.
const page = await sessionFetch("https://www.example.com/api", {"headers": {"Cookie": "made=up", "Accept": "application/json"}});
return page.text;"#;
    let (outcome, sent) = run_with(source, false, "{\"name\":\"Ada\"}");
    assert_eq!(outcome.unwrap(), "{\"name\":\"Ada\"}");
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].url.as_str(), sent[0].method.as_str()), (API, "GET"));
    assert_eq!(sent[0].headers, vec![("Accept".to_string(), "application/json".to_string())], "the browser adds the login, never the script");
}

#[test]
fn a_comment_with_an_apostrophe_and_an_async_function_still_run() {
    let (outcome, _) = run_with("// Notion's search\nconst r = await sessionFetch(\"https://www.example.com/api\");\nreturn r.text;", false, "found");
    assert_eq!(outcome.unwrap(), "found");
    let (outcome, _) = run_with("return (async () => { const r = await sessionFetch(\"https://www.example.com/api\"); return r.status; })();", false, "x");
    assert_eq!(outcome.unwrap(), "200");
}

#[test]
fn what_a_script_prints_comes_before_what_it_returns_and_nothing_is_said_to_be_nothing() {
    let (outcome, _) = run_with("const r = sessionFetch(\"https://www.example.com/api\"); console.log('status', r.status, {ok: r.ok}); return JSON.parse(r.text);", false, "{\"a\":1}");
    assert_eq!(outcome.unwrap(), "status 200 {\"ok\":true}\n{\"a\":1}");
    let (outcome, _) = run_with("const r = sessionFetch(\"https://www.example.com/api\"); r.text", false, "x");
    assert!(outcome.unwrap().contains("returned nothing"));
}

#[test]
fn a_long_answer_is_read_whole() {
    let long = "x".repeat(100_000);
    let (outcome, _) = run_with("return sessionFetch(\"https://www.example.com/api\").text;", false, &long);
    assert_eq!(outcome.unwrap().len(), 100_000);
}

#[test]
fn a_change_without_leave_is_held_before_it_goes_out_however_the_method_is_written() {
    let read_then_write = "const r = sessionFetch(\"https://www.example.com/api\"); const m = 'PO' + 'ST'; sessionFetch(\"https://www.example.com/api\", {method: m}); return r.text;";
    let (outcome, sent) = run_with(read_then_write, false, "x");
    assert_eq!(outcome.unwrap_err(), NEEDS_LEAVE);
    assert_eq!(sent.iter().map(|call| call.method.as_str()).collect::<Vec<_>>(), ["GET"], "the read went out, the write did not");
    // A script that catches the refusal has still not made its change.
    let caught = "try { sessionFetch(\"https://www.example.com/api\", {method: `delete`}); } catch (e) { return 'fine'; }";
    let (outcome, sent) = run_with(caught, false, "x");
    assert_eq!(outcome.unwrap_err(), NEEDS_LEAVE);
    assert!(sent.is_empty());
    // With leave, it goes out, its body written as JSON when it is a value.
    let (outcome, sent) = run_with("return sessionFetch(\"https://www.example.com/api\", {method: 'post', body: {q: \"it's\"}}).status;", true, "x");
    assert_eq!(outcome.unwrap(), "200");
    assert_eq!((sent[0].method.as_str(), sent[0].body.as_str()), ("POST", "{\"q\":\"it's\"}"));
}

#[test]
fn a_script_stays_on_its_origin_and_never_reaches_another() {
    for url in ["https://evil.example.com/api", "https://www.example.com@evil.example.com/", "http://www.example.com/api", "https://www.example.com.evil.example/"] {
        let (outcome, sent) = run_with(&format!("return sessionFetch({url:?}).text;"), true, "x");
        let error = outcome.unwrap_err();
        assert!(error.starts_with("The script failed") && error.contains("origin"), "{url}: {error}");
        assert!(sent.is_empty(), "{url}");
    }
    let (outcome, _) = run_with("return sessionFetch(\"https://WWW.example.com:443/api?mail=a@b.example\").status;", false, "x");
    assert_eq!(outcome.unwrap(), "200");
    assert!(run("https://www.example.com/path", "return 1", false, &mut |_: &FetchCall| unreachable!()).is_err());
}

#[test]
fn a_script_that_never_ends_is_stopped_and_cannot_hold_it_off() {
    let (outcome, _) = run_with("try { while (true) {} } catch (e) { return 'caught'; }", false, "x");
    let error = outcome.unwrap_err();
    assert!(error.starts_with("The script failed") && error.contains("RuntimeLimit"), "{error}");
    let (outcome, _) = run_with("await new Promise(() => {}); return 1;", false, "x");
    assert!(outcome.unwrap_err().contains("never came"));
}

#[test]
fn an_error_of_the_script_is_told_with_what_it_printed_and_never_reads_as_a_hold() {
    let (outcome, _) = run_with(&format!("console.log('before'); throw {NEEDS_LEAVE:?};"), true, "x");
    let error = outcome.unwrap_err();
    assert!(error.starts_with("The script failed") && error.ends_with("It printed before that:\nbefore"), "{error}");
}

#[test]
fn the_look_tells_what_the_browser_buttons_can_do() {
    let mut obs = Observation::default();
    obs.url = "https://www.example.com/".into();
    obs.shell = Some(Shell { can_go_back: true, can_go_forward: false, loading: false });
    let text = observation_text(1, 10, &obs, &[], &[], &[], "", 0, None, "");
    assert!(text.contains("Browser: back yes, forward no, settled."), "{text}");
}

#[test]
fn forward_reload_and_eval_parse_and_an_eval_ends_the_plan() {
    use crate::action::Kind;
    use crate::llm::model::{check_actions, parse_reply};
    use crate::observe::Viewport;
    use crate::page::PageMap;

    let vp = Viewport { width: 800, height: 600, ..Viewport::default() };
    let plan = |body: &str| {
        let reply = parse_reply(&format!(r#"{{"status":"working","message":"Going on.","observation":"the page","actions":[{body}]}}"#)).unwrap();
        check_actions(1, reply.actions, &vp, 30, &[], Some(&PageMap::default()), &crate::llm::model::NoResolver)
    };
    assert!(matches!(plan(r#"{"kind":"forward"}"#).0[0].kind, Kind::Forward));
    assert!(matches!(plan(r#"{"kind":"reload","hard":true}"#).0[0].kind, Kind::Reload { hard: true }));
    assert!(matches!(plan(r#"{"kind":"stop"}"#).0[0].kind, Kind::Stop));
    assert!(matches!(plan(r#"{"kind":"find","text":"Price","next":true}"#).0[0].kind, Kind::Find { next: true, .. }));
    let (valid, dropped) = plan(
        r#"{"kind":"eval","origin":"https://WWW.example.com/","source":"return sessionFetch(\"https://www.example.com/api\").text"},{"kind":"click","x":1,"y":1}"#,
    );
    // The model never gives an eval leave to change things: only the person does (`Session::mark_session_writes`).
    assert!(matches!(&valid[0].kind, Kind::Eval { origin, write: false, .. } if origin == ORIGIN), "{:?}", valid[0].kind);
    assert_eq!(valid.len(), 1, "{dropped:?}");
    assert!(dropped.iter().any(|line| line.contains("click")), "{dropped:?}");
    assert!(plan(r#"{"kind":"eval","origin":"https://www.example.com/api","source":"return 1"}"#).0.is_empty());
    let browser = crate::task::BrowserActions { chrome: true, session: true, ..Default::default() };
    let schema = crate::llm::model::reply_schema_with_browser(false, false, true, false, &crate::vault::Vault::default(), false, false, false, browser).to_string();
    assert!(schema.contains("\"forward\"") && schema.contains("\"eval\""), "{schema}");
    let schema = crate::llm::model::reply_schema(false, false, true, false, &crate::vault::Vault::default()).to_string();
    assert!(!schema.contains("\"forward\"") && !schema.contains("\"eval\""), "a host that does not say it can is not offered them");
}
