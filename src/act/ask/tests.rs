use super::*;
use crate::page::{PageMap, PageNode};
use crate::profile::Profile;
use crate::run::Config;
use crate::task::Task;
use crate::testing::{Replying, Sure, look};

const REPLY: &str = r#"{"status":"working","message":"Looking.","observation":"The page lists an author with the same surname as the person in my notes, so she is confirmed as a co-author.","memo":"The person in my notes is the first one.","actions":[{"kind":"wait","ms":100}]}"#;

/// What the model is sent at its second look, when the decision model reads what it said at the first as these probabilities.
fn second_look(supported: f64, conflated: f64) -> String {
    let (model, seen) = Replying::new(REPLY);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(Sure::of(&[(ASK_SUPPORTED, supported), (ASK_CONFLATED, conflated)]));
    let mut task = Task::new("find the author");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let page = || {
        let mut obs = look(false, &[]);
        obs.url = "https://example.test/".to_string();
        obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "A Person".into(), ..Default::default() }] });
        obs
    };
    agent.step(&id, page()).unwrap();
    agent.step(&id, page()).unwrap();
    let seen = seen.lock().unwrap();
    seen[1].clone()
}

#[test]
fn a_report_the_decision_model_says_takes_two_things_for_one_is_told_to_the_model_at_its_next_look() {
    let text = second_look(0.9, 0.9);
    assert!(text.contains("treating two different things as one") && text.contains("co-author"), "{text}");
}

#[test]
fn a_report_the_page_does_not_bear_out_is_told_and_one_it_does_is_not() {
    assert!(second_look(0.05, 0.0).contains("could not find what you wrote there"));
    assert!(!second_look(0.9, 0.05).contains("A check of your last observation"));
}
