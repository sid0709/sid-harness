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

/// A script that calls only a skill's functions: no origin, and the skill's own leave.
const SKILL_EVAL: &str = r#"{"status":"working","message":"Writing the notes.","observation":"a page","actions":[{"kind":"eval","origin":null,"source":"const n = await notion.getClient(); return await n.appendMarkdown(\"0123456789abcdef0123456789abcdef\", \"- done\");","check":null}]}"#;

fn started_with_skills(skills: &[&str], autonomy: crate::task::Autonomy) -> (Agent, String, Arc<Mutex<Vec<String>>>) {
    let (model, seen) = Sequenced::new(&[SKILL_EVAL]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let mut task = Task::new("Add a line to my notes in Notion.").with_autonomy(autonomy);
    task.browser.session = true;
    task.skills = skills.iter().map(|name| crate::skill::built_in(name).unwrap()).collect();
    let id = agent.start(task, Profile::default());
    (agent, id, seen)
}

/// The skills an eval was given, and those allowed to change things.
fn given(step: &Step) -> (Vec<String>, Vec<String>) {
    match step.actions.first().map(|action| &action.kind) {
        Some(Kind::Eval { origin, skills, allowed, .. }) if origin.is_empty() => (skills.clone(), allowed.clone()),
        other => panic!("the step planned no eval of skills: {other:?}"),
    }
}

#[test]
fn a_skill_held_before_a_change_is_asked_about_once_for_the_skill_and_a_yes_gives_the_next_eval_its_leave() {
    let (agent, id, seen) = started_with_skills(&["notion", "gmail"], crate::task::Autonomy::Ask);
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(given(&first), (vec!["notion".to_string()], Vec::new()), "only the skill it calls, and no leave the model gave");
    let mut obs = look(false, &[]);
    obs.results = vec![ActionResult { id: first.actions[0].id.clone(), ok: false, error: crate::repl::skill_held("notion"), ..Default::default() }];
    let second = agent.step(&id, obs.clone()).unwrap();
    assert_eq!(second.questions.len(), 1, "{:?}", second.questions);
    let question = second.questions[0].clone();
    assert_eq!(question.grants, vec!["skill:notion".to_string()]);
    assert!(question.text.contains("Notion skill") && question.text.contains("write to your Notion (make and change pages") && question.text.contains("for this task"), "{}", question.text);
    assert!(last_prompt(&seen).contains("held before the notion skill changed something"), "{}", last_prompt(&seen));
    let mut again = obs;
    again.results[0].id = second.actions[0].id.clone();
    assert!(agent.step(&id, again).unwrap().questions.is_empty(), "the question is not asked a second time");
    agent.answer_decided(&id, &question.id, "Allow for this task", Some(true)).unwrap();
    let after = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(given(&after), (vec!["notion".to_string()], vec!["notion".to_string()]));
    assert!(last_prompt(&seen).contains("The person allowed the notion skill to change things in this task"), "{}", last_prompt(&seen));
}

#[test]
fn a_skill_the_person_turned_off_is_not_given_and_auto_mode_allows_the_ones_given() {
    let (agent, id, _) = started_with_skills(&["gmail"], crate::task::Autonomy::Ask);
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(given(&step), (Vec::new(), Vec::new()), "notion is off: the script is not given it");
    let (agent, id, _) = started_with_skills(&["notion"], crate::task::Autonomy::Auto);
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(given(&step), (vec!["notion".to_string()], vec!["notion".to_string()]));
    assert!(step.questions.is_empty());
}
