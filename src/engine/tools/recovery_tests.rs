//! A tool that fails is no end of the work: what the run is told, when the tool is withdrawn, and where the run goes then.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use super::tests::{DONE, GO_TO_NOTES, call, goes_to_a_page, notes_task};
use super::*;
use crate::profile::Profile;
use crate::run::Config;
use crate::task::{StopReason, Task};
use crate::testing::{Sequenced, look};

/// A port that answers each call with the next of its script, and goes on giving the last answer, and counts the calls.
struct Script {
    answers: RefCell<VecDeque<Result<String, String>>>,
    calls: Cell<usize>,
}

impl Script {
    fn new(answers: &[Result<&str, &str>]) -> Self {
        let answers = answers.iter().map(|answer| answer.map(str::to_string).map_err(str::to_string)).collect();
        Self { answers: RefCell::new(answers), calls: Cell::new(0) }
    }
}

impl ToolPort for Script {
    fn call(&self, _: &Tool, _: Value) -> Result<String, String> {
        self.calls.set(self.calls.get() + 1);
        let mut answers = self.answers.borrow_mut();
        if answers.len() > 1 { answers.pop_front() } else { answers.front().cloned() }.expect("a script has an answer")
    }
}

fn call_of(tool: &str, n: usize) -> String {
    format!(r#"{{"status":"working","message":"Writing {n}","tool":{{"id":"{tool}","argumentsJson":"{{\"n\":{n}}}"}},"actions":[]}}"#)
}

/// Two tools that write at one site, as the tools of a site often do, through one request.
fn two_writes() -> Task {
    let mut task = notes_task();
    task.tools[0].id = "create".into();
    task.tools[0].title = "Notes · create a page".into();
    task.tools.push(Tool {
        id: "insert".into(),
        title: "Notes · add to a page".into(),
        description: String::new(),
        kind: ResourceKind::App,
        reaches: vec!["notion.so".into()],
    });
    task
}

const FAILS: &str = "Notes answered HTTP 404 for save (empty answer). Read the destination to check whether the write took effect before retrying.";

/// A run of 2026-12-08 asked a tool to write a page five times, was refused five times with the same HTTP 404, asked the person
/// five times to allow it, and ended without once opening the page that would have taken the writing. The first failure is
/// told what to do; the same failure again withdraws the tool, so it is refused at once, with no question; and the page is
/// the way, which nothing holds the run back from.
#[test]
fn a_tool_that_fails_the_same_way_twice_is_withdrawn_and_the_page_is_the_way() {
    let (model, seen) = Sequenced::new(&[&call(1), &call(2), &call(3), GO_TO_NOTES, DONE]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(notes_task(), Profile::default());
    let port = Script::new(&[Err(FAILS)]);
    for n in 1..=2 {
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.waiting_for_tool, "call {n}: {:?}", step.status);
        agent.resolve_tool(&id, &step.questions[0].id, true, &port, |_| {}).unwrap();
    }
    assert_eq!(port.calls.get(), 2);
    // The third call is refused: the person is not asked, and the tool is not called.
    let refused = agent.step(&id, look(false, &[])).unwrap();
    assert!(!refused.waiting_for_tool && refused.questions.is_empty(), "{refused:?}");
    assert_eq!(port.calls.get(), 2);
    // Then the page: the failure of the tool lifted the hold on the site's pages.
    let page = agent.step(&id, look(true, &[])).unwrap();
    assert!(goes_to_a_page(&page.actions), "{:?}", page.actions);
    assert!(page.dropped.iter().all(|line| !line.contains("held back")), "{:?}", page.dropped);

    let seen = seen.lock().unwrap();
    assert!(seen[0].find("failed").is_none(), "nothing has failed at the first look");
    assert!(seen[1].contains("If its answer says what to change, or to try again, do that once"), "{}", seen[1]);
    assert!(seen[1].contains("the pages of notion.so in the browser"), "{}", seen[1]);
    assert!(seen[1].contains("so that nothing is written twice"), "{}", seen[1]);
    assert!(!seen[1].contains("withdrawn"), "{}", seen[1]);
    assert!(seen[2].contains("is withdrawn for the rest of this run"), "{}", seen[2]);
    assert!(seen[2].contains("not the only way to it"), "{}", seen[2]);
    assert!(seen[2].contains("one web search for it is allowed first"), "{}", seen[2]);
    assert!(seen[2].contains("never a name, a title or a text from the person's pages"), "{}", seen[2]);
    assert!(seen[3].contains("is withdrawn for this run, because it failed (Notes answered HTTP 404 for save"), "{}", seen[3]);
}

/// A failure of the first kind that is a call to change is not a tool that fails: the tool that was corrected is not withdrawn,
/// and one that answered between its failures is not either.
#[test]
fn a_call_that_is_corrected_or_a_tool_that_answers_between_failures_is_not_withdrawn() {
    let replies: Vec<String> = (1..=6).map(call).collect();
    let mut texts: Vec<&str> = replies.iter().map(String::as_str).collect();
    texts.push(DONE);
    let (model, _) = Sequenced::new(&texts);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(notes_task(), Profile::default());
    // Different words each time, and an answer between: never two the same in a row, never three.
    let port = Script::new(&[Err("bad id"), Err("bad title"), Ok("found"), Err("bad id"), Err("bad body"), Ok("found")]);
    for n in 1..=6 {
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.waiting_for_tool, "call {n} was refused: {:?}", step.status);
        agent.resolve_tool(&id, &step.questions[0].id, true, &port, |_| {}).unwrap();
    }
    assert_eq!(port.calls.get(), 6);
    assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Done);
}

/// The tools of a site that write through one request fail together: when one is withdrawn, another that fails as it did is
/// withdrawn with the first failure, not after two more.
#[test]
fn a_second_tool_of_the_site_that_fails_as_the_first_did_is_withdrawn_at_once() {
    let replies = [call_of("create", 1), call_of("create", 2), call_of("insert", 3), call_of("insert", 4)];
    let (model, seen) = Sequenced::new(&[&replies[0], &replies[1], &replies[2], &replies[3], DONE]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(two_writes(), Profile::default());
    let port = Script::new(&[Err(FAILS)]);
    for _ in 0..3 {
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.waiting_for_tool);
        agent.resolve_tool(&id, &step.questions[0].id, true, &port, |_| {}).unwrap();
    }
    // Two failures of one tool and one of the other: three calls in all, not four.
    assert_eq!(port.calls.get(), 3);
    let refused = agent.step(&id, look(false, &[])).unwrap();
    assert!(!refused.waiting_for_tool && refused.questions.is_empty(), "{refused:?}");
    assert_eq!(port.calls.get(), 3);
    let seen = seen.lock().unwrap();
    assert!(seen[3].contains("\"Notes · create a page\", \"Notes · add to a page\" failed the same way and are withdrawn"), "{}", seen[3]);
}

/// A run that goes on asking for a tool it was told is withdrawn is ended before it asks for ever.
#[test]
fn a_run_that_goes_on_asking_for_a_withdrawn_tool_is_ended() {
    let replies: Vec<String> = (1..=9).map(call).collect();
    let mut texts: Vec<&str> = replies.iter().map(String::as_str).collect();
    texts.push(DONE);
    let (model, _) = Sequenced::new(&texts);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(notes_task(), Profile::default());
    let port = Script::new(&[Err(FAILS)]);
    for _ in 0..2 {
        let step = agent.step(&id, look(false, &[])).unwrap();
        agent.resolve_tool(&id, &step.questions[0].id, true, &port, |_| {}).unwrap();
    }
    // Five calls refused, each answered with a note; the next look ends the run.
    for n in 1..=5 {
        let step = agent.step(&id, look(n % 2 == 0, &[])).unwrap();
        assert!(!step.waiting_for_tool && step.status == Status::Working, "refusal {n}: {:?} {:?}", step.status, step.stop);
    }
    assert_eq!(port.calls.get(), 2, "a withdrawn tool is never called");
    let ended = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(ended.status, Status::Stuck);
    assert_eq!(ended.stop.unwrap().reason, StopReason::NoProgress);
}

/// A tool that reaches no site has no pages to go to: what it is told is another way.
#[test]
fn a_tool_that_reaches_no_site_is_told_to_take_another_way() {
    let (model, seen) = Sequenced::new(&[&call(1), &call(2), DONE]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(super::tests::task(), Profile::default());
    let port = Script::new(&[Err("Calendar is down")]);
    let step = agent.step(&id, look(false, &[])).unwrap();
    agent.resolve_tool(&id, &step.questions[0].id, true, &port, |_| {}).unwrap();
    agent.step(&id, look(true, &[])).unwrap();
    let told = seen.lock().unwrap()[1].clone();
    assert!(told.contains("another way: the pages of the site or service the tool stands for"), "{told}");
    assert!(!told.contains("open the page the tool was for"), "{told}");
}

/// The model reads a long answer whole at the look it comes with. The history then keeps its beginning, as it was sent, so that what
/// follows it does not carry all of it to the end of the run.
#[test]
fn the_history_keeps_a_long_answer_by_its_beginning() {
    let start = format!("{}\"Files\" returned data. ", NOTE_STARTS[0]);
    let long = format!("{start}{}", "row é of the table\n".repeat(4_000));
    let notes = [long.clone(), format!("{start}Short."), "x".repeat(HISTORY_KEEP + 10)];
    let kept = kept_notes(&notes);
    let (head, said) = kept[0].split_once(CUT_MARK).unwrap();
    assert!(long.starts_with(head) && head.chars().count() == HISTORY_KEEP, "{}", head.chars().count());
    assert!(said.starts_with(&format!("{HISTORY_KEEP} of the {} characters stay here", long.chars().count())), "{said}");
    assert_eq!(kept[1..], notes[1..], "a short answer, and what is none, stay as they are");
    assert_eq!(kept_notes(&kept), kept);
    // One that was cut before it was sent, for it did not fit, says how long it was at first.
    let mut cut = vec![long.clone()];
    assert!(shrink_notes(&mut cut, HISTORY_KEEP + 5_000));
    let again = kept_notes(&cut);
    assert!(again[0].contains(&format!("of the {} characters stay here", long.chars().count())) && again[0].matches(CUT_MARK).count() == 1);
}
