//! The Slack skill lists the workspaces Slack keeps and calls its Web API from Slack's own page, by any method's name; a read
//! goes at once, a change waits for the person's leave, and the methods that sign out or echo are never called.

use serde_json::{Value, json};

use super::*;
use crate::repl::{Script, run_script, skill_held};
use crate::skillset::testing::{FakeSite, call, call_with};

fn workspaces() -> Value {
    json!({"lastActiveTeamId": "T2", "workspaces": [
        {"teamId": "T1", "name": "Acme", "url": "https://acme.slack.com/", "slug": "acme", "userId": "U1", "iconUrl": "", "status": "joined", "isLastActive": false},
        {"teamId": "T2", "name": "Side", "url": "https://side.slack.com/", "slug": "side", "userId": "U9", "iconUrl": "", "status": "joined", "isLastActive": true},
    ]})
}

/// A Slack page that lists the workspaces and answers each call with `answer(method, args)`.
fn slack_page(answer: fn(&str, &Value) -> Value) -> FakeSite {
    FakeSite::new().page(ORIGIN, move |call| {
        assert_eq!(call.path, PATH);
        assert!(call.function.contains("localConfig_v2"), "the page script is the skill's own");
        match call.argument["op"].as_str() {
            Some("workspaces") => Ok(workspaces()),
            Some("call") => Ok(json!({"status": 200, "text": answer(call.argument["method"].as_str().unwrap(), &call.argument["args"]).to_string()})),
            other => panic!("{other:?}"),
        }
    })
}

fn run(source: &str, allowed: bool, site: FakeSite) -> (Result<String, String>, FakeSite) {
    let mut site = site;
    let script = Script { source: source.into(), skills: vec!["slack".into()], allowed: if allowed { vec!["slack".into()] } else { Vec::new() }, ..Script::default() };
    (run_script(&script, &mut site), site)
}

#[test]
fn a_client_calls_any_method_by_its_name_for_the_last_used_workspace_or_the_one_named() {
    let answer = |method: &str, args: &Value| match method {
        "conversations.history" => json!({"ok": true, "messages": [{"user": "U1", "text": format!("in {}", args["channel"].as_str().unwrap())}]}),
        "users.profile.get" => json!({"ok": true, "profile": {"real_name": "Ana"}}),
        other => panic!("{other}"),
    };
    let source = "const client = await slack.getClient();\nconst { messages } = await client.conversations.history({ channel: 'C1', limit: 20 });\nconst named = await slack.getClient('T1');\nconst me = await named.users.profile.get();\nreturn [messages[0].text, me.profile.real_name, client.teamId];";
    let (answer, site) = run(source, false, slack_page(answer));
    assert_eq!(serde_json::from_str::<Value>(&answer.unwrap()).unwrap(), json!(["in C1", "Ana", "T2"]));
    let calls: Vec<(String, String)> = site.pages_run().iter().filter(|call| call.argument["op"] == "call").map(|call| (call.argument["teamId"].as_str().unwrap().to_string(), call.argument["method"].as_str().unwrap().to_string())).collect();
    assert_eq!(calls, [("T2".to_string(), "conversations.history".to_string()), ("T1".to_string(), "users.profile.get".to_string())]);
    assert!(site.sent().is_empty(), "nothing goes out with no page: the token is the page's");
}

#[test]
fn a_post_waits_for_leave_and_goes_with_it() {
    let answer = |method: &str, args: &Value| {
        assert_eq!((method, args["text"].as_str()), ("chat.postMessage", Some("Hello")));
        json!({"ok": true, "ts": "1.2"})
    };
    let source = "const client = await slack.getClient(); return (await client.chat.postMessage({ channel: 'C1', text: 'Hello' })).ts;";
    let (held, site) = run(source, false, slack_page(answer));
    assert_eq!(held.unwrap_err(), skill_held("slack"));
    assert!(!site.pages_run().iter().any(|call| call.argument["op"] == "call"), "nothing was posted");
    let (posted, _) = run(source, true, slack_page(answer));
    assert_eq!(posted.unwrap(), "1.2");
}

#[test]
fn slacks_own_error_is_the_calls_and_some_methods_are_never_called() {
    let mut site = slack_page(|_, _| json!({"ok": false, "error": "missing_scope", "needed": "channels:history"}));
    let error = call(&SKILL, "__call", &[json!("T1"), json!("conversations.history"), json!({})], &mut site).unwrap_err();
    assert_eq!(error, "conversations.history: missing_scope (it needs channels:history)");
    for refused in ["auth.revoke", "api.test", "admin.users.remove", "apps.uninstall"] {
        let (outcome, held) = call_with(&SKILL, "__call", &[json!("T1"), json!(refused), json!({})], &mut site, true, false);
        assert!(outcome.unwrap_err().contains("not called by this skill") && !held, "{refused}");
    }
    let (outcome, _) = call_with(&SKILL, "__call", &[json!("T1"), json!("chat.postMessage"), json!({"channel": "C1", "text": "x"})], &mut site, true, true);
    assert!(outcome.unwrap_err().contains("Read only"));
}

#[test]
fn slacks_reads_are_told_from_its_changes_by_the_method() {
    for read in ["conversations.history", "conversations.list", "conversations.replies", "users.info", "search.messages", "auth.test", "users.profile.get", "reactions.get", "chat.getPermalink"] {
        assert!(reads(read), "{read}");
    }
    for change in ["chat.postMessage", "chat.update", "chat.delete", "reactions.add", "conversations.join", "conversations.mark", "files.delete", "users.profile.set"] {
        assert!(!reads(change), "{change}");
    }
}
