use std::cell::{Cell, RefCell};

use super::*;
use crate::profile::Profile;
use crate::run::Config;
use crate::action::Kind;
use crate::task::{Autonomy, Mode, StopReason, Task};
use crate::testing::{Asked, Sequenced, look};
use crate::vault::{Answer, Vault};

const CALL: &str = r#"{"status":"working","message":"Reading the calendar","tool":{"id":"calendar","argumentsJson":"{}"},"actions":[{"kind":"navigate","url":"https://example.test"}]}"#;
pub(super) const DONE: &str = r#"{"status":"done","answer":"You have a meeting tomorrow."}"#;

pub(super) fn task() -> Task {
    let mut task = Task::new("Read my calendar");
    task.autonomy = Autonomy::Auto;
    task.tools.push(Tool {
        id: "calendar".into(),
        title: "Calendar".into(),
        description: "Reads upcoming events".into(),
        kind: ResourceKind::App,
        reaches: Vec::new(),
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

/// A port whose reads need no question and answer with `text`.
struct Reads(&'static str);

impl ToolPort for Reads {
    fn approved_read(&self, _: &Tool) -> bool {
        true
    }

    fn call(&self, _: &Tool, _: Value) -> Result<String, String> {
        Ok(self.0.to_string())
    }
}

pub(super) fn call(n: usize) -> String {
    format!(r#"{{"status":"working","message":"Looking {n}","tool":{{"id":"calendar","argumentsJson":"{{\"n\":{n}}}"}},"actions":[]}}"#)
}

/// A run that works through connected tools leaves the page as it is, and that is no stall: the answers the tool gives are
/// the progress. A run of 2026-12-07 looked for its target in a notes app through a tool, and was ended as stuck ("The page
/// did not change for 6 steps in a row") by its sixth call, with the target still to be found.
#[test]
fn a_run_of_tool_calls_is_not_ended_for_a_page_that_did_not_change() {
    let calls: Vec<String> = (1..=9).map(call).collect();
    let mut replies: Vec<&str> = calls.iter().map(String::as_str).collect();
    replies.push(DONE);
    let (model, _) = Sequenced::new(&replies);
    // Six unchanged looks in a row is the limit; nine calls on one unchanged screen are far past it.
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    for n in 1..=9 {
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.waiting_for_tool, "call {n} ended the run: {:?} {:?}", step.status, step.stop);
        assert!(agent.resolve_approved_read(&id, &step.questions[0].id, &Reads("found it"), |_| {}).unwrap());
    }
    let done = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(done.status, Status::Done);
}

/// The same call asked for again gets the same answer: it is told from the second time, and the run ends at the fifth in a
/// row, so that a tool is no way round the limit on a page that did not change. A different call in between starts the count
/// of the end again, but the same call made again with nothing changed since is still told.
#[test]
fn the_same_tool_call_over_and_over_is_told_and_then_ends_the_run() {
    let same = call(1);
    let (model, seen) = Sequenced::new(&[&same]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    for n in 1..=5 {
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.waiting_for_tool, "call {n}: {:?}", step.status);
        assert!(agent.resolve_approved_read(&id, &step.questions[0].id, &Reads("nothing"), |_| {}).unwrap());
    }
    // The model was told at the second call, once it had asked; and not before.
    let told: Vec<bool> = seen.lock().unwrap().iter().map(|text| text.contains("these same arguments")).collect();
    assert_eq!(told, [false, false, true, true, true], "{told:?}");
    let ended = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(ended.status, Status::Stuck);
    assert_eq!(ended.stop.unwrap().reason, StopReason::NoProgress);

    // Another call in between, and the same call is not the same call in a row.
    let (a, b) = (call(1), call(2));
    let mixed: Vec<&str> = vec![&a, &a, &b, &a, &a, &b, &a, &a, DONE];
    let (model, seen) = Sequenced::new(&mixed);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    for _ in 0..8 {
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.waiting_for_tool, "{:?}", step.status);
        agent.resolve_approved_read(&id, &step.questions[0].id, &Reads("x"), |_| {}).unwrap();
    }
    assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Done);
    let told: Vec<bool> = seen.lock().unwrap().iter().map(|text| text.contains("these same arguments at step")).collect();
    assert_eq!(told, [false, false, true, false, true, true, true, true, true], "the same call again is told, steps between or not: {told:?}");
}

/// What a tool returned is evidence of what it did, as a page is: the checker of a "done" is shown it, and told that a
/// requirement that names a step on the way is met when what the step was for is reached, by whatever way.
#[test]
fn the_checker_of_a_done_is_shown_what_the_tools_returned() {
    let (model, _) = Sequenced::new(&[&call(1), DONE]);
    let (decider, questions, states) = Asked::recording(&[("r1", 0.9)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let mut task = task();
    task.requirements = vec!["The result page is written and its table is there".to_string()];
    let id = agent.start(task, Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    agent
        .resolve_approved_read(&id, &step.questions[0].id, &Reads(r#"{"verified": true, "readback": {"tables": 1}}"#), |_| {})
        .unwrap();
    assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Done);
    let states = states.lock().unwrap();
    let (_, text) = states.last().expect("the requirements were asked about");
    assert!(text.contains("Connected tools the run used, and what each returned"), "{text}");
    assert!(text.contains("Calendar returned data: {\\\"verified\\\": true"), "{text}");
    let asked = questions.lock().unwrap();
    assert!(asked.iter().any(|q| q.contains("as the result of a connected tool named in the report shows it")), "{asked:?}");
    assert!(asked.iter().any(|q| q.contains("A requirement that names a step on the way (open, expand, go through, click) is met when what the step was for is reached")), "{asked:?}");
}

pub(super) const GO_TO_NOTES: &str = r#"{"status":"working","message":"Opening it","actions":[{"kind":"navigate","url":"https://www.notion.so/"}]}"#;

pub(super) fn notes_task() -> Task {
    let mut task = task();
    task.tools[0].title = "Notes · read a page".into();
    task.tools[0].reaches = vec!["notion.so".into()];
    task
}

pub(super) fn goes_to_a_page(actions: &[crate::action::Action]) -> bool {
    actions.iter().any(|action| matches!(action.kind, Kind::Navigate { .. }))
}

/// A run of 2026-12-07 was told by its request to open the notes app and click through its sidebar, and it opened the app, though
/// a tool of the person's own session found, read and wrote the same pages in one call. The first time a run goes to a page of a
/// site a tool reaches, the step is held back and the run is told so; asked for again, the page is gone to.
#[test]
fn the_first_step_to_a_page_of_a_site_a_tool_reaches_is_held_back_and_told_once() {
    let (model, seen) = Sequenced::new(&[GO_TO_NOTES]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(notes_task(), Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert!(!goes_to_a_page(&first.actions), "{:?}", first.actions);
    assert!(first.dropped.iter().any(|line| line.contains("navigate held back: connected tools reach notion.so")), "{:?}", first.dropped);
    // The model is told at its next look, with the tools' names.
    let second = agent.step(&id, look(true, &[])).unwrap();
    let told = seen.lock().unwrap()[1].clone();
    assert!(told.contains("Your navigate step was not made: connected tools reach notion.so (Notes · read a page)"), "{told}");
    assert!(told.contains("ask for the page again only for what they cannot do"), "{told}");
    // Asking again is going: some things only a page does.
    assert!(goes_to_a_page(&second.actions), "{:?}", second.actions);
    let third = agent.step(&id, look(false, &[])).unwrap();
    assert!(goes_to_a_page(&third.actions));
    assert!(!seen.lock().unwrap()[2].contains("was not made"), "told once");
}

#[test]
fn a_site_no_tool_reaches_is_gone_to_at_once_and_so_is_one_whose_tool_failed() {
    // Another site, or a site with no tool for it.
    let (model, _) = Sequenced::new(&[r#"{"status":"working","message":"","actions":[{"kind":"navigate","url":"https://example.com/"}]}"#]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(notes_task(), Profile::default());
    assert!(goes_to_a_page(&agent.step(&id, look(false, &[])).unwrap().actions));
    let (model, _) = Sequenced::new(&[GO_TO_NOTES]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    assert!(goes_to_a_page(&agent.step(&id, look(false, &[])).unwrap().actions), "a tool that reaches no site holds nothing back");

    // The tool of the site failed: the site's own pages are the way in, and nothing holds the run back from them.
    struct Fails;
    impl ToolPort for Fails {
        fn call(&self, _: &Tool, _: Value) -> Result<String, String> {
            Err("Notion did not accept this browser's session".into())
        }
    }
    let (model, _) = Sequenced::new(&[&call(1), GO_TO_NOTES]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(notes_task(), Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert!(step.waiting_for_tool);
    agent.resolve_tool(&id, &step.questions[0].id, true, &Fails, |_| {}).unwrap();
    let next = agent.step(&id, look(false, &[])).unwrap();
    assert!(goes_to_a_page(&next.actions), "{:?}", next.actions);
    assert!(next.dropped.iter().all(|line| !line.contains("held back")), "{:?}", next.dropped);
}

#[test]
fn reading_the_pages_of_a_site_a_tool_reaches_out_of_sight_is_held_back_once_as_well() {
    let read = r#"{"status":"working","message":"","actions":[{"kind":"read_pages","urls":["https://www.notion.so/a","https://example.com/b"]}]}"#;
    let (model, seen) = Sequenced::new(&[read]);
    let agent = Agent::new(Config::default(), model);
    let mut task = notes_task();
    task.mode = Mode::Dom;
    task.browser.read_pages = true;
    let id = agent.start(task, Profile::default());
    // In DOM mode a look comes with a page map.
    let seen_page = |mark| {
        let mut obs = look(mark, &[]);
        obs.page = Some(crate::page::PageMap { nodes: vec![crate::page::PageNode { id: 1, role: "text".into(), name: "A page".into(), w: 50.0, h: 10.0, ..Default::default() }] });
        obs
    };
    let first = agent.step(&id, seen_page(false)).unwrap();
    assert!(!first.actions.iter().any(|action| matches!(action.kind, Kind::ReadPages { .. })), "{:?}", first.actions);
    agent.step(&id, seen_page(true)).unwrap();
    assert!(seen.lock().unwrap()[1].contains("Your read_pages step was not made: connected tools reach notion.so"));
}
