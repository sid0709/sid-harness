use super::*;

use crate::page::{PageMap, PageNode};
use crate::ports::{Decider, Error, ErrorKind, Verdicts};
use crate::profile::Profile;
use crate::run::{Config, Step};
use crate::task::{Irreversible, Task};
use crate::testing::{Asked, Chooses, Never, Replying, Sequenced, look};

/// A checkout: a link, a box to tick and the button that goes on, whose name does not say that it pays.
fn checkout() -> Observation {
    let mut obs = look(false, &[]);
    let node = |id, role: &str, name: &str, y| PageNode { id, role: role.into(), name: name.into(), x: 5.0, y, w: 40.0, h: 8.0, ..Default::default() };
    obs.page = Some(PageMap { nodes: vec![node(1, "link", "Terms", 5.0), node(2, "checkbox", "Gift", 20.0), node(3, "button", "Continue", 35.0)] });
    obs
}

fn shopping() -> Task {
    let mut task = Task::new("buy the blue mug");
    task.mode = crate::task::Mode::Dom;
    task
}

const PLAN: &str = r#"{"status":"working","message":"Going on.","actions":[{"kind":"click","target":2,"check":"the box is ticked"},{"kind":"click","target":3,"commit":"next"}]}"#;

fn first_step(task: Task, plan: &str, decider: Box<dyn Decider + Send + Sync>) -> Step {
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Replying::new(plan).0).with_decider(decider);
    let id = agent.start(task, Profile::default());
    agent.step(&id, checkout()).unwrap()
}

#[test]
fn a_click_that_pays_is_held_and_asked_about_whatever_the_model_called_it() {
    let step = first_step(shopping(), PLAN, Chooses::of("pay"));
    assert_eq!(step.actions.len(), 1, "the box is ticked, and the button is not pressed: {:?}", step.actions);
    assert_eq!(step.questions.len(), 1);
    assert_eq!(step.questions[0].allows, Some(Irreversible::Pay));
    // One the person keeps for themselves is held with no question, in auto mode too.
    let mut task = shopping().allow(Irreversible::Pay, Allowance::Never);
    task.set_autonomy(Autonomy::Auto);
    let step = first_step(task, PLAN, Chooses::of("pay"));
    assert_eq!((step.actions.len(), step.questions.len()), (1, 0));
    assert!(step.dropped.iter().any(|line| line.contains("the person does this themselves")), "{:?}", step.dropped);
}

#[test]
fn a_click_that_only_goes_on_goes_out() {
    let step = first_step(shopping(), PLAN, Chooses::of("nothing"));
    assert!(step.questions.is_empty() && step.dropped.is_empty(), "{:?} {:?}", step.questions, step.dropped);
    let alone = r#"{"status":"working","message":"Going on.","actions":[{"kind":"click","target":3}]}"#;
    assert_eq!(first_step(shopping(), alone, Chooses::of("nothing")).actions.len(), 1);
}

/// A run that may do everything asks nothing of its clicks, and neither does one whose clicks can commit nothing.
#[test]
fn nothing_is_asked_where_nobody_is_to_be_asked_or_nothing_can_commit() {
    let mut task = shopping();
    task.set_autonomy(Autonomy::Auto);
    first_step(task, PLAN, Box::new(Never));
    let quiet = r#"{"status":"working","message":"Reading.","actions":[{"kind":"click","target":2},{"kind":"click","target":1}]}"#;
    first_step(shopping(), quiet, Box::new(Never));
    // A control the plan goes on to type in is a field, whatever its role.
    let field = r#"{"status":"working","message":"Typing.","actions":[{"kind":"click","target":3},{"kind":"type","text":"Ada"}]}"#;
    first_step(shopping(), field, Box::new(Never));
}

/// The checker is asked of each control once, by what the map calls it, with the page and no picture.
#[test]
fn the_checker_reads_the_control_with_the_page_around_it() {
    let twice = r#"{"status":"working","message":"Adding.","actions":[{"kind":"click","target":3},{"kind":"click","target":3}]}"#;
    let (decider, questions, states) = Asked::recording(&[]);
    first_step(shopping(), twice, decider);
    assert_eq!(questions.lock().unwrap().len(), 1, "{:?}", questions.lock().unwrap());
    assert!(questions.lock().unwrap()[0].starts_with("A helper is about to click button \"Continue\" on this page."));
    let (pictures, text) = states.lock().unwrap()[0].clone();
    assert_eq!(pictures, 0);
    assert!(text.contains("button[3] \"Continue\""), "{text}");
}

/// With the decision model away the driving model is asked, in words; when it cannot say either, its own label stands.
#[test]
fn the_driving_model_reads_the_click_when_the_decision_model_is_away() {
    struct Away;
    impl Decider for Away {
        fn decide(&self, _: Decision) -> Result<Verdicts, Error> {
            Err(Error::new(ErrorKind::Server, "away"))
        }
        fn name(&self) -> &str {
            "away"
        }
    }
    for (said, asked) in [(r#"{"answers":{"e1":{"choice":"delete","probabilities":{"delete":0.9,"nothing":0.1}}}}"#, vec![Some(Irreversible::Delete)]), ("I cannot say.", vec![])] {
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Sequenced::new(&[PLAN, said]).0).with_decider(Box::new(Away));
        let id = agent.start(shopping(), Profile::default());
        let step = agent.step(&id, checkout()).unwrap();
        assert_eq!(step.questions.iter().map(|question| question.allows).collect::<Vec<_>>(), asked, "{said}");
    }
}

/// The kinds asked about are weighed together: an order read as a payment by half and as a form sent by half is asked about, as
/// the likelier of the two. One kind the run may do by itself does not count.
#[test]
fn the_kinds_the_person_is_asked_about_are_weighed_together() {
    let answer = |weights: &[(&str, f64)]| Answer { probabilities: weights.iter().map(|(option, sure)| (option.to_string(), *sure)).collect(), ..Default::default() };
    let order = answer(&[("pay", 0.4), ("send", 0.35), ("nothing", 0.25)]);
    assert_eq!(effect_of(&order, &[Commit::Pay, Commit::Send]).map(|(commit, _)| commit), Some(Commit::Pay));
    assert_eq!(effect_of(&order, &[Commit::Pay]), None);
    assert_eq!(effect_of(&answer(&[("pay", 0.2), ("nothing", 0.8)]), &[Commit::Pay, Commit::Send]), None);
    // A checker that gives no weights is taken at its word.
    assert_eq!(effect_of(&Answer { choice: Some("delete".into()), ..Default::default() }, &[Commit::Delete]), Some((Commit::Delete, 1.0)));
    assert_eq!(effect_of(&Answer { choice: Some("nothing".into()), ..Default::default() }, &[Commit::Delete]), None);
}
