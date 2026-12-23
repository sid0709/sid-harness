//! What a "done" is sent back for: only what more work can mend, named with what was shown against it.

use super::*;

use crate::profile::Profile;
use crate::run::{Config, Step};
use crate::task::Task;
use crate::testing::{Chooses, Sequenced, look};

/// A run with one requirement the checker could not confirm, read by a checker that picks `option` for what is shown against it;
/// what its first "done" came to, and what the model was told at the look after it.
fn done_read_as(option: &str) -> (Step, Option<String>) {
    let done = r#"{"status":"done","message":"Written.","answer":"The record is written.","actions":[]}"#;
    let (model, seen) = Sequenced::new(&[done]);
    let agent = Agent::new(Config { done_passes: 1, max_stale: 100, ..Config::default() }, model).with_decider(Chooses::of(option));
    let mut task = Task::new("write the record of each laptop with its specifications, and change only your own page");
    task.requirements = vec!["each laptop with its specifications".to_string()];
    let id = agent.start(task, Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    let told = (first.status == Status::Working).then(|| {
        agent.step(&id, look(true, &[])).unwrap();
        seen.lock().unwrap()[1].clone()
    });
    (first, told)
}

/// A table left "not confirmed" where the pages held the values is mended by more work: the "done" is sent back saying what is
/// missing, not only quoting the requirement (a run re-read the request to quote it exactly instead, 2026-12-10).
#[test]
fn a_requirement_left_unknown_sends_the_done_back_saying_so() {
    let (first, told) = done_read_as("missing");
    assert_eq!(first.message, DONE_PASS_MESSAGE);
    let told = told.expect("sent back");
    assert!(told.contains("\"each laptop with its specifications\" (0% sure it is met): the result or the answer leaves out part of it, or says it is unknown or not confirmed"), "{told}");
    assert!(told.contains("Mend exactly what each one names"), "{told}");
}

/// A rule of what the run was not to do, shown broken, is not mended by more of the run; and a requirement nothing shown speaks
/// against is no gap. Either way the first "done" stands, naming what the check could not confirm.
#[test]
fn a_rule_shown_broken_or_nothing_shown_lets_the_done_stand_named() {
    for option in ["broken", "nothing"] {
        let (first, told) = done_read_as(option);
        assert_eq!(first.status, Status::Done, "{option}");
        assert!(told.is_none(), "{option}");
        assert_eq!(first.message, "Written.", "{option}: the model's own line stays as it is");
        assert_eq!(first.report.unwrap().not_confirmed, ["each laptop with its specifications"], "{option}");
    }
}

/// A decision model that cannot be asked: what was asked of it is counted.
struct Away(std::sync::Arc<std::sync::Mutex<usize>>);

impl crate::ports::Decider for Away {
    fn decide(&self, _: crate::ports::Decision) -> Result<crate::ports::Verdicts, crate::ports::Error> {
        *self.0.lock().unwrap() += 1;
        Err(crate::ports::Error::new(crate::ports::ErrorKind::Server, "the decision model is away"))
    }
    fn name(&self) -> &str {
        "away"
    }
}

/// A run whose model says "done" and then `said` to the questions put to it in words, with a decision model that is away.
fn done_checked_in_words(said: &[&str]) -> (Step, usize, Vec<String>) {
    let done = r#"{"status":"done","message":"Sent.","answer":"The form was sent.","actions":[]}"#;
    let (model, seen) = Sequenced::new(&[&[done], said].concat());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(0));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(Box::new(Away(asked.clone())));
    let mut task = Task::new("send the form with my name");
    task.requirements = vec!["the form sent".to_string(), "with the person's name".to_string()];
    let id = agent.start(task, Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    let asked = *asked.lock().unwrap();
    let seen = seen.lock().unwrap().clone();
    (step, asked, seen)
}

/// One endpoint that is down is no reason to take a "done" unread: the driving model reads it against the request, in words. What
/// it cannot confirm counts as the decision model's answer would.
#[test]
fn a_done_the_decision_model_cannot_read_is_read_by_the_driving_model() {
    let met = r#"{"answers":{"r1":{"probability":0.95},"r2":{"probability":0.9}}}"#;
    let (step, asked, seen) = done_checked_in_words(&[met]);
    assert_eq!((step.status, asked), (Status::Done, 1));
    assert!(seen[1].contains("- r2 (yes/no): The request asks for this: \"with the person's name\"."), "{}", seen[1]);
    let report = step.report.unwrap();
    assert!(report.not_confirmed.is_empty() && !report.unchecked);

    let unmet = r#"{"answers":{"r1":{"probability":0.95},"r2":{"probability":0.1}}}"#;
    let gap = r#"{"answers":{"g1":{"choice":"missing","probabilities":{"missing":0.9,"nothing":0.1}}}}"#;
    let (step, asked, seen) = done_checked_in_words(&[unmet, gap]);
    assert_eq!((step.status, step.message.as_str()), (Status::Working, DONE_PASS_MESSAGE), "sent back for what it leaves out");
    assert_eq!((asked, seen.len()), (1, 3), "the checks rest: the second question goes to the driving model at once");
}

/// When no model can be asked the "done" stands as the word of the model that did the work, and its report says that it is only that.
#[test]
fn a_done_nobody_can_read_stands_and_says_it_was_not_checked() {
    let (step, _, _) = done_checked_in_words(&["I cannot say."]);
    assert_eq!((step.status, step.answer.as_deref()), (Status::Done, Some("The form was sent.")));
    let report = step.report.unwrap();
    assert!(report.unchecked && report.not_confirmed.is_empty());
}

/// A requirement the checker left out of its answer was counted as met. It is named as not confirmed, and is no work to send back.
#[test]
fn a_requirement_the_checker_leaves_out_is_not_confirmed_and_sends_nothing_back() {
    let (step, _, seen) = done_checked_in_words(&[r#"{"answers":{"r1":{"probability":0.95}}}"#]);
    assert_eq!((step.status, seen.len()), (Status::Done, 2), "no question what speaks against it");
    assert_eq!(step.report.unwrap().not_confirmed, ["with the person's name"]);
}

/// A real Agent step with scripted planner and checker responses. The
/// JavaScript string alone must never establish that the sheet was saved.
#[test]
fn verified_research_can_end_with_an_unavailable_detail_but_not_an_unfinished_action() {
    use crate::browse::ResearchWrite;
    use serde_json::json;
    let done = r#"{"status":"done","message":"Written.","answer":"verified=true","actions":[]}"#;
    let stop = r#"{"status":"stuck","message":"No date","actions":[],"stop":{"reason":"page_problem","problem":"No founding date for Acme","action":"Leave B2 blank."}}"#;
    for (reply, verified, decision, expected) in [
        (done, false, "missing", Status::Working),
        (done, true, "missing", Status::Done),
        (done, true, "wrong", Status::Working),
        (done, true, "unfinished", Status::Working),
        (stop, true, "missing", Status::Done),
    ] {
        let (model, _) = Sequenced::new(&[reply]);
        let agent=Agent::new(Config {done_passes:1,..Config::default()},model).with_decider(Chooses::of(decision));
        let mut task=Task::new("기업을 Google Sheets에 조사해 주세요");
        task.autonomy=Autonomy::Auto;
        task.requirements=vec!["회사명, 설립연도, 웹사이트".into()];
        let id=agent.start(task,Profile::default());
        let columns=vec!["회사명".into(),"설립연도".into(),"웹사이트".into()];
        let handle=agent.session(&id).unwrap();
        {
            let mut s=handle.lock().unwrap();
            s.research.observe(&columns,"a".into(),&json!({"values":["Acme","","a.example"]}));
            if verified {
                s.research.record(ResearchWrite::Verified{
                    url:"https://example.test/sheet".into(),identity:0,
                    rows:vec![columns,vec!["Acme".into(),"".into(),"a.example".into()]],
                    gaps:vec![json!({"entity":"Acme","field":"설립연도","cell":"B2"})],
                });
            }
        }
        let step=agent.step(&id,look(false,&[])).unwrap();
        assert_eq!(step.status,expected,"{decision} {reply} {}",step.message);
        if expected==Status::Done {
            let answer=step.answer.unwrap();
            assert!(answer.contains("Acme 설립연도 (B2)") && answer.contains("https://example.test/sheet"),"{answer}");
        }
    }
}
