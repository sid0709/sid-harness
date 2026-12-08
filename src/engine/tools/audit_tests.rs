//! What the model says it saw is read against what the connected tools returned, as against the page, and a result that was cut says so.

use std::sync::{Arc, Mutex};

use super::tests::{DONE, call, task};
use super::*;
use crate::page::{PageMap, PageNode};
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

/// The same run was shown the first 17 of the 25 rows a tool had read, with the end that said so cut off, and never knew the list went on.
#[test]
fn a_result_that_was_cut_says_how_much_of_it_is_shown() {
    let long = format!("rows: {}", "x".repeat(MAX_RESULT_CHARS + 500));
    let (model, seen) = Sequenced::new(&[&call(1), DONE]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    agent.resolve_tool(&id, &step.questions[0].id, true, &Returns(long.clone()), |_| {}).unwrap();
    agent.step(&id, look(true, &[])).unwrap();
    let told = seen.lock().unwrap()[1].clone();
    let total = long.chars().count();
    assert!(told.contains(&format!("[Cut here: {MAX_RESULT_CHARS} of the {total} characters are shown, and the rest is missing.")), "{told}");
    assert!(told.contains("ask the tool for less"), "{told}");
    // A result that fits is given as it is.
    assert_eq!(shown("short"), "short");
    assert_eq!(shown(&"y".repeat(MAX_RESULT_CHARS)), "y".repeat(MAX_RESULT_CHARS));
}
