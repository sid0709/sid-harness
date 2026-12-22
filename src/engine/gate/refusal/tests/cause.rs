//! A cause the model gives that the page does not state is told as a guess.

use super::*;
use crate::gate::refusal::cause::CauseCheck;

const GUESS: &str = "The code was wrong again.";

fn refused() -> PageMap {
    form("", &[("text", NO_ACCOUNT, "", &[])])
}

/// What the model writes of the refusal is read beside its report of the page, in the same question. The sentence that gives a cause the
/// page does not state comes back once as a guess, and stands beside the refusal from then on.
#[test]
fn a_cause_the_page_does_not_state_comes_back_once_as_a_guess_and_stands_beside_the_refusal() {
    let guessing = r#"{"status":"working","observation":"The form is still there.","message":"Trying a new code.","memo":"- Sent the form twice.\n- The code was wrong again. Next: read the new one.","actions":[{"kind":"wait","ms":100}]}"#;
    let mut run = Run::new(&[SEND, guessing], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT]), ("supported", &["0.95"]), ("cause", &[GUESS])]);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    assert!(!run.told().contains("a guess. "), "nothing was guessed yet: {}", run.told());
    run.sees(refused());
    let told = run.told();
    assert!(told.contains(&format!("You gave this as the cause why the page did not accept the click on \"Open account\": {GUESS:?}. No sentence of the page says so: its words are {NO_ACCOUNT:?}.")), "{told}");
    assert!(told.contains(&format!("It names no answer as wrong. You gave this as the cause: {GUESS:?}. The page does not say so: it is a guess.\n")), "{told}");
    run.sees(refused());
    assert!(!run.told().contains("Keep it in your notes as a guess"), "told once: {}", run.told());
    assert!(run.told().contains("The page does not say so: it is a guess."), "{}", run.told());

    let asked = run.asked.lock().unwrap();
    let audit = asked.iter().find(|decision| decision.rule == "audit").unwrap();
    assert_eq!(audit.questions.keys().collect::<Vec<_>>(), ["cause", "conflated", "supported"]);
    let options = &audit.questions["cause"].options;
    assert_eq!(options.len(), 6, "{options:?}");
    assert_eq!((options["c1"].as_str(), options["c2"].as_str()), ("Trying a new code.", "The form is still there."));
    assert!(options.values().any(|text| text == GUESS) && options.values().any(|text| text == "Sent the form twice."), "{options:?}");
    assert!(audit.questions["cause"].instructions.contains(&format!("The page's own words about it: {NO_ACCOUNT:?}.")), "{}", audit.questions["cause"].instructions);
}

/// A model that keeps to what the page says is told nothing, and one with no page that refused it is not asked about a cause at all.
#[test]
fn a_cause_is_only_asked_about_while_a_refusal_stands_and_one_the_page_states_is_no_guess() {
    let seeing = r#"{"status":"working","observation":"The page says it cannot open an account.","message":"Looking.","actions":[{"kind":"wait","ms":100}]}"#;
    let mut run = Run::new(&[SEND, seeing], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT]), ("supported", &["0.95"]), ("cause", &["none"])]);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    run.sees(refused());
    assert!(run.told().contains("The page refused the click") && !run.told().contains("a guess. "), "{}", run.told());

    let mut run = Run::new(&[seeing], &[("supported", &["0.95"])]);
    run.sees(form("k7f2", &[]));
    run.sees(form("k7f2", &[]));
    let asked = run.asked.lock().unwrap();
    let audit = asked.iter().find(|decision| decision.rule == "audit").unwrap();
    assert_eq!(audit.questions.keys().collect::<Vec<_>>(), ["conflated", "supported"]);
}

/// A step that reports nothing of the page is still read for a cause, and for nothing else.
#[test]
fn a_step_with_no_report_is_read_for_a_cause_alone() {
    let message = r#"{"status":"working","message":"The code was wrong again.","actions":[{"kind":"wait","ms":100}]}"#;
    let mut run = Run::new(&[SEND, message], &[("outcome", &["answers"]), ("line", &[NO_ACCOUNT]), ("cause", &[GUESS])]);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    run.sees(refused());
    assert!(run.told().contains("Keep it in your notes as a guess"), "{}", run.told());
    assert!(!run.told().contains("could not find what you wrote there"), "nothing was reported: {}", run.told());
    let asked = run.asked.lock().unwrap();
    assert_eq!(asked.iter().find(|decision| decision.rule == "audit").unwrap().questions.keys().collect::<Vec<_>>(), ["cause"]);
}

/// The guess goes with the reason it was made about: once the page says something else, it is no longer held against the model.
#[test]
fn a_guess_goes_with_the_reason_it_was_about() {
    let refusal = |said: &str| Refusal { url: FORM.into(), click: "the click on \"Open account\"".into(), times: 1, same: 1, other: true, said: said.into(), ..Default::default() };
    let mut run = Run::new(&[SEND, SEND, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT, "Come back tomorrow."])]);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    run.agent.session(&run.id).unwrap().lock().unwrap().refusal = Some(Refusal { guess: Some(GUESS.into()), guess_told: true, ..refusal(NO_ACCOUNT) });
    run.sees(form("", &[("text", "Come back tomorrow.", "", &[])]));
    let now = run.refusal().unwrap();
    assert_eq!((now.times, now.same, now.guess, now.gone), (2, 1, None, vec![NO_ACCOUNT.to_string()]));
}

/// The sentences put to the decision model: the message and the report as they come, the notes from their end, with no mark of a list, each
/// once, and only the newest of long notes.
#[test]
fn the_newest_sentences_are_put_to_the_decision_model() {
    let refusal = Refusal { url: FORM.into(), said: NO_ACCOUNT.into(), ..Default::default() };
    assert!(CauseCheck::of(None, "The code was wrong.", "", "").is_none());
    assert!(CauseCheck::of(Some(&refusal), " ", "", "- 12\n").is_none(), "no words, nothing to ask");
    let memo: String = (1..=40).map(|n| format!("- Note number {n}. ")).collect::<Vec<_>>().join("\n");
    let question = CauseCheck::of(Some(&refusal), "Going on. Going on.", "", &memo).unwrap().question();
    assert_eq!(question.options.len(), 25, "24 and none");
    let texts: Vec<&str> = question.options.values().map(String::as_str).collect();
    assert!(texts.contains(&"Note number 40.") && !texts.contains(&"Note number 1."), "{texts:?}");
    assert_eq!(texts.iter().filter(|text| **text == "Going on.").count(), 1);
}
