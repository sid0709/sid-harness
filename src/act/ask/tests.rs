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

/// A decision model that answers none of what it is asked.
struct Mute;

impl Decider for Mute {
    fn decide(&self, _: Decision) -> Result<Verdicts, Error> {
        Ok(Verdicts::default())
    }

    fn name(&self) -> &str {
        "mute"
    }
}

/// A report that was asked about and not answered is no report the page bears out: the audit could not be made. One that was not asked
/// about, since the model reported nothing, leaves only the cause to read.
#[test]
fn an_audit_without_an_answer_about_the_report_could_not_be_made() {
    assert!(ask_audit(&Mute, "", "", "", "The page lists an author.", None).is_err());
    let audited = ask_audit(&Mute, "", "", "", "", None).unwrap();
    assert_eq!((audited.supported, audited.conflated, audited.cause), (None, 0.0, None));
}

#[test]
fn a_report_the_page_does_not_bear_out_is_told_and_one_it_does_is_not() {
    assert!(second_look(0.05, 0.0).contains("could not find what you wrote there"));
    assert!(!second_look(0.9, 0.05).contains("A check of your last observation"));
}
