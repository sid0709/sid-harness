//! What a "done" is sent back for: only what more work can mend, named with what was shown against it.

use super::*;

use crate::profile::Profile;
use crate::run::{Config, Step};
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
        assert!(first.message.contains("Not confirmed on the page: \"each laptop with its specifications\"."), "{option}: {}", first.message);
    }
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
                    url:"https://example.test/sheet".into(),company:0,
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
