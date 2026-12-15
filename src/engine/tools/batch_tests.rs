use super::*;
use crate::profile::Profile;
use crate::run::{Config, Status};
use crate::task::{Autonomy, Task};
use crate::testing::{Sequenced, look};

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
    let done = r#"{"status":"done","answer":"Read both."}"#;
    let (model, seen) = Sequenced::new(&[both, done]);
    let agent = Agent::new(Config::default(), model);
    let mut task = Task::new("Read my calendar and my mail");
    task.autonomy = Autonomy::Auto;
    for (id, title) in [("calendar", "Calendar"), ("mail", "Mail")] {
        task.tools.push(Tool { id: id.into(), title: title.into(), description: String::new(), kind: ResourceKind::App, reaches: Vec::new() });
    }
    let id = agent.start(task, Profile::default());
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
