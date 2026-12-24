use super::*;
use crate::profile::Profile;
use crate::run::{Config, Status};
use crate::task::{Autonomy, Task};
use crate::testing::{Sequenced, look};

const DONE: &str = r#"{"status":"done","answer":"Read both."}"#;

/// A run with a calendar and a mail tool, driven by these replies, and what its model was sent.
fn run(replies: &[&str]) -> (Agent, String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let (model, seen) = Sequenced::new(replies);
    let agent = Agent::new(Config::default(), model);
    let mut task = Task::new("Read my calendar and my mail");
    task.autonomy = Autonomy::Auto;
    for (id, title) in [("calendar", "Calendar"), ("mail", "Mail")] {
        task.tools.push(Tool { id: id.into(), title: title.into(), description: String::new(), kind: ResourceKind::App, reaches: Vec::new() });
    }
    let id = agent.start(task, Profile::default());
    (agent, id, seen)
}

struct Reads;

impl ToolPort for Reads {
    fn approved_read(&self, _: &Tool) -> bool {
        true
    }

    fn call(&self, tool: &Tool, _: Value) -> Result<String, String> {
        Ok(format!("{} answered", tool.title))
    }
}

/// Calls asked for together are made one after another, the rest with no model call between them: the model asks once, and reads all
/// their answers at its next look.
#[test]
fn calls_asked_for_together_are_made_one_after_another_with_no_model_call_between() {
    let both = r#"{"status":"working","message":"Reading both.","tool":null,"tools":[{"id":"calendar","argumentsJson":"{}"},{"id":"mail","argumentsJson":"{}"}],"actions":[]}"#;
    let (agent, id, seen) = run(&[both, DONE]);
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert!(first.waiting_for_tool, "{first:?}");
    assert!(agent.resolve_approved_read(&id, &first.questions[0].id, &Reads, |_| {}).unwrap());
    let second = agent.step(&id, look(false, &[])).unwrap();
    assert!(second.waiting_for_tool, "the second call, with no model call: {second:?}");
    assert_eq!(seen.lock().unwrap().len(), 1, "the model was asked once");
    assert!(agent.resolve_approved_read(&id, &second.questions[0].id, &Reads, |_| {}).unwrap());
    let third = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(third.status, Status::Done);
    let read = seen.lock().unwrap()[1].clone();
    assert!(read.contains("Calendar answered") && read.contains("Mail answered"), "{read}");
}

const BESIDE: &str = r#"{"status":"working","message":"Closing the banner, then reading both.","tool":null,"tools":[{"id":"calendar","argumentsJson":"{}"},{"id":"mail","argumentsJson":"{}"}],"actions":[{"kind":"click","x":10,"y":20,"label":"Close"}]}"#;

/// Actions planned beside calls go out first, on the page they were planned on; the calls follow, and the model reads at one look what
/// both did. They were dropped before, with no word of it.
#[test]
fn actions_beside_calls_run_first_and_the_calls_follow_with_no_model_call_between() {
    let (agent, id, seen) = run(&[BESIDE, DONE]);
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!((first.actions.len(), first.waiting_for_tool), (1, false), "{first:?}");
    let mut after = look(true, &["s1a1"]);
    after.notes = vec!["Run started at noon.".into(), "Downloaded, and among FILES now: hours.pdf".into()];
    after.pages_read = vec![crate::observe::ReadPage { url: "https://town.example/hours".into(), title: "Hours".into(), text: "Open at nine".into(), ..Default::default() }];
    let second = agent.step(&id, after).unwrap();
    assert!(second.waiting_for_tool && second.actions.is_empty(), "{second:?}");
    assert!(agent.resolve_approved_read(&id, &second.questions[0].id, &Reads, |_| {}).unwrap());
    // The second call needs no look of its own.
    let next = agent.next_call(&id).expect("the call after it");
    assert!(agent.resolve_approved_read(&id, &next.id, &Reads, |_| {}).unwrap());
    assert!(agent.next_call(&id).is_none());
    assert_eq!(seen.lock().unwrap().len(), 1, "the model was asked once");
    assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Done);
    let read = seen.lock().unwrap()[1].clone();
    assert!(read.contains("Calendar answered") && read.contains("Mail answered") && read.contains("s1a1"), "{read}");
    // What the look in between told once is not lost with it: only its time is.
    assert!(read.contains("among FILES now: hours.pdf") && read.contains("Open at nine") && !read.contains("Run started at noon"), "{read}");
}

/// A call may be there to record what the actions were to do: it is not made when one of them failed or never went out, or when the
/// person wrote meanwhile, and the model is told so.
#[test]
fn calls_beside_a_plan_that_did_not_run_whole_are_not_made_and_the_model_is_told() {
    let not_called = |read: &str, why: &str| assert!(read.contains(&format!("not called, because {why}: \"Calendar\", \"Mail\"")), "{read}");
    // The action failed.
    let (agent, id, seen) = run(&[BESIDE, DONE]);
    agent.step(&id, look(false, &[])).unwrap();
    let mut after = look(true, &[]);
    after.results = vec![crate::observe::ActionResult { id: "s1a1".into(), ok: false, error: "The button is covered.".into(), ..Default::default() }];
    assert_eq!(agent.step(&id, after).unwrap().status, Status::Done);
    not_called(&seen.lock().unwrap()[1], NOT_WHOLE);
    // The person wrote while it ran.
    let (agent, id, seen) = run(&[BESIDE, DONE]);
    agent.step(&id, look(false, &[])).unwrap();
    agent.say(&id, "Leave my mail alone").unwrap();
    assert_eq!(agent.step(&id, look(true, &["s1a1"])).unwrap().status, Status::Done);
    not_called(&seen.lock().unwrap()[1], PERSON_WROTE);
    // The action could not be sent as it was written.
    let (agent, id, seen) = run(&[&BESIDE.replace("\"x\":10,\"y\":20", "\"x\":9000,\"y\":20"), DONE]);
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert!(!first.waiting_for_tool, "{first:?}");
    assert_eq!(agent.step(&id, look(false, &["s1a1"])).unwrap().status, Status::Done);
    not_called(&seen.lock().unwrap()[1], NOT_WHOLE);
}

/// The schema offers the list beside the one call, as a strict schema needs, only to a run with tools.
#[test]
fn the_list_of_calls_is_in_the_reply_schema_only_with_tools() {
    let tool = Tool { id: "calendar".into(), title: "Calendar".into(), description: String::new(), kind: ResourceKind::App, reaches: Vec::new() };
    let base = json!({"type": "object", "properties": {}, "required": []});
    let with = with_tool_schema(base.clone(), &[tool]);
    assert_eq!(with["properties"]["tools"]["anyOf"][1]["maxItems"], MAX_TOOL_CALLS);
    assert!(with["required"].as_array().unwrap().contains(&json!("tools")));
    assert_eq!(with_tool_schema(base.clone(), &[]), base);
}
