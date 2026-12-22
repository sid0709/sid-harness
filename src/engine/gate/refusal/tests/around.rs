//! What the rest of a look does beside a refusal: which clicks are judged at all, and what is not said or done twice.

use super::*;
use crate::action::Target;
use crate::plans::{Plan, Plans, page_key};

fn refused() -> PageMap {
    form("", &[("text", NO_ACCOUNT, "", &[])])
}

/// A click that did not go out, or that the browser held back, leaves nothing to judge.
#[test]
fn a_click_that_did_not_go_out_is_not_judged() {
    let failed = ActionResult { error: "The control is disabled on the live page.".into(), ..Default::default() };
    let held = ActionResult { ok: true, held: true, ..Default::default() };
    let skipped = ActionResult { ok: true, skipped: true, ..Default::default() };
    for result in [failed, held, skipped] {
        let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
        run.sees(form("k7f2", &[]));
        let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
        run.sees_after(result.clone(), Observation { url: FORM.into(), page: Some(refused()), viewport, ..Default::default() });
        assert!(run.judged().is_empty() && run.refusal().is_none(), "{result:?}");
    }
}

/// The form refused once, then sent again by a plan that goes on past the click: the next batch, a scroll, goes out while the checker
/// is asked whether the page shows the next step, and the answer is read at the look after it.
const ON: &str = r#"{"status":"working","message":"Going on.","actions":[{"kind":"click","target":4,"label":"Open account","commit":"next","check":"the next step is shown"},{"kind":"scroll","dy":100},{"kind":"wait","ms":100}]}"#;

fn sent_again_with(reads: &[(&str, &[&str])], page: &dyn Fn() -> PageMap) -> Run {
    let mut reads = reads.to_vec();
    reads.extend([("outcome", ["answers"].as_slice()), ("line", [CODE_WRONG].as_slice())]);
    let mut run = Run::new(&[SEND, TYPE, ON, WAIT], &reads);
    run.sees(form("k7f3", &[]));
    run.sees(form("", &[("alert", CODE_WRONG, "", &[])]));
    run.sees(form("k7f2", &[]));
    let looks = run.looks();
    let step = run.sees(page());
    assert!(run.looks() == looks && matches!(step.actions[0].kind, Kind::Scroll { .. }), "the plan goes on without the model: {step:?}");
    assert!(run.agent.session(&run.id).unwrap().lock().unwrap().pending_check.is_some(), "the check is being made beside it");
    assert_eq!((run.judged().len(), run.refusal().map(|refusal| refusal.times)), (1, Some(1)), "nobody has said yet what became of the click");
    run
}

/// The checker saw what the model expected of the click: the page took it, and the count of the refusals ends.
#[test]
fn a_plan_that_goes_on_past_the_click_ends_the_count_once_the_check_says_so() {
    let next = || map(&[("heading", "Where do you live?", "", &[]), ("textbox", "Street", "", &[])]);
    let mut run = sent_again_with(&[("matches", &["0.95"])], &next);
    run.sees(next());
    assert!(run.refusal().is_none());
    run.sees(next());
    assert_eq!(run.judged().len(), 1, "a click the page took is not asked about");
}

/// The checker did not see it: the plan ends there, and the click is judged at that look, as the second one the page refused.
#[test]
fn a_plan_that_went_past_a_refused_click_has_it_judged_when_the_check_says_no() {
    let wrong = || form("", &[("alert", CODE_WRONG, "", &[])]);
    let mut run = sent_again_with(&[("matches", &["0.02"]), ("contradicted", &["0.97"])], &wrong);
    run.sees(wrong());
    assert_eq!((run.judged().len(), run.refusal().unwrap().times), (2, 2));
    assert!(run.thought().contains("did not accept the click on \"Open account\" 2 times in a row"), "{}", run.thought());
}

/// The checker could not tell, or found the page still loading: the plan goes on, and the click is judged at the model's next look.
#[test]
fn a_plan_that_goes_on_without_a_yes_leaves_the_click_to_be_judged() {
    let wrong = || form("", &[("alert", CODE_WRONG, "", &[])]);
    // The first "matches" is the check of the code typed before; the fourth "loading" is asked with the check of the click.
    let unsure: [(&str, &[&str]); 1] = [("matches", &["0.95", "0.5"])];
    let loading: [(&str, &[&str]); 2] = [("matches", &["0.95", "0.1"]), ("loading", &["0.0", "0.0", "0.0", "0.9", "0.0"])];
    for reads in [&unsure[..], &loading[..]] {
        let mut run = sent_again_with(reads, &wrong);
        let looks = run.looks();
        run.sees(wrong());
        assert_eq!((run.looks(), run.judged().len(), run.refusal().unwrap().times), (looks, 1, 1), "the click still waits to be judged");
        run.sees(wrong());
        assert_eq!((run.judged().len(), run.refusal().unwrap().times), (2, 2));
    }
}

/// The same where the check is waited for, which it is once one before it was unsure.
#[test]
fn a_check_that_is_waited_for_and_unsure_leaves_the_click_to_be_judged() {
    let mut task = Task::new("open an account").with_autonomy(Autonomy::Auto);
    task.mode = Mode::Dom;
    let config = Config { max_stale: 100, defer_checks: false, ..Config::default() };
    let mut run = Run::with(config, task, &[ON, WAIT], &[("outcome", &["answers"]), ("line", &[CODE_WRONG]), ("matches", &["0.5"])]);
    let wrong = || form("", &[("alert", CODE_WRONG, "", &[])]);
    run.sees(form("k7f3", &[]));
    while run.looks() == 1 {
        assert!(run.judged().is_empty());
        run.sees(wrong());
    }
    assert_eq!(run.judged().len(), 1);
}

/// A page the checker finds loading is waited for, which is not going on past the click.
#[test]
fn a_page_the_checker_waits_for_has_not_taken_the_click() {
    let on = r#"{"status":"working","message":"Going on.","actions":[{"kind":"click","target":4,"label":"Open account","commit":"next","check":"the next step is shown"},{"kind":"click","target":3,"label":"Code"},{"kind":"type","text":"k7f2"}]}"#;
    let mut run = Run::new(&[on, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT]), ("matches", &["0.02"]), ("contradicted", &["0.97"]), ("loading", &["0.0", "0.9", "0.0"])]);
    run.sees(form("k7f2", &[]));
    let step = run.sees(refused());
    assert!(run.looks() == 1 && matches!(step.actions[..], [Action { kind: Kind::Wait { .. }, .. }]), "{step:?}");
    run.sees(refused());
    assert_eq!((run.looks(), run.judged().len()), (2, 1));
    assert!(run.told().contains(&format!("It says: {NO_ACCOUNT:?}.")), "{}", run.told());
}

/// Pages read out of sight leave the page as it was: the click made on it is still judged when the page answers.
#[test]
fn a_page_read_out_of_sight_does_not_let_the_click_go() {
    let read = r#"{"status":"working","message":"Reading.","actions":[{"kind":"read_pages","urls":["https://example.test/help"]}]}"#;
    let mut run = Run::new(&[SEND, read, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    let step = run.sees(form("k7f2", &[]));
    assert!(matches!(step.actions[..], [Action { kind: Kind::ReadPages { .. }, .. }]), "{step:?}");
    run.sees(refused());
    assert_eq!(run.judged().len(), 1);
}

/// A check of what was done later says nothing of a click the model has already seen the page keep silent about.
#[test]
fn a_check_of_what_came_later_does_not_let_the_click_go() {
    let look = r#"{"status":"working","message":"Looking.","actions":[{"kind":"wait","ms":100,"check":"the form is shown"},{"kind":"scroll","dy":100},{"kind":"wait","ms":100}]}"#;
    let mut run = Run::new(&[SEND, look, WAIT], &[("outcome", &["silent"]), ("matches", &["0.95"])]);
    run.sees(form("k7f2", &[]));
    run.sees(form("k7f2", &[]));
    let looks = run.looks();
    let hint: Line = ("text", "Fields with a star are needed", "", &[]);
    while run.looks() == looks {
        run.sees(form("k7f2", &[hint]));
    }
    assert_eq!(run.judged().len(), 1, "the page says something new, and the click is still there to be asked about");
}

/// A plan kept for a page is not made again while the page stands by a refusal: the model looks at it.
#[test]
fn no_kept_plan_is_made_again_while_a_refusal_stands() {
    let page = || form("", &[("text", NO_ACCOUNT, "", &[]), ("checkbox", "I agree", "", &["checked"])]);
    let kept = Plan {
        site: "example.test".into(),
        key: page_key(&page()),
        reply: r#"{"status":"working","message":"Going on.","actions":[{"kind":"click","target":4,"label":"Open account","commit":"next"}]}"#.into(),
        identities: [(4, Target { id: 4, role: "button".into(), name: "Open account".into(), ..Default::default() })].into(),
        ok: 1,
        ..Default::default()
    };
    for (outcome, looks) in [("accepted", 2), ("other", 3)] {
        let mut task = Task::new("open an account").with_autonomy(Autonomy::Auto);
        task.plans = Plans { plans: vec![kept.clone()] };
        let mut run = Run::of(task, &[SEND, WAIT], &[("outcome", &[outcome]), ("line", &[NO_ACCOUNT])]);
        run.sees(form("k7f2", &[]));
        run.sees(refused());
        run.sees(page());
        assert_eq!(run.looks(), looks, "{outcome}");
    }
}

/// A refusal is told once: the page is not asked too whether it shows an error of the site, for which the button would be pressed again.
#[test]
fn a_refusal_is_not_also_taken_for_an_error_of_the_site() {
    for (outcome, asked) in [("silent", true), ("other", false)] {
        let mut run = Run::new(&[SEND, SEND, WAIT], &[("outcome", &[outcome]), ("line", &[NO_ACCOUNT]), ("site_error", &["0.9"])]);
        run.sees(form("k7f2", &[]));
        run.sees(refused());
        run.sees(refused());
        assert_eq!(run.asked.lock().unwrap().iter().any(|decision| decision.rule == "site_error"), asked, "{outcome}");
    }
}

/// A message beside an answer that was put right may be an old one, so a screen that stays the same is told as before after a refusal of an
/// answer. A refusal told at that very look, or one that no answer can change, says itself why the screen is the same.
#[test]
fn an_unchanged_screen_is_told_as_before_unless_the_refusal_explains_it() {
    let same = "the screen looks the same";
    for (outcome, told) in [("answers", true), ("other", false)] {
        let mut run = Run::new(&[SEND, WAIT], &[("outcome", &[outcome]), ("line", &[NO_ACCOUNT])]);
        run.sees(form("k7f2", &[]));
        run.sees(refused());
        run.sees(refused());
        assert_eq!(run.told().contains(same), told, "{outcome}: {}", run.told());
    }
    let next = SEND.replace("create_account", "next");
    let mut run = Run::new(&[SEND, &next, WAIT], &[("outcome", &["answers"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    run.sees(refused());
    assert!(run.thought().contains("did not accept the click on \"Open account\" 2 times in a row") && !run.thought().contains(same), "{}", run.thought());
}

/// A run the harness ends is asked for its last answer with the refusal beside it.
#[test]
fn the_last_answer_is_asked_for_with_the_refusal_beside_it() {
    let last = r#"{"status":"stuck","message":"Ended.","answer":"The site opens no account now.","actions":[]}"#;
    let mut task = Task::new("open an account").with_autonomy(Autonomy::Auto);
    task.mode = Mode::Dom;
    let mut run = Run::with(Config { max_stale: 2, ..Config::default() }, task, &[SEND, WAIT, WAIT, last], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    for _ in 0..2 {
        assert_eq!(run.sees(refused()).status, Status::Working);
    }
    assert_eq!(run.sees(refused()).status, Status::Stuck);
    let told = run.told();
    assert!(told.contains("The run is ending now") && told.contains(&format!("The page refused the click on \"Open account\", and still says: {NO_ACCOUNT:?}.")), "{told}");
}

/// Where the page is only seen as a picture the decision model judges by that, and the refusal is told without a sentence of the page.
#[test]
fn a_page_seen_as_a_picture_is_judged_by_the_picture() {
    let send = r#"{"status":"working","message":"Sending.","actions":[{"kind":"click","x":10,"y":10,"label":"Open account","commit":"create_account"}]}"#;
    let mut run = Run::with(Config { max_stale: 100, ..Config::default() }, Task::new("open an account").with_autonomy(Autonomy::Auto), &[send, WAIT], &[("outcome", &["other"])]);
    let done = || ActionResult { ok: true, ..Default::default() };
    run.sees_after(done(), crate::testing::look(false, &[]));
    run.sees_after(done(), crate::testing::look(false, &[]));
    let judged = run.judged();
    assert_eq!(judged.len(), 1);
    assert_eq!(judged[0].questions.keys().collect::<Vec<_>>(), ["outcome"]);
    assert!(judged[0].state.iter().any(|part| matches!(part, Part::Image(_))), "{:?}", judged[0].state);
    assert!(run.told().contains("The page did not accept the click on \"Open account\". It still shows the form."), "{}", run.told());
}

/// A fill of the answers the page refused gives each anew, whatever its control shows, and the click that sends the page goes after it
/// with no look of the model's between: the browser itself sees that they are set. A first fill leaves alone what holds already.
#[test]
fn a_fill_after_a_refusal_gives_its_answers_anew_and_the_page_is_sent_after_it() {
    const FILL: &str = r#"{"status":"working","message":"Filling in.","actions":[{"kind":"fill","entries":[{"target":3,"value":"k7f2"}]},{"kind":"click","target":4,"label":"Open account","commit":"create_account"}]}"#;
    let viewport = || Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
    let proved = |run: &mut Run, page: PageMap| run.sees_after(ActionResult { ok: true, proved: true, ..Default::default() }, Observation { url: FORM.into(), page: Some(page), viewport: viewport(), ..Default::default() });
    let anew = |step: &Step| step.actions.iter().map(|action| action.entry.as_ref().map(|entry| entry.anew)).collect::<Vec<_>>();
    let mut run = Run::new(&[FILL, FILL, WAIT], &[("outcome", &["answers"]), ("line", &[CODE_WRONG])]);
    let step = run.sees(form("", &[]));
    assert_eq!(anew(&step), [Some(false)]);
    let step = proved(&mut run, form("k7f2", &[]));
    assert_eq!((anew(&step), run.looks()), (vec![None], 1), "the click goes out: {step:?}");
    let step = run.sees(form("", &[("alert", CODE_WRONG, "", &[])]));
    let told = run.told();
    assert!(told.contains("with one fill, which enters each anew") && told.contains("and after the fill the click that sends the page"), "{told}");
    assert_eq!(anew(&step), [Some(true)]);
    assert!(step.dropped.is_empty(), "{:?}", step.dropped);
    let step = proved(&mut run, form("k7f2", &[("alert", CODE_WRONG, "", &[])]));
    assert_eq!((anew(&step), run.looks()), (vec![None], 2), "the click goes out again: {step:?}");
}
