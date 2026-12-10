//! An eval that would change things on a site without the person's leave is held, the person is asked once for that site, and the
//! evals planned after a yes may change things there; a no is told, and kept.

use std::sync::{Arc, Mutex};

use crate::action::Kind;
use crate::observe::{ActionResult, Observation};
use crate::profile::Profile;
use crate::repl::NEEDS_LEAVE;
use crate::run::{Agent, Config, Step};
use crate::task::Task;
use crate::testing::{Sequenced, look};

const EVAL: &str = r#"{"status":"working","message":"Reading the page.","observation":"a page","actions":[{"kind":"eval","origin":"https://www.example.com","source":"return sessionFetch(\"https://www.example.com/api\", {method: \"POST\"}).text","check":null}]}"#;
const ORIGIN: &str = "https://www.example.com";

fn started() -> (Agent, String, Arc<Mutex<Vec<String>>>) {
    let (model, seen) = Sequenced::new(&[EVAL]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let mut task = Task::new("Read the page on example.com.");
    task.browser.session = true;
    let id = agent.start(task, Profile::default());
    (agent, id, seen)
}

/// Whether the eval a step planned may change things.
fn may_write(step: &Step) -> bool {
    match step.actions.first().map(|action| &action.kind) {
        Some(Kind::Eval { origin, write, .. }) if origin == ORIGIN => *write,
        other => panic!("the step planned no eval: {other:?}"),
    }
}

/// The look after the eval of `step` was held for want of leave.
fn held(step: &Step) -> Observation {
    let mut obs = look(false, &[]);
    obs.results = vec![ActionResult { id: step.actions[0].id.clone(), ok: false, error: NEEDS_LEAVE.into(), ..Default::default() }];
    obs
}

fn last_prompt(seen: &Arc<Mutex<Vec<String>>>) -> String {
    seen.lock().unwrap().last().cloned().unwrap_or_default()
}

#[test]
fn a_held_change_is_asked_about_once_for_the_site_and_a_yes_lets_the_next_eval_change_things() {
    let (agent, id, seen) = started();
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert!(!may_write(&first), "the model never gives itself leave");
    let second = agent.step(&id, held(&first)).unwrap();
    assert_eq!(second.questions.len(), 1, "{:?}", second.questions);
    let question = second.questions[0].clone();
    assert!(question.needs_decision() && !question.tool, "it is asked as leave for the task, with the buttons the person knows");
    assert_eq!(question.grants, vec![format!("session:{ORIGIN}")]);
    assert!(question.text.contains(ORIGIN) && question.text.contains("for this task"), "{}", question.text);
    assert!(last_prompt(&seen).contains("the person is asked whether the run may send such requests there"), "{}", last_prompt(&seen));
    assert!(!may_write(&second));
    // Held again before the answer: the question is not asked a second time.
    let third = agent.step(&id, held(&second)).unwrap();
    assert!(third.questions.is_empty(), "{:?}", third.questions);
    assert!(last_prompt(&seen).contains("still asked"));
    agent.answer_decided(&id, &question.id, "Allow for this task", Some(true)).unwrap();
    let fourth = agent.step(&id, look(false, &[])).unwrap();
    assert!(may_write(&fourth));
    assert!(last_prompt(&seen).contains(&format!("The person allowed requests that change things on {ORIGIN}")), "{}", last_prompt(&seen));
}

#[test]
fn a_no_is_told_and_the_evals_after_it_have_no_leave() {
    let (agent, id, seen) = started();
    let first = agent.step(&id, look(false, &[])).unwrap();
    let second = agent.step(&id, held(&first)).unwrap();
    let question = second.questions[0].clone();
    agent.answer_decided(&id, &question.id, "Don’t allow", Some(false)).unwrap();
    let third = agent.step(&id, look(false, &[])).unwrap();
    assert!(!may_write(&third));
    assert!(last_prompt(&seen).contains(&format!("did not allow requests that change things on {ORIGIN}")), "{}", last_prompt(&seen));
    let fourth = agent.step(&id, held(&third)).unwrap();
    assert!(fourth.questions.is_empty(), "a no is not asked again");
}

/// In auto mode the person is asked nothing: a run held its script for a question nobody answered. Its scripts may change things, with
/// no question asked.
#[test]
fn in_auto_mode_a_script_may_change_things_and_nothing_is_asked() {
    let (model, _) = Sequenced::new(&[EVAL]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let mut task = Task::new("Read the page on example.com.").with_autonomy(crate::task::Autonomy::Auto);
    task.browser.session = true;
    let id = agent.start(task, Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert!(may_write(&step), "the script has the leave");
    assert!(step.questions.is_empty());
}
