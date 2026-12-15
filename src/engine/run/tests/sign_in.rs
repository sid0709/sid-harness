//! A skill that finds no login for its site: the run asks the person to sign in at once, opening only the sign-in page the
//! skill declares, and goes on in the same session once they have; with no one there it ends asking; a skill asked once is
//! the model's to report. A run of 2026-12-15 opened two Notion pages to check what the skill had said.

use std::sync::{Arc, Mutex};

use crate::action::Kind;
use crate::observe::{ActionResult, Observation};
use crate::profile::Profile;
use crate::run::{Agent, Config, Status, Step};
use crate::task::{StopReason, Task};
use crate::testing::Sequenced;

const EVAL: &str = r#"{"status":"working","message":"Searching Notion.","observation":"a page","actions":[{"kind":"eval","origin":null,"source":"return await notion.search('aside')","check":null}]}"#;

fn started(answer_waits: bool) -> (Agent, String, Arc<Mutex<Vec<String>>>) {
    let (model, seen) = Sequenced::new(&[EVAL]);
    let agent = Agent::new(Config { max_stale: 100, answer_waits, ..Config::default() }, model);
    let mut task = Task::new("Is there an aside skill set page in my Notion?");
    task.skills = vec![crate::skill::built_in("notion").unwrap()];
    task.tabs = true;
    let id = agent.start(task, Profile::default());
    (agent, id, seen)
}

fn at(url: &str) -> Observation {
    let mut obs = crate::testing::look(false, &[]);
    obs.url = url.to_string();
    obs
}

/// The look after the eval of `step` found no Notion login.
fn signed_out(step: &Step) -> Observation {
    let mut obs = at("https://mail.google.com/mail/u/0/#inbox");
    let said = crate::skillset::sign_in::words(crate::skillset::by_name("notion").unwrap(), "Notion answered as to no login");
    obs.results = vec![ActionResult { id: step.actions[0].id.clone(), ok: false, error: format!("The script failed: Error: notion: {said} (unknown at :8:3)"), ..Default::default() }];
    obs
}

fn calls(seen: &Arc<Mutex<Vec<String>>>) -> usize {
    seen.lock().unwrap().len()
}

#[test]
fn with_someone_there_the_sign_in_page_opens_the_run_waits_on_it_and_goes_on_once_they_signed_in() {
    let (agent, id, seen) = started(true);
    let first = agent.step(&id, at("https://mail.google.com/mail/u/0/#inbox")).unwrap();
    let asked = calls(&seen);
    let second = agent.step(&id, signed_out(&first)).unwrap();
    assert_eq!(calls(&seen), asked, "no model is asked what to do");
    assert_eq!(second.status, Status::Working);
    assert!(second.message.starts_with("Waiting for you: Sign in to Notion"), "{}", second.message);
    assert!(second.hand.as_ref().is_some_and(|stop| stop.reason == StopReason::Credentials), "{:?}", second.hand);
    match second.actions.as_slice() {
        [action] => assert!(matches!(&action.kind, Kind::NewTab { url, background: false } if url == "https://www.notion.so/login"), "{:?}", action.kind),
        other => panic!("one tab, the sign-in page: {other:?}"),
    }
    // The sign-in page as it opened, at its own address: the run waits there, with no call.
    let third = agent.step(&id, at("https://www.notion.so/login?from=sid")).unwrap();
    assert!(third.hand.is_some() && third.actions.is_empty(), "{third:?}");
    assert_eq!(calls(&seen), asked);
    // Signed in, the page moved on: the model goes on, told the person worked on the page.
    let fourth = agent.step(&id, at("https://www.notion.so/workspace-home")).unwrap();
    assert!(calls(&seen) > asked, "the model is asked again");
    let prompt = seen.lock().unwrap().last().cloned().unwrap_or_default();
    assert!(prompt.contains("the person worked on the page") && prompt.contains("Sid has no Notion login"), "{prompt}");
    // Still no login after that: the model is told to report it, and no second tab opens.
    let fifth = agent.step(&id, signed_out(&fourth)).unwrap();
    assert!(fifth.hand.is_none() && !fifth.actions.iter().any(|action| matches!(action.kind, Kind::NewTab { .. })), "{fifth:?}");
    let prompt = seen.lock().unwrap().last().cloned().unwrap_or_default();
    assert!(prompt.contains("still finds no login after the person was asked"), "{prompt}");
}

#[test]
fn with_no_one_there_the_run_ends_asking_for_the_sign_in() {
    let (agent, id, _seen) = started(false);
    let first = agent.step(&id, at("https://mail.google.com/mail/u/0/#inbox")).unwrap();
    let second = agent.step(&id, signed_out(&first)).unwrap();
    assert_eq!(second.status, Status::NeedPerson);
    let stop = second.stop.expect("a stop for the person");
    assert_eq!(stop.reason, StopReason::Credentials);
    assert!(stop.action.contains("Sign in to Notion in Sid (https://www.notion.so/login)"), "{}", stop.action);
    assert!(!second.actions.iter().any(|action| matches!(action.kind, Kind::NewTab { .. })), "no tab opens with no one there");
}
