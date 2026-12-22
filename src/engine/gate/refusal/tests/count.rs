//! What is counted and told over several refusals, on one address and on more.

use super::*;

const LATER: &str = "Come back tomorrow.";
const SENT_TO: &str = "https://example.test/join/check";
const BACK: &str = r#"{"status":"working","message":"Going back.","actions":[{"kind":"click","target":2,"label":"Back"}]}"#;

fn says(lines: &[&str]) -> PageMap {
    let lines: Vec<Line> = lines.iter().map(|line| ("text", *line, "", [].as_slice())).collect();
    form("", &lines)
}

/// A page with a way back to the form, and what it says beside that.
fn beside(line: &str) -> PageMap {
    map(&[("heading", "Help", "", &[]), ("link", "Back", "", &[]), ("text", line, "", &[])])
}

/// Every reason the page gave before and no longer shows is told as gone; one that shows again, or that shows still, is not.
#[test]
fn every_reason_that_is_gone_is_told_and_one_that_shows_is_not() {
    let mut run = Run::new(&[SEND, SEND, SEND, SEND, WAIT], &[("outcome", &["other"]), ("line", &[CODE_WRONG, NO_ACCOUNT, LATER, CODE_WRONG])]);
    run.sees(form("k7f2", &[]));
    run.sees(says(&[CODE_WRONG]));
    run.sees(says(&[NO_ACCOUNT]));
    run.sees(says(&[LATER]));
    assert_eq!(run.refusal().unwrap().gone, [CODE_WRONG, NO_ACCOUNT]);
    assert!(run.thought().contains(&format!("What it said when it refused before is gone from it: {CODE_WRONG:?}; {NO_ACCOUNT:?}.")), "{}", run.thought());
    run.sees(says(&[CODE_WRONG, LATER]));
    let refusal = run.refusal().unwrap();
    assert_eq!((refusal.times, refusal.same, refusal.gone), (4, 1, vec![NO_ACCOUNT.to_string()]));
}

/// The same words are another reason when the page names an answer with them now and did not before.
#[test]
fn the_same_words_about_an_answer_are_another_reason() {
    let mut run = Run::new(&[SEND, SEND, WAIT], &[("outcome", &["other", "answers"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(says(&[NO_ACCOUNT]));
    run.sees(says(&[NO_ACCOUNT]));
    let refusal = run.refusal().unwrap();
    assert_eq!((refusal.times, refusal.same, refusal.other), (2, 1, false));
}

/// Another page ends the count, and the refusal is not told there: the same form refused later is refused for the first time again.
#[test]
fn another_page_ends_the_count() {
    let mut run = Run::new(&[SEND, SEND, BACK, SEND, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(says(&[NO_ACCOUNT]));
    run.sees_at("https://example.test/help", beside("How to join"));
    assert!(run.refusal().is_none() && !run.told().contains("The page refused"), "{}", run.told());
    run.sees(form("k7f2", &[]));
    run.sees(says(&[NO_ACCOUNT]));
    assert_eq!(run.refusal().unwrap().times, 1);
}

/// A page the run went to by itself does not stand by the refusal of the one before, though it shows the same words.
#[test]
fn a_refusal_stands_on_its_own_page_alone() {
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(says(&[NO_ACCOUNT]));
    run.sees_at("https://example.test/help", beside(NO_ACCOUNT));
    assert!(!run.told().contains("The page refused"), "{}", run.told());
    run.sees_at(&format!("{FORM}#top"), says(&[NO_ACCOUNT]));
    assert!(run.told().contains("The page refused"), "the same page at another place of it: {}", run.told());
}

/// A form drawn again where it was sent to goes on with the count, from whichever of the two addresses it is sent the next time.
#[test]
fn the_count_goes_on_when_the_form_is_drawn_again_at_another_address() {
    let mut run = Run::new(&[SEND, SEND, WAIT, SEND, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(says(&[NO_ACCOUNT]));
    run.sees_at(SENT_TO, says(&[NO_ACCOUNT]));
    let refusal = run.refusal().unwrap();
    assert_eq!((refusal.url.as_str(), refusal.times), (SENT_TO, 2));
    // The run goes back to the form by its address, and the form is sent and drawn again there.
    run.sees(form("k7f2", &[]));
    run.sees_at(SENT_TO, says(&[NO_ACCOUNT]));
    assert_eq!(run.refusal().unwrap().times, 3);
}

/// A click the page keeps silent about does not stop the refusal before it from being followed: the thinking comes on at its third look.
#[test]
fn a_refusal_is_followed_beside_a_click_that_is_not_answered() {
    let mut run = Run::new(&[SEND, SEND, WAIT], &[("outcome", &["other", "silent"]), ("line", &[NO_ACCOUNT, "none"])]);
    run.sees(form("k7f2", &[]));
    run.sees(says(&[NO_ACCOUNT]));
    run.sees(says(&[NO_ACCOUNT]));
    run.sees(says(&[NO_ACCOUNT]));
    assert_eq!((run.judged().len(), run.thought.lock().unwrap().len()), (2, 0));
    run.sees(says(&[NO_ACCOUNT]));
    assert_eq!(run.thought.lock().unwrap().len(), 1);
}
