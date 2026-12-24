//! The calls of the tools a request writes with are allowed once, at the start, for the whole task: the question is asked as the run
//! begins, the run goes on reading while it waits, and the writes that follow are not asked about one by one.

use std::cell::Cell;

use super::tests::{DONE, call, notes_task};
use super::*;
use crate::ports::{Error, Model, ModelRequest, ModelResponse};
use crate::profile::Profile;
use crate::run::Config;
use crate::task::{StopReason, Task};
use crate::testing::{Sequenced, look};

/// A port whose tool writes, and which counts its calls.
struct Writer {
    calls: Cell<usize>,
}

impl ToolPort for Writer {
    fn writes(&self, tool: &Tool) -> bool {
        tool.id == "calendar"
    }

    fn call(&self, _: &Tool, _: Value) -> Result<String, String> {
        self.calls.set(self.calls.get() + 1);
        Ok("written".to_string())
    }
}

fn writer() -> Writer {
    Writer { calls: Cell::new(0) }
}

/// A task that is to write with its tool.
fn writing_task() -> Task {
    let mut task = notes_task();
    task.writes_with = vec!["calendar".to_string()];
    task
}

fn started(replies: &[&str], task: Task) -> (Agent, String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let (model, seen) = Sequenced::new(replies);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(task, Profile::default());
    (agent, id, seen)
}

/// A run was held 15 minutes at its first write, with nothing left to read, for a person who was at another task: the question is asked as
/// the run begins, and it is the person's one card for the writes of the task.
#[test]
fn the_question_for_the_writes_of_the_task_is_asked_once_at_the_start_and_names_the_tools() {
    let (agent, id, _) = started(&[&call(1)], writing_task());
    let port = writer();
    let offer = agent.offer_tool_grant(&id, &port).unwrap().expect("the request writes with a tool that writes");
    assert_eq!(offer.grants, vec!["calendar"]);
    assert!(offer.needs_decision() && !offer.tool, "it is a question for leave, not a call");
    assert!(offer.text.contains("Notes · read a page") && offer.text.contains("for this task"), "{}", offer.text);
    // Asked once.
    assert!(agent.offer_tool_grant(&id, &port).unwrap().is_none());
}

/// Nothing is asked when the request does not write, or when its tool changes nothing.
#[test]
fn nothing_is_asked_for_a_request_that_does_not_write_or_a_tool_that_does_not() {
    let (agent, id, _) = started(&[&call(1)], notes_task());
    assert!(agent.offer_tool_grant(&id, &writer()).unwrap().is_none(), "the request names no write");
    struct Reads;
    impl ToolPort for Reads {
        fn call(&self, _: &Tool, _: Value) -> Result<String, String> {
            Ok(String::new())
        }
    }
    let (agent, id, _) = started(&[&call(1)], writing_task());
    assert!(agent.offer_tool_grant(&id, &Reads).unwrap().is_none(), "the tool does not write");
}

/// The person answers while the run reads: the writes that follow are made with no second question.
#[test]
fn a_yes_before_the_write_lets_every_write_of_the_task_through() {
    let (agent, id, _) = started(&[&call(1), &call(2), DONE], writing_task());
    let port = writer();
    let offer = agent.offer_tool_grant(&id, &port).unwrap().unwrap();
    agent.answer_decided(&id, &offer.id, "Allow for this task", Some(true)).unwrap();
    for n in 1..=2 {
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.waiting_for_tool, "call {n}");
        let question = step.questions[0].clone();
        let approved = agent.resolve_approved_read(&id, &question.id, &port, |_| {}).unwrap();
        assert!(approved, "call {n} was asked about, though the task was allowed");
    }
    assert_eq!(port.calls.get(), 2);
}

/// A write that comes before the answer waits for it, on the question already asked, and the answer settles the rest of the task.
#[test]
fn a_write_before_the_answer_waits_on_the_same_question_and_the_answer_settles_the_rest() {
    let (agent, id, _) = started(&[&call(1), &call(2), DONE], writing_task());
    let port = writer();
    let offer = agent.offer_tool_grant(&id, &port).unwrap().unwrap();
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert!(step.waiting_for_tool);
    // The call waits on the question the person has on the screen; it is not a second one.
    assert_eq!(step.questions[0].id, offer.id);
    assert!(step.questions[0].tool && !step.questions[0].grants.is_empty());
    assert!(!agent.resolve_approved_read(&id, &step.questions[0].id, &port, |_| {}).unwrap(), "no one has said yes yet");
    assert_eq!(port.calls.get(), 0);
    // The person answers that question: this call is made, and so is the next with no question.
    agent.resolve_tool(&id, &offer.id, true, &port, |_| {}).unwrap();
    assert_eq!(port.calls.get(), 1);
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert!(agent.resolve_approved_read(&id, &step.questions[0].id, &port, |_| {}).unwrap());
    assert_eq!(port.calls.get(), 2);
}

/// A no is a no for the task: the calls are not made, the person is not asked again, and the run is told what to do instead.
#[test]
fn a_no_refuses_the_writes_of_the_task_and_a_run_that_goes_on_asking_is_ended() {
    let replies: Vec<String> = (1..=9).map(call).collect();
    let mut texts: Vec<&str> = replies.iter().map(String::as_str).collect();
    texts.push(DONE);
    let (agent, id, seen) = started(&texts, writing_task());
    let port = writer();
    let offer = agent.offer_tool_grant(&id, &port).unwrap().unwrap();
    agent.answer_decided(&id, &offer.id, "Don’t allow", Some(false)).unwrap();
    for n in 1..=5 {
        let step = agent.step(&id, look(n % 2 == 0, &[])).unwrap();
        assert!(!step.waiting_for_tool && step.questions.is_empty(), "ask {n}: {step:?}");
    }
    assert_eq!(port.calls.get(), 0);
    let ended = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(ended.status, Status::Stuck);
    assert_eq!(ended.stop.unwrap().reason, StopReason::NoProgress);
    let seen = seen.lock().unwrap();
    assert!(seen.iter().any(|text| text.contains("did not allow") && text.contains("make the same change another way")), "{seen:?}");
}

/// A tool the request does not write with is asked about as it always was.
#[test]
fn a_tool_outside_the_question_is_asked_about_as_before() {
    let (agent, id, _) = started(&[&call(1), DONE], notes_task());
    let port = writer();
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert!(step.waiting_for_tool);
    assert!(step.questions[0].id.starts_with("tool-") && step.questions[0].grants.is_empty());
    assert!(!agent.resolve_approved_read(&id, &step.questions[0].id, &port, |_| {}).unwrap());
}

/// A call the host can tell will fail is not asked about: a run that sent a site a request from a page of another site waited two minutes
/// for the person to allow it, and the page then refused it. The call fails at once in the host's words, and the question asked at the start
/// stays for the calls that can be made.
#[test]
fn a_call_the_host_refuses_fails_at_once_without_a_question_and_settles_nothing() {
    struct Refusing(Writer);
    impl ToolPort for Refusing {
        fn writes(&self, tool: &Tool) -> bool {
            self.0.writes(tool)
        }
        fn refusal(&self, _: &Tool, arguments: &Value) -> Option<String> {
            (arguments["n"] == 1).then(|| "The page in view is at https://other.example: go to a page of the site first.".to_string())
        }
        fn call(&self, tool: &Tool, arguments: Value) -> Result<String, String> {
            self.0.call(tool, arguments)
        }
    }
    let (agent, id, seen) = started(&[&call(1), &call(2), DONE], writing_task());
    let port = Refusing(writer());
    let offer = agent.offer_tool_grant(&id, &port).unwrap().unwrap();
    // The first call waits on the question asked at the start, and is refused: it is not made, and nothing is answered for the person.
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(step.questions[0].id, offer.id);
    assert!(agent.resolve_approved_read(&id, &offer.id, &port, |_| {}).unwrap(), "a refused call is not asked about");
    assert_eq!(port.0.calls.get(), 0);
    // The question asked at the start is still open: the next call waits on it, and a yes then lets it through.
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(step.questions[0].id, offer.id);
    assert!(!agent.resolve_approved_read(&id, &offer.id, &port, |_| {}).unwrap(), "no one has said yes yet");
    agent.resolve_tool(&id, &offer.id, true, &port, |_| {}).unwrap();
    assert_eq!(port.0.calls.get(), 1);
    // The run read the refusal as the call's failure, in the host's words.
    let seen = seen.lock().unwrap();
    assert!(seen.iter().any(|text| text.contains("failed") && text.contains("The page in view is at https://other.example")), "{seen:?}");
}

/// A model that keeps all it is told at each look it is asked at.
struct Told(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl Model for Told {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.0.lock().unwrap().push(request.messages.iter().map(|message| message.text.as_str()).collect::<Vec<_>>().join("\n"));
        Ok(ModelResponse { content: r#"{"status":"working","message":"Reading.","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
    }

    fn name(&self) -> &str {
        "told"
    }
}

/// A request is read in 15 to 35 seconds by a model that thinks, which is longer than a run that goes by tools should wait to begin: the run
/// begins, and what the request asks for is told to it when it is read, in the next look, with the question for the writes asked then.
#[test]
fn a_request_read_after_the_run_began_is_told_to_the_run_and_the_question_for_its_writes_is_asked_then() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Told(seen.clone())));
    let id = agent.start(notes_task(), Profile::default());
    let port = writer();
    agent.step(&id, look(false, &[])).unwrap();
    // Nothing is known yet to ask about.
    assert!(agent.offer_tool_grant(&id, &port).unwrap().is_none());
    let sheet = crate::intake::Sheet {
        start_url: Some("https://www.notion.so/".into()),
        done_when: "the record page starts with the closing line".into(),
        requirements: vec!["The closing line and its time are at the top of the record page".into()],
        writes: true,
        ..Default::default()
    };
    agent.apply_checks(&id, &sheet).unwrap();
    agent.step(&id, look(true, &[])).unwrap();
    let seen = seen.lock().unwrap();
    assert!(!seen[0].contains("The closing line and its time"), "the first look was made before the request was read");
    assert!(seen[1].contains("The closing line and its time are at the top of the record page"), "the next look has it");
    assert!(seen[1].contains("Done when: the record page starts with the closing line"));
    drop(seen);
    let offer = agent.offer_tool_grant(&id, &port).unwrap().expect("the request writes with a tool that reaches the site");
    assert_eq!(offer.grants, vec!["calendar"]);
}
