//! What the model says it saw is read against what the connected tools returned, as against the page; an answer of a tool is given whole,
//! and is cut only once the model's provider has said that the request does not fit.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::tests::{DONE, call, task};
use super::*;
use crate::page::{PageMap, PageNode};
use crate::ports::{Error, ErrorKind, Model, ModelRequest, ModelResponse};
use crate::profile::Profile;
use crate::run::Config;
use crate::task::Mode;
use crate::testing::{Asked, Sequenced, look};

struct Returns(String);

impl ToolPort for Returns {
    fn call(&self, _: &Tool, _: Value) -> Result<String, String> {
        Ok(self.0.clone())
    }
}

const WORKING: &str = r#"{"status":"working","message":"Reading it","actions":[{"kind":"wait","ms":100}]}"#;
const OBSERVES: &str = r#"{"status":"working","message":"Read it","observation":"The row for Task 001 says to list the MacBook models.","actions":[{"kind":"wait","ms":100}]}"#;

/// A look at a page with nothing on it but its heading, as a run that works through its tools has.
fn blank_page() -> crate::observe::Observation {
    let mut obs = look(false, &[]);
    obs.url = "about:blank".to_string();
    obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "Start page".into(), ..Default::default() }] });
    obs
}

/// Runs a tool at the first look, then lets the model report what it returned at the second, and what the audit of that report was given.
fn audited(tool_says: &str, with_tools: bool) -> (Vec<String>, Arc<Mutex<Vec<String>>>) {
    let (model, _) = Sequenced::new(&[&call(1), OBSERVES, DONE]);
    let (decider, questions, states) = Asked::recording(&[("supported", 0.9), ("conflated", 0.0)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let mut task = task();
    task.mode = Mode::Dom;
    if !with_tools {
        task.tools.clear();
    }
    let id = agent.start(task, Profile::default());
    if with_tools {
        let step = agent.step(&id, blank_page()).unwrap();
        assert!(step.waiting_for_tool, "{:?}", step.status);
        agent.resolve_tool(&id, &step.questions[0].id, true, &Returns(tool_says.to_string()), |_| {}).unwrap();
    } else {
        agent.step(&id, blank_page()).unwrap();
    }
    agent.step(&id, blank_page()).unwrap();
    // The third look takes in the audit of the second.
    agent.step(&id, blank_page()).unwrap();
    let states = states.lock().unwrap().iter().map(|(_, text)| text.clone()).filter(|text| text.contains("THE HELPER'S EARLIER NOTES")).collect();
    (states, questions)
}

/// A run of 2026-12-08 read a Notion list through its tools, with a page that had nothing on it, and three of its five reports (all of
/// them right) were told that a check against the page text "could not find what you wrote there", to read the page text again.
#[test]
fn what_the_model_says_it_saw_is_read_against_what_the_tools_returned() {
    let (audits, questions) = audited("Task 001. The prompt: list the MacBook models.", true);
    assert_eq!(audits.len(), 1, "{audits:?}");
    let audit = &audits[0];
    assert!(audit.contains("WHAT THE CONNECTED TOOLS RETURNED") && audit.contains("(at this look) Calendar returned data: Task 001. The prompt: list the MacBook models."), "{audit}");
    assert!(audit.contains("THE PAGE:"), "{audit}");
    let questions = questions.lock().unwrap();
    assert!(questions.iter().any(|q| q.contains("or of what the connected tools returned (which counts as what the page shows)")), "{questions:?}");
    assert!(questions.iter().any(|q| q.contains("the page text, the connected tools' results or the helper's earlier notes")), "{questions:?}");
}

#[test]
fn a_run_with_no_tools_is_audited_against_the_page_alone() {
    let (audits, questions) = audited("", false);
    assert_eq!(audits.len(), 1, "{audits:?}");
    assert!(!audits[0].contains("CONNECTED TOOLS"), "{}", audits[0]);
    let questions = questions.lock().unwrap();
    assert!(questions.iter().all(|q| !q.contains("connected tools")), "{questions:?}");
    assert!(questions.iter().any(|q| q.starts_with("Is what the helper says it observed true of the page text? Judge only")), "{questions:?}");
}

/// The same run was shown the first 17 of the 25 rows a tool had read, cut at 8000 characters, with the end that said the list went on
/// cut off, and looked for the row it needed among the 17. How much of an answer is wanted is not the harness's to say: nothing is cut.
#[test]
fn what_a_tool_returned_is_given_whole_however_long_it_is() {
    let long = format!("rows: {}end", "x".repeat(300_000));
    let (model, seen) = Sequenced::new(&[&call(1), DONE]);
    let (decider, _, states) = Asked::recording(&[("r1", 0.9)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let mut task = task();
    task.requirements = vec!["The rows are read".to_string()];
    let id = agent.start(task, Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    agent.resolve_tool(&id, &step.questions[0].id, true, &Returns(long.clone()), |_| {}).unwrap();
    agent.step(&id, look(true, &[])).unwrap();
    let told = seen.lock().unwrap()[1].clone();
    assert!(told.contains(&long) && !told.contains("[Cut here"), "{} characters told", told.len());
    // The check of the end of the run is given it whole as well.
    let states = states.lock().unwrap();
    assert!(states.iter().any(|(_, text)| text.contains(&long)), "the checker was shown less of it");
}

/// A model that takes in at most `limit` characters beyond its system prompt (whatever size that has): a request over it fails as a provider's
/// does for a context too long. It answers the first call with a call of the tool, and the others with `then`; it keeps what each call was sent.
struct Takes {
    limit: usize,
    then: &'static str,
    calls: AtomicUsize,
    sent: Arc<Mutex<Vec<String>>>,
}

impl Model for Takes {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        let text = request.messages.last().map(|message| message.text.clone()).unwrap_or_default();
        let beyond_system: usize = request.messages.iter().skip(1).map(|message| message.text.len()).sum();
        self.sent.lock().unwrap().push(text);
        if n == 0 {
            return Ok(ModelResponse { content: call(1), ..Default::default() });
        }
        if beyond_system > self.limit {
            return Err(Error::new(ErrorKind::ContextWindow, "prompt is too long"));
        }
        Ok(ModelResponse { content: self.then.to_string(), ..Default::default() })
    }

    fn name(&self) -> &str {
        "takes"
    }
}

/// A run with a page of a million characters read through a tool: the model is given all of it first, and only once the provider has said
/// that it does not fit is the answer cut, to 40000 characters and then to 4000, with a note that says how much there was. What the
/// history keeps of the look is the cut one, so that the next look does not overflow again.
#[test]
fn an_answer_is_cut_only_once_the_provider_has_said_it_does_not_fit() {
    // Beyond its system prompt, 100000 characters take in a cut to 40000, and 10000 take in a cut to 4000 and not one to 40000.
    for (limit, shown) in [(100_000, "40000"), (10_000, "4000")] {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let model = Box::new(Takes { limit, then: WORKING, calls: AtomicUsize::new(0), sent: sent.clone() });
        let agent = Agent::new(Config::default(), model);
        let id = agent.start(task(), Profile::default());
        let step = agent.step(&id, look(false, &[])).unwrap();
        let whole = format!("page: {}", "y".repeat(500_000));
        agent.resolve_tool(&id, &step.questions[0].id, true, &Returns(whole.clone()), |_| {}).unwrap();
        let answered = agent.step(&id, look(true, &[])).unwrap();
        assert_eq!(answered.status, Status::Working, "limit {limit}: {:?}", answered.stop);
        // The look after it is sent with what the history kept of this one: the cut, so that it fits at once.
        let calls_before = sent.lock().unwrap().len();
        let next = agent.step(&id, look(false, &[])).unwrap();
        assert_eq!(next.status, Status::Working, "limit {limit}: the look after the cut overflowed again");
        assert_eq!(sent.lock().unwrap().len(), calls_before + 1, "limit {limit}: the next look needed more than one try");
        let sent = sent.lock().unwrap();
        // The first try at the look has all of it; the last has the cut, said so.
        assert!(sent[1].contains(&whole), "limit {limit}: the first try was not given the whole");
        let cut = &sent[calls_before - 1];
        assert!(cut.contains(&format!("[Cut here: {shown} of the 5000")), "limit {limit}: {}", &cut[cut.len().saturating_sub(300)..]);
        assert!(!cut.contains(&whole));
    }
}

/// An overflow that no answer of a tool is behind is the failure it was: nothing is cut for it.
#[test]
fn an_overflow_with_no_long_answer_behind_it_is_not_met_by_cutting() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let model = Box::new(Takes { limit: 10, then: DONE, calls: AtomicUsize::new(0), sent: sent.clone() });
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    agent.resolve_tool(&id, &step.questions[0].id, true, &Returns("short".to_string()), |_| {}).unwrap();
    assert!(agent.step(&id, look(true, &[])).is_err());
    assert!(sent.lock().unwrap().iter().all(|text| !text.contains("[Cut here")));
}
