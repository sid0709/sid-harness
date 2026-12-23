//! What of a page counts as its words, and how two looks of it are told apart.

use super::*;

#[test]
fn what_is_new_and_what_is_gone_are_whole_lines_beside_the_controls() {
    let before = PageWords::of(Some(&form("k7f2", &[("text", "Two tries are left.", "", &[]), ("link", "Help", "", &[]), ("text", "  Two   lines ", "", &[])])));
    let now = PageWords::of(Some(&form("", &[("text", "One try is left.", "", &[]), ("link", "More help", "", &[]), ("clickable", "The code has run out.", "", &[]), ("text", "Two lines", "", &[]), ("text", "One try is left.", "", &[]), ("text", "", "", &[])])));
    assert_eq!(now.new_since(&before), ["One try is left.", "The code has run out."]);
    assert_eq!(now.gone_since(&before), ["Two tries are left."]);
    assert!(PageWords::of(None).lines.is_empty());
}

#[test]
fn a_message_the_page_puts_forward_and_a_field_it_marks_as_wrong_are_known_by_their_role_and_state() {
    let words = PageWords::of(Some(&map(&[("alert", "Not right.", "", &[]), ("status", "Saved.", "", &[]), ("alertdialog", "Stop.", "", &[]), ("text", "Plain.", "", &[]), ("textbox", "Code", "", &["required", "invalid"]), ("combobox", "", "", &["invalid"]), ("textbox", "Email", "", &["required"])])));
    assert_eq!(words.loud, ["Not right.", "Saved.", "Stop."]);
    assert_eq!(words.marked, ["Code", "combobox"]);
    assert_eq!(words.lines, ["Not right.", "Saved.", "Stop.", "Plain."]);
}

#[test]
fn a_line_still_shows_when_only_its_numbers_moved() {
    let words = PageWords::of(Some(&map(&[("text", "Try again in 45 seconds.", "", &[]), ("text", "Try again in 58 seconds.", "", &[]), ("text", "12:30", "", &[])])));
    assert_eq!(words.still("Try again in 58 seconds.").map(String::as_str), Some("Try again in 58 seconds."), "the line itself comes first");
    assert_eq!(words.still("Try again in 7 seconds.").map(String::as_str), Some("Try again in 45 seconds."));
    assert_eq!(words.still("Try again later."), None);
    assert_eq!(words.still("11:15"), None, "a line of numbers alone is another one");
}

/// The same form has the control that was pressed and at least half of its fields: a page with one of the two is another page.
#[test]
fn the_same_form_is_known_by_its_button_and_its_fields() {
    let before = PageWords::of(Some(&form("k7f2", &[])));
    let send = super::super::words::identity("button", "Open account");
    let same = |lines: &[Line]| PageWords::of(Some(&map(lines))).same_form(&before, &send);
    let (code, button): (Line, Line) = (("textbox", "Code", "", &[]), ("button", "Open account", "", &[]));
    assert!(same(&[code, button]));
    assert!(!same(&[code, ("button", "Go on", "", &[])]));
    assert!(!same(&[("textbox", "Street", "", &[]), button]));
    let long = PageWords::of(Some(&map(&[code, button, ("textbox", "Name", "", &[]), ("textbox", "Street", "", &[])])));
    assert!(!PageWords::of(Some(&map(&[code, button]))).same_form(&long, &send), "one field of three");
    let bare = PageWords::of(Some(&map(&[button])));
    assert!(!bare.same_form(&bare, &send), "a button alone is no form");
}

/// Between a refusal for an answer and one for another reason, the likelier is taken only when it is likely alone: else it is one for an
/// answer, which the run looks for as before.
#[test]
fn an_outcome_is_read_from_how_likely_each_is() {
    use super::super::asked::{self, Outcome};
    use crate::ports::{Answer, Verdicts};
    let outcome = |given: &[(&str, f64)]| {
        let answer = Answer { choice: given.first().map(|(option, _)| option.to_string()), probabilities: given.iter().map(|(option, p)| (option.to_string(), *p)).collect(), ..Default::default() };
        asked::read(&Verdicts { answers: [("outcome".to_string(), answer)].into(), ..Default::default() }, &[]).map(|(outcome, _)| outcome)
    };
    assert_eq!(outcome(&[("working", 0.6), ("other", 0.4)]), Some(Outcome::Working));
    assert_eq!(outcome(&[("accepted", 0.55), ("answers", 0.45)]), Some(Outcome::Accepted));
    assert_eq!(outcome(&[("other", 0.5), ("answers", 0.5)]), Some(Outcome::Other));
    assert_eq!(outcome(&[("other", 0.4), ("answers", 0.35), ("silent", 0.25)]), Some(Outcome::Answers));
    assert_eq!(outcome(&[("silent", 0.4), ("accepted", 0.3), ("other", 0.3)]), Some(Outcome::Silent));
    assert_eq!(asked::read(&Verdicts::default(), &[]), None);
}

/// The line that says so is the likeliest one, when it is likelier that one of them does than that none does.
#[test]
fn the_line_is_the_likeliest_when_one_of_them_likely_says_so() {
    use super::super::asked::{self, Outcome};
    use crate::ports::{Answer, Verdicts};
    let lines = ["An error came up.".to_string(), NO_ACCOUNT.to_string()];
    let read = |outcome: &str, given: &[(&str, f64)]| {
        let answer = |given: &[(&str, f64)]| Answer { probabilities: given.iter().map(|(option, p)| (option.to_string(), *p)).collect(), ..Default::default() };
        let answers = [("outcome".to_string(), answer(&[(outcome, 0.9)])), ("line".to_string(), answer(given))].into();
        asked::read(&Verdicts { answers, ..Default::default() }, &lines)
    };
    assert_eq!(read("other", &[("l1", 0.25), ("l2", 0.35), ("none", 0.4)]), Some((Outcome::Other, NO_ACCOUNT.to_string())));
    assert_eq!(read("other", &[("l1", 0.2), ("l2", 0.25), ("none", 0.55)]), Some((Outcome::Other, String::new())));
    assert_eq!(read("accepted", &[("l2", 0.9)]), Some((Outcome::Accepted, String::new())), "a line is quoted for a refusal alone");
}
