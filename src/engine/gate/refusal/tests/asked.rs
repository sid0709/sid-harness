//! What the decision model is asked of a click, and what is told of the answers beside the refusal.

use super::super::asked::lines_to_ask;
use super::*;
use crate::todo::{FieldState, FieldStatus};

const OLD_ALERT: &str = "Two tries are left.";

fn pressed_on(page: &PageMap) -> Pressed {
    Pressed { url: FORM.into(), before: PageWords::of(Some(page)), id: "s1a1".into(), click: "the click on \"Open account\"".into(), control: String::new(), waits: 0, read: None }
}

/// The lines put up are what the page puts forward as messages, what the last refusal said while it shows, and what is new: each once, and
/// not without end.
#[test]
fn the_lines_put_up_are_the_messages_the_last_reason_and_what_is_new() {
    let before = form("k7f2", &[("alert", OLD_ALERT, "", &[]), ("text", NO_ACCOUNT, "", &[]), ("text", "Help is here.", "", &[])]);
    let now = PageWords::of(Some(&form("", &[("alert", OLD_ALERT, "", &[]), ("text", NO_ACCOUNT, "", &[]), ("text", "Help is here.", "", &[]), ("alert", "New alert.", "", &[]), ("text", "New line.", "", &[])])));
    let earlier = Refusal { said: NO_ACCOUNT.into(), ..Default::default() };
    assert_eq!(lines_to_ask(&pressed_on(&before), &now, Some(&earlier)), [OLD_ALERT, "New alert.", NO_ACCOUNT, "New line."]);
    assert_eq!(lines_to_ask(&pressed_on(&before), &now, None), [OLD_ALERT, "New alert.", "New line."]);
    let many: Vec<String> = (1..=30).map(|n| format!("Line number {}.", "x".repeat(n))).collect();
    let many: Vec<Line> = many.iter().map(|line| ("text", line.as_str(), "", [].as_slice())).collect();
    assert_eq!(lines_to_ask(&pressed_on(&before), &PageWords::of(Some(&form("", &many))), None).len(), 20);
}

/// The decision model is told what the click brought and what it took away, the fields the page marks, and whether the page still says what
/// it said to the click before.
#[test]
fn what_came_what_went_and_what_the_page_said_before_go_with_the_question() {
    let mut run = Run::new(&[SEND, SEND, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[("text", OLD_ALERT, "", &[])]));
    let refused = || map(&[("heading", "Open an account", "", &[]), ("textbox", "Email", "a@example.test", &[]), ("textbox", "Code", "", &["invalid"]), ("button", "Open account", "", &[]), ("text", NO_ACCOUNT, "", &[])]);
    run.sees(refused());
    run.sees(refused());
    let judged = run.judged();
    let first = state(&judged[0]);
    assert!(first.contains(&format!("Lines that are new on the page since that click: {NO_ACCOUNT:?}\nLines that were there before that click and are gone: {OLD_ALERT:?}\nFields the page itself marks as wrong now: \"Code\"\n")), "{first}");
    assert!(!first.contains("The page refused the click before this one"), "{first}");
    let second = state(&judged[1]);
    assert!(second.contains("Lines that are new on the page since that click: (none)\nLines that were there before that click and are gone: (none)\n"), "{second}");
    assert!(second.contains(&format!("The page refused the click before this one, saying {NO_ACCOUNT:?}. It still says so after this one: it refused this one too.\n")), "{second}");
}

/// A message the page put forward before the click may be its answer too, given again: it is asked about though nothing on the page is new.
#[test]
fn a_message_that_was_there_before_the_click_is_asked_about() {
    let page = || form("k7f2", &[("alert", CODE_WRONG, "", &[])]);
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["answers"]), ("line", &[CODE_WRONG])]);
    run.sees(page());
    run.sees(page());
    assert_eq!(run.judged().len(), 1);
    assert!(run.told().contains(&format!("It says: {CODE_WRONG:?}.")), "{}", run.told());
}

/// What the browser reports beside the page (a dialog it answered) is asked about with it, and bears a refusal out where no line of the page
/// says so. A refusal without a sentence stands on its address until the page takes the click.
#[test]
fn a_report_of_the_browser_bears_a_refusal_out() {
    let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
    let reported = Observation { url: FORM.into(), page: Some(form("k7f2", &[])), viewport, notes: vec![format!("The page showed a dialog, and it was closed: {NO_ACCOUNT:?}")], ..Default::default() };
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["other"])]);
    run.sees(form("k7f2", &[]));
    run.sees_after(ActionResult { ok: true, ..Default::default() }, reported);
    assert_eq!(run.judged().len(), 1);
    assert!(run.told().contains("The page did not accept the click on \"Open account\". It still shows the form. It names no answer as missing or wrong"), "{}", run.told());
    run.sees(form("k7f2", &[]));
    assert!(run.told().contains("The page refused the click on \"Open account\". It names no answer as wrong.\n"), "{}", run.told());
}

/// A look that came without a map says nothing against the refusal that was told: it stands.
#[test]
fn a_refusal_stands_at_a_look_without_a_map() {
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(form("", &[("text", NO_ACCOUNT, "", &[])]));
    let session = run.agent.session(&run.id).unwrap();
    assert!(session.lock().unwrap().refusal_here(&Observation { url: FORM.into(), ..Default::default() }).is_some());
}

/// Beside a refusal of an answer the model is told what it read as empty itself, once the sentence is told once and what else is new, and
/// the page is gone through again. A refusal for another reason sends nobody through the answers.
#[test]
fn an_answer_that_is_refused_comes_with_the_fields_read_as_empty() {
    let hint = "Fields with a star are needed.";
    for (outcome, answers) in [("answers", true), ("other", false)] {
        let mut run = Run::new(&[SEND, WAIT], &[("outcome", &[outcome]), ("line", &[CODE_WRONG])]);
        run.sees(form("", &[]));
        {
            let session = run.agent.session(&run.id).unwrap();
            let mut session = session.lock().unwrap();
            session.fields = vec![FieldState { label: "Code".into(), y: 60.0, state: FieldStatus::Empty }, FieldState { label: "Email".into(), y: 40.0, state: FieldStatus::Filled }];
            session.fields_url = FORM.into();
        }
        run.sees(form("", &[("text", CODE_WRONG, "", &[]), ("text", hint, "", &[])]));
        let told = run.told();
        assert_eq!(told.contains("You read these fields as empty: \"Code\"."), answers, "{told}");
        let note = told.lines().find(|line| line.contains("did not accept")).unwrap();
        assert_eq!(note.matches(&format!("{CODE_WRONG:?}")).count(), 1, "{note}");
        assert!(note.contains(&format!("Also new on it since that click: {hint:?}.")), "{note}");
        assert_eq!(run.agent.session(&run.id).unwrap().lock().unwrap().survey_again, answers);
    }
}
