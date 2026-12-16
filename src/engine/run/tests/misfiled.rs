//! An action the model asked for as a connected tool is that action (`run::misfiled`).

use super::*;

/// A run of 2026-12-10 put read_pages, with its addresses, in "tool"; refused as a tool, it opened the pages one by one in view. Asked
/// for so, it is the action, and goes out; a call that names no action stays a tool call.
#[test]
fn read_pages_asked_for_as_a_tool_is_sent_as_the_action() {
    use crate::page::{PageMap, PageNode};
    let reply = r#"{"status":"working","message":"Reading the buy pages.","actions":[],"tool":{"id":"read_pages","argumentsJson":"{\"urls\":[\"https://shop.example/buy/air\",\"https://shop.example/buy/pro\"]}"}}"#;
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Fixed(reply)));
    let mut task = Task::new("read the prices");
    task.mode = crate::task::Mode::Dom;
    task.browser.read_pages = true;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    obs.url = "https://shop.example/".to_string();
    obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "Shop".into(), depth: 1, x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() }] });
    let step = agent.step(&id, obs).unwrap();
    assert!(matches!(&step.actions[..], [Action { kind: Kind::ReadPages { urls, .. }, .. }] if urls.len() == 2), "{:?}", step.actions);
    assert!(!step.waiting_for_tool);

    let mut reply: crate::model::Reply = serde_json::from_str(r#"{"status":"working","message":"Asking the clock.","actions":[],"tool":{"id":"get-current-time","argumentsJson":"{}"}}"#).unwrap();
    crate::engine::run::misfiled::take_misfiled_actions(&mut reply, &[]);
    assert!(reply.actions.is_empty() && reply.tool.as_ref().is_some_and(|tool| tool.id == "get-current-time"));
}
