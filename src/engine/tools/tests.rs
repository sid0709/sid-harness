use std::cell::{Cell, RefCell};

use super::*;
use crate::profile::Profile;
use crate::run::Config;
use crate::task::{Autonomy, Task};
use crate::testing::{Sequenced, look};
use crate::vault::{Answer, Vault};

const CALL: &str = r#"{"status":"working","message":"Reading the calendar","tool":{"id":"calendar","argumentsJson":"{}"},"actions":[{"kind":"navigate","url":"https://example.test"}]}"#;
const DONE: &str = r#"{"status":"done","answer":"You have a meeting tomorrow."}"#;

fn task() -> Task {
    let mut task = Task::new("Read my calendar");
    task.autonomy = Autonomy::Auto;
    task.tools.push(Tool {
        id: "calendar".into(),
        title: "Calendar".into(),
        description: "Reads upcoming events".into(),
        kind: ResourceKind::App,
    });
    task
}

struct TestPort<'a> {
    calls: Cell<usize>,
    events: &'a RefCell<Vec<ResourceEvent>>,
    fail: bool,
}

impl ToolPort for TestPort<'_> {
    fn call(&self, tool: &Tool, arguments: Value) -> Result<String, String> {
        self.calls.set(self.calls.get() + 1);
        assert_eq!(tool.id, "calendar");
        assert_eq!(arguments, json!({}));
        assert_eq!(
            self.events.borrow().last().unwrap().status,
            ResourceStatus::Started
        );
        if self.fail {
            Err("private failure detail".into())
        } else {
            Ok("private meeting details".into())
        }
    }
}

#[test]
fn only_a_read_authorized_by_the_host_runs_without_a_question() {
    struct Approved;

    impl ToolPort for Approved {
        fn approved_read(&self, tool: &Tool) -> bool {
            tool.id == "calendar"
        }

        fn call(&self, _: &Tool, _: Value) -> Result<String, String> {
            Ok("meeting tomorrow".into())
        }
    }

    let (model, _) = Sequenced::new(&[CALL, DONE]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    let question = &step.questions[0].id;
    let events = RefCell::new(Vec::new());
    let ordinary = TestPort { calls: Cell::new(0), events: &events, fail: false };
    assert!(!agent.resolve_approved_read(&id, question, &ordinary, |_| {}).unwrap());
    assert_eq!(ordinary.calls.get(), 0);
    assert!(agent.resolve_approved_read(&id, question, &Approved, |event| {
        events.borrow_mut().push(event.clone());
    }).unwrap());
    assert!(!agent.resolve_approved_read(&id, question, &Approved, |_| {}).unwrap());
}

#[test]
fn tool_calls_wait_for_an_exact_decision_and_report_the_outcome() {
    for fail in [false, true] {
        let (model, seen) = Sequenced::new(&[CALL, DONE]);
        let agent = Agent::new(Config::default(), model);
        let id = agent.start(task(), Profile::default());
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.waiting_for_tool);
        assert!(step.actions.is_empty());
        assert!(step.resource_events.is_empty());
        let question = &step.questions[0];
        assert!(question.needs_decision());
        assert!(question.text.contains("{}"));
        assert_eq!(
            agent.step(&id, look(false, &[])).unwrap().questions,
            step.questions
        );
        assert_eq!(seen.lock().unwrap().len(), 1);

        let events = RefCell::new(Vec::new());
        let port = TestPort {
            calls: Cell::new(0),
            events: &events,
            fail,
        };
        assert!(
            agent
                .resolve_tool(&id, "wrong", true, &port, |_| {})
                .is_err()
        );
        assert_eq!(port.calls.get(), 0);
        agent
            .resolve_tool(&id, &question.id, true, &port, |event| {
                assert_eq!(
                    agent.report(&id).unwrap().resource_events.last(),
                    Some(event)
                );
                if event.status == ResourceStatus::Started {
                    let pending = agent.step(&id, look(false, &[])).unwrap();
                    assert!(pending.waiting_for_tool && pending.questions.is_empty());
                }
                events.borrow_mut().push(event.clone());
            })
            .unwrap();
        assert!(
            agent
                .resolve_tool(&id, &question.id, true, &port, |_| {})
                .is_err()
        );
        assert_eq!(port.calls.get(), 1);
        let events = events.into_inner();
        assert_eq!(
            events[1].status,
            if fail {
                ResourceStatus::Failed
            } else {
                ResourceStatus::Succeeded
            }
        );
        assert_eq!(events[0].sequence, 0);
        assert_eq!(events[1].sequence, 1);
        assert_eq!(agent.report(&id).unwrap().resource_events, events);
        let serialized = serde_json::to_string(&events).unwrap();
        assert!(!serialized.contains("private"));
        assert!(!serialized.contains("arguments"));

        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.resource_events.is_empty());
        assert!(!step.waiting_for_tool);
        assert!(seen.lock().unwrap().last().unwrap().contains("private"));
    }
}

#[test]
fn a_declined_or_unknown_tool_never_reaches_the_port() {
    let (model, seen) = Sequenced::new(&[CALL, DONE]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    let events = RefCell::new(Vec::new());
    let port = TestPort {
        calls: Cell::new(0),
        events: &events,
        fail: false,
    };
    agent
        .resolve_tool(&id, &step.questions[0].id, false, &port, |_| {
            panic!("declined call emitted usage")
        })
        .unwrap();
    agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(port.calls.get(), 0);
    assert!(seen.lock().unwrap().last().unwrap().contains("declined"));

    let unknown = CALL.replace("\"id\":\"calendar\"", "\"id\":\"unknown\"");
    let (model, _) = Sequenced::new(&[&unknown]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert!(!step.waiting_for_tool);
    assert!(step.questions.is_empty());
    assert!(step.resource_events.is_empty());
}

#[test]
fn resources_are_step_deltas_and_the_run_report_keeps_the_history() {
    let first = r#"{"status":"working","actions":[{"kind":"skill","name":"google-search"},{"kind":"recall","key":"seat"},{"kind":"recall","key":"missing"}]}"#;
    let second = r#"{"status":"working","actions":[{"kind":"recall","key":"seat"}]}"#;
    let (model, _) = Sequenced::new(&[first, second, DONE]);
    let agent = Agent::new(
        Config {
            max_stale: 100,
            ..Config::default()
        },
        model,
    );
    let mut task = Task::new("Find my seat preference");
    task.skills = vec![crate::skill::built_in("google-search").unwrap()];
    task.conversation = "Earlier private conversation".into();
    let profile = Profile::default().with_vault(Vault {
        answers: vec![Answer {
            id: "seat".into(),
            title: "Seat preference".into(),
            text: "Private notes".into(),
        }],
        ..Vault::default()
    });
    let id = agent.start(task, profile);
    let first = agent.step(&id, look(false, &[])).unwrap().resource_events;
    let second = agent.step(&id, look(false, &[])).unwrap().resource_events;
    assert_eq!(
        first
            .iter()
            .map(|event| event.id.as_str())
            .collect::<Vec<_>>(),
        ["conversation", "seat", "google-search"]
    );
    assert_eq!(second[0].id, "seat");
    assert!(second[0].step > first[0].step);
    assert_eq!(second[0].sequence, first.len());
    assert_eq!(
        agent.report(&id).unwrap().resource_events,
        [first, second].concat()
    );
}

#[test]
fn a_readable_vault_note_emits_validated_usage_metadata() {
    use crate::resource::{MemoryPurpose, ResourceKey};
    use crate::vault::{Field, Policy};

    let (model, _) = Sequenced::new(&[r#"{
        "status":"working",
        "memoryUses":[
            {"id":"field:seat","purpose":"choose","relatedId":"calendar"},
            {"id":"field:seat","purpose":"choose","relatedId":"calendar"},
            {"id":"field:private","purpose":"answer","relatedId":null},
            {"id":"saved","purpose":"answer","relatedId":null},
            {"id":"invented","purpose":"answer","relatedId":null}
        ],
        "tool":{"id":"calendar","argumentsJson":"{}"},
        "actions":[]
    }"#]);
    let profile = Profile::default().with_vault(Vault {
        fields: vec![
            Field::new("seat", "Seat preference", "Window seat", Policy::Fill, false),
            Field::new("private", "Private detail", "Private value", Policy::Ask, true),
        ],
        answers: vec![Answer {
            id: "saved".into(),
            title: "Kept answer".into(),
            text: "Unread answer".into(),
        }],
        ..Vault::default()
    });
    let task = task();
    let config = Config::default();
    let prompt = crate::prompt::system_prompt(&task, &profile, &config, false);
    assert!(prompt.contains("Memory reference: field:seat"));
    let schema = crate::model::reply_schema(false, false, false, false, &profile.vault);
    assert!(schema["properties"]["memoryUses"].is_object());
    let agent = Agent::new(config, model);
    let id = agent.start(task, profile);
    let step = agent.step(&id, look(false, &[])).unwrap();
    let [event] = step.resource_events.as_slice() else {
        panic!("expected one usage event: {:?}", step.resource_events);
    };
    assert_eq!(event.id, "field:seat");
    assert_eq!(event.title, "Seat preference");
    assert_eq!(event.purpose, Some(MemoryPurpose::Choose));
    assert_eq!(event.related, Some(ResourceKey { kind: ResourceKind::App, id: "calendar".into() }));
    let encoded = serde_json::to_string(event).unwrap();
    assert!(!encoded.contains("Window seat") && !encoded.contains("Private value"));
}

#[test]
fn a_connected_milestone_completes_after_tool_success_and_a_report() {
    use crate::milestones::State;
    use crate::task::{By, Milestone};

    let early = r#"{"status":"working","milestone":{"status":"done","result":"Already done"},"actions":[]}"#;
    let after = r#"{"status":"done","answer":"You have a meeting tomorrow.","milestone":{"status":"done","result":"Read the calendar"}} "#;
    let (model, _) = Sequenced::new(&[early, CALL, after]);
    let mut task = task();
    task.milestones.push(Milestone {
        title: "Read calendar".into(),
        done_when: "The upcoming events have been read".into(),
        by: By::Apps,
    });
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task, Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(step.milestones.unwrap().items[0].state, State::Now);

    let step = agent.step(&id, look(false, &[])).unwrap();
    let events = RefCell::new(Vec::new());
    let port = TestPort {
        calls: Cell::new(0),
        events: &events,
        fail: false,
    };
    agent
        .resolve_tool(&id, &step.questions[0].id, true, &port, |event| {
            events.borrow_mut().push(event.clone());
        })
        .unwrap();

    assert_eq!(agent.report(&id).unwrap().milestones[0].state, State::Now);
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(step.milestones.unwrap().items[0].state, State::Done);
}
