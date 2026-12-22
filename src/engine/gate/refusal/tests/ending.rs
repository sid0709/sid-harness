//! How a run ends on a page that refused it, and that a "done" is as hard as before.

use super::*;

fn refused() -> PageMap {
    form("", &[("text", NO_ACCOUNT, "", &[])])
}

const OTHER: [(&str, &[&str]); 2] = [("outcome", &["other"]), ("line", &[NO_ACCOUNT])];

/// A stop at the look the site first gave its reason at goes back once, to look at one other cause. The one after it stands, with the
/// site's own sentence in it, whoever decides in the run.
#[test]
fn a_stop_goes_back_once_for_one_other_cause_and_then_stands_with_the_sites_sentence() {
    for autonomy in [Autonomy::Auto, Autonomy::Ask] {
        let task = Task::new("open an account").with_autonomy(autonomy).allow(crate::task::Irreversible::CreateAccount, crate::task::Allowance::Auto);
        let mut run = Run::of(task, &[SEND, STOP], &OTHER);
        run.sees(form("k7f2", &[]));
        let back = run.sees(refused());
        assert_eq!((back.status, back.stop), (Status::Working, None));
        let stopped = run.sees(refused());
        assert!(run.told().contains(&format!("Before you end, do once what its words ask, {NO_ACCOUNT:?}, or check the one other cause you find most likely")), "{}", run.told());
        assert_eq!(stopped.status, Status::NeedPerson);
        let stop = stopped.stop.unwrap();
        assert_eq!(stop.reason, StopReason::AccountRejected);
        assert_eq!(stop.problem, format!("The site did not open the account. ({NO_ACCOUNT:?})"));
        assert_eq!(run.looks(), 3);
    }
}

/// A stop after the model had looked again, or had sent the page again and got the same answer, stands at once.
#[test]
fn a_stop_after_another_look_or_another_try_stands_at_once() {
    let mut run = Run::new(&[SEND, WAIT, STOP], &OTHER);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    assert_eq!(run.sees(refused()).status, Status::NeedPerson);

    let mut run = Run::new(&[SEND, SEND, STOP], &OTHER);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    let stopped = run.sees(refused());
    assert_eq!(run.thought.lock().unwrap().len(), 1, "the second refusal is thought about");
    assert_eq!((stopped.status, run.refusal().unwrap().same), (Status::NeedPerson, 2));
}

/// The reason is new at the second refusal, when the first was for an answer that was put right since: one other cause is looked at then too.
#[test]
fn a_stop_at_a_reason_that_is_new_goes_back_though_the_page_had_refused_before() {
    let mut run = Run::new(&[SEND, TYPE, SEND, STOP], &[("outcome", &["answers", "other"]), ("line", &[CODE_WRONG, NO_ACCOUNT])]);
    run.sees(form("k7f3", &[]));
    run.sees(form("", &[("text", CODE_WRONG, "", &[])]));
    run.sees(form("k7f2", &[]));
    assert_eq!(run.sees(refused()).status, Status::Working);
    assert_eq!(run.sees(refused()).status, Status::NeedPerson);
}

/// A site that has nothing for the run is not asked about again once it said so: the stop needs no other word than the site's.
#[test]
fn an_unavailable_stop_stands_on_the_sites_words() {
    let stuck = STOP.replace("need_person", "stuck").replace("account_rejected", "unavailable");
    let mut run = Run::new(&[SEND, WAIT, &stuck], &OTHER);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    let stopped = run.sees(refused());
    assert_eq!((stopped.status, stopped.stop.unwrap().reason), (Status::Stuck, StopReason::Unavailable));
    assert!(run.asked.lock().unwrap().iter().all(|decision| decision.rule != "closed"), "the site has said it");
}

/// A stop the person's own rules do not allow is sent back as before, and so is one at a refusal of an answer, which can be set again.
#[test]
fn a_stop_that_is_not_for_the_refusal_is_judged_as_before() {
    let barred = STOP.replace("account_rejected", "decision");
    let mut run = Run::new(&[SEND, WAIT, &barred], &OTHER);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    assert_eq!(run.sees(refused()).status, Status::Working);

    let mut run = Run::new(&[SEND, WAIT, STOP], &[("outcome", &["answers"]), ("line", &[CODE_WRONG])]);
    let wrong = || form("", &[("text", CODE_WRONG, "", &[])]);
    run.sees(form("k7f2", &[]));
    run.sees(wrong());
    let back = run.sees(wrong());
    assert_eq!(back.status, Status::Working, "the first stop is asked to go through the page, as before");
    assert!(run.agent.session(&run.id).unwrap().lock().unwrap().stop_passes > 0);
}

/// The site's sentence is not put in twice, and a stop for something else keeps its own words.
#[test]
fn the_sites_sentence_is_put_in_once_and_only_into_a_stop_for_the_refusal() {
    let quoted = STOP.replace("The site did not open the account.", NO_ACCOUNT);
    let mut run = Run::new(&[SEND, WAIT, &quoted], &OTHER);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    assert_eq!(run.sees(refused()).stop.unwrap().problem, NO_ACCOUNT);

    let mut reply = Reply { status: Status::NeedPerson, stop: Some(StopInfo { reason: StopReason::VerificationCode, problem: "A code was sent.".into(), action: String::new() }), ..Default::default() };
    let session = run.agent.session(&run.id).unwrap();
    let session = session.lock().unwrap();
    let here = Observation { url: FORM.to_string(), page: Some(refused()), ..Default::default() };
    session.quote_refusal(&here, &mut reply);
    assert_eq!(reply.stop.unwrap().problem, "A code was sent.");
}

/// A refusal makes no "done" easier: what the request asks for is read on the page as ever, and a "done" it does not show is sent back.
#[test]
fn a_done_keeps_its_proof_on_a_page_that_refused() {
    let done = r#"{"status":"done","message":"Done.","answer":"The account is open.","source":[{"node":1,"text":"Open an account"}],"actions":[]}"#;
    let mut run = Run::new(&[SEND, done], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT]), ("s0", &["0.9"]), ("r1", &["0.05"]), ("g1", &["unfinished"])]);
    run.sees(form("k7f2", &[]));
    let step = run.sees(refused());
    assert_eq!((step.status, step.message.as_str()), (Status::Working, DONE_PASS_MESSAGE));
}
