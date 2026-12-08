use super::*;

use crate::profile::Profile;
use crate::run::Config;
use crate::testing::{Asked, Sequenced, look};

/// A paste that is a document is read against the request before it is written, once a run: one that speaks against a requirement is held,
/// nothing written and the model told why; the draft that follows goes out. A paste of a few words is not read.
#[test]
fn a_draft_that_speaks_against_the_request_is_held_once_before_it_is_written() {
    let draft = format!("# Record\n\n## Results\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n## Process\n{}", "A step of the work. ".repeat(20));
    let paste = serde_json::json!({"status": "working", "message": "Writing the record.", "actions": [{"kind": "paste", "text": draft}]}).to_string();
    let (model, seen) = Sequenced::new(&[&paste]);
    let (decider, questions) = Asked::of(&[("d1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let mut task = Task::new("write the record: the process first, then the results");
    task.requirements = vec!["the process first, then the results".to_string()];
    task.mode = crate::task::Mode::Dom;
    task.browser.paste = true;
    let id = agent.start(task, Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(first.message, DRAFT_PASS_MESSAGE);
    assert!(matches!(first.actions[0].kind, Kind::Wait { .. }), "{:?}", first.actions);
    let second = agent.step(&id, look(false, &[])).unwrap();
    assert!(matches!(second.actions[0].kind, Kind::Paste { .. }), "{:?}", second.actions);
    let told = seen.lock().unwrap()[1].clone();
    assert!(told.contains("Before it is written") && told.contains("\"the process first, then the results\""), "{told}");
    assert_eq!(questions.lock().unwrap().iter().filter(|q| q.starts_with("Does this draft speak against this")).count(), 1);

    // A few words are pasted as they are, and not read.
    let short = r#"{"status":"working","message":"Typing.","actions":[{"kind":"paste","text":"Done at 10:05"}]}"#;
    let (model, _) = Sequenced::new(&[short]);
    let (decider, questions) = Asked::of(&[("d1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let mut task = Task::new("write the time");
    task.mode = crate::task::Mode::Dom;
    task.browser.paste = true;
    let id = agent.start(task, Profile::default());
    assert!(matches!(agent.step(&id, look(false, &[])).unwrap().actions[0].kind, Kind::Paste { .. }));
    assert!(questions.lock().unwrap().iter().all(|q| !q.starts_with("Does this draft")));
}
