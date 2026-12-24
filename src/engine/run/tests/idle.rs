//! Answers that keep the run working with nothing to do, and actions that cannot go out as written: the model hears of both at its
//! next look, with why. Before, only the trace did.

use super::*;

/// A run answered "working" with no action seventeen times in a row while its notes named the next step, and the harness only waited
/// a second each time and showed that wait as done (2026-12-10). It is told now, the answers are counted, and an answer that acts
/// starts the count over.
#[test]
fn an_answer_with_no_action_is_told_so_and_counted_until_the_model_acts() {
    let idle = r#"{"status":"working","message":"Next I'll make the page.","memo":"Next: make the page.","actions":[]}"#;
    let act = r#"{"status":"working","message":"Making it.","actions":[{"kind":"wait","ms":100}]}"#;
    let (model, seen) = crate::testing::Sequenced::new(&[idle, idle, act, idle]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("make the page"), Profile::default());
    let first = agent.step(&id, look()).unwrap();
    assert!(matches!(first.actions[..], [Action { kind: Kind::Wait { .. }, .. }]), "{:?}", first.actions);
    for _ in 0..4 {
        agent.step(&id, look()).unwrap();
    }
    let prompts = seen.lock().unwrap();
    assert!(!prompts[0].contains("kept the run working"), "{}", prompts[0]);
    assert!(prompts[1].contains("Note: Your last answer kept the run working, but it planned no action and called no tool, so the harness only waited (s1a1) and looked again."), "{}", prompts[1]);
    assert!(prompts[2].contains("Note: Your last 2 answers in a row kept the run working with nothing done: each time it planned no action"), "{}", prompts[2]);
    assert!(!prompts[3].contains("kept the run working"), "an answer that acts starts the count over: {}", prompts[3]);
    assert!(prompts[4].contains("Note: Your last answer kept the run working, but"), "{}", prompts[4]);
}

/// What a look shows of the model's notes: those it wrote after a "+" stand under the ones before, and its answers in the history keep
/// what each of them added.
#[test]
fn notes_that_are_added_stand_under_the_ones_before() {
    let wrote = |memo: &str| format!(r#"{{"status":"working","message":"Reading.","memo":{memo},"actions":[{{"kind":"wait","ms":100}}]}}"#);
    let answers = [wrote(r#""Rent: 1,925 dollars.""#), wrote(r#""+Left: the second listing.""#), wrote("null"), wrote(r#""Both are read.""#)];
    let (model, seen) = crate::testing::Sequenced::new(&answers.each_ref().map(String::as_str));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("read both listings"), Profile::default());
    for _ in 0..5 {
        agent.step(&id, look()).unwrap();
    }
    let prompts = seen.lock().unwrap();
    let both = "Your notes so far:\nRent: 1,925 dollars.\nLeft: the second listing.\nAnswer with";
    assert!(prompts[1].contains("Your notes so far:\nRent: 1,925 dollars.\nAnswer with"), "{}", prompts[1]);
    assert!(prompts[2].contains(both) && prompts[3].contains(both), "{}", prompts[3]);
    assert!(prompts[4].contains("Your notes so far:\nBoth are read.\nAnswer with"), "{}", prompts[4]);
}

/// A key action of thirteen keys was dropped, and the next look listed the actions that ran as if the plan had been whole
/// (2026-12-10). What does not go out is told with why; a plan none of whose actions could go out is an answer with nothing to do.
#[test]
fn what_cannot_go_out_as_written_is_told_with_why() {
    let keys = vec!["Backspace"; 13].join(" ");
    let some = format!(r#"{{"status":"working","message":"Clearing.","actions":[{{"kind":"wait","ms":100}},{{"kind":"key","keys":"{keys}"}}]}}"#);
    let none = format!(r#"{{"status":"working","message":"Clearing.","actions":[{{"kind":"key","keys":"{keys}"}}]}}"#);
    let (model, seen) = crate::testing::Sequenced::new(&[some.as_str(), none.as_str()]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("clear the field"), Profile::default());
    for _ in 0..3 {
        agent.step(&id, look()).unwrap();
    }
    let prompts = seen.lock().unwrap();
    assert!(prompts[1].contains("Note: Not sent from your last plan, so not done: action 2 (key): more than 12 keys."), "{}", prompts[1]);
    assert!(!prompts[1].contains("kept the run working"), "the wait went out: {}", prompts[1]);
    assert!(prompts[2].contains("Note: Not sent from your last plan, so not done: action 1 (key): more than 12 keys."), "{}", prompts[2]);
    assert!(prompts[2].contains("none of the actions it planned could be sent (the notes here say why)"), "{}", prompts[2]);
}

/// A run of 2026-12-10 had a tool call refused, and was told its answer "called no tool". It is told the call was not made.
#[test]
fn an_answer_whose_tool_call_was_not_made_is_told_so() {
    let refused = r#"{"status":"working","message":"Checking the time.","actions":[],"tool":{"id":"no-such-tool","argumentsJson":"{}"}}"#;
    let (model, seen) = crate::testing::Sequenced::new(&[refused]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("note the time"), Profile::default());
    agent.step(&id, look()).unwrap();
    agent.step(&id, look()).unwrap();
    let told = seen.lock().unwrap()[1].clone();
    assert!(told.contains("Your last answer kept the run working, but its tool call was not made (a note here says why)"), "{told}");
}
