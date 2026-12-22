//! What the model is told of a click the page refused: the page's own sentence, what the page says of the answers, and what no
//! sentence of it says.

use super::asked::listed;
use super::{PageWords, Refusal, quoted};
use crate::action::Action;
use crate::ask::clip;

/// The most characters of a sentence of the page, or of the model's own, in a note.
const MAX_QUOTE_CHARS: usize = 300;
/// The most lines of the page a note lists beside that sentence: the model has the whole page in front of it.
const MAX_TOLD: usize = 6;

/// The click as it is told: by the words on its control, when it has any.
pub(super) fn the_click(click: &Action) -> String {
    let named = click.target.as_ref().map(|target| target.name.trim()).unwrap_or_default();
    match [click.label.trim(), named].into_iter().find(|name| !name.is_empty()) {
        Some(name) => format!("the click on {:?}", clip(name, MAX_QUOTE_CHARS)),
        None => "the click that sends the page".to_string(),
    }
}

pub(super) fn quote(sentence: &str) -> String {
    format!("{:?}", clip(sentence, MAX_QUOTE_CHARS))
}

/// The page did not finish with the click in all the time it was waited for.
pub(super) fn still_working(click: &str) -> String {
    format!("The page is still at work on {click}, though it was waited for. Do not make that click again and change no answer: wait, and look again.")
}

/// The note at the look a refusal is told.
pub(super) fn refused(refusal: &Refusal, now: &PageWords, fresh: &[String], empty: &[String], fills: bool) -> String {
    let mut note = format!("The page did not accept {}{}. ", refusal.click, in_a_row(refusal.times));
    note.push_str(&if refusal.said.is_empty() { "It still shows the form. ".to_string() } else { format!("It says: {}. ", quote(&refusal.said)) });
    let others: Vec<String> = fresh.iter().filter(|line| **line != refusal.said).cloned().collect();
    if !others.is_empty() {
        note.push_str(&format!("Also new on it since that click: {}. ", listed(&others, MAX_TOLD)));
    }
    if !refusal.gone.is_empty() {
        note.push_str(&format!("What it said when it refused before is gone from it: {}. So it no longer finds that wrong. ", listed(&refusal.gone, MAX_TOLD)));
    }
    note.push_str(&if refusal.other { for_another_reason(refusal) } else { for_an_answer(refusal, now, empty, fills) });
    note
}

fn for_an_answer(refusal: &Refusal, now: &PageWords, empty: &[String], fills: bool) -> String {
    let mut text = String::new();
    if !now.marked.is_empty() {
        text.push_str(&format!("It marks these fields as wrong: {}. ", listed(&now.marked, MAX_TOLD)));
    }
    if !empty.is_empty() {
        text.push_str(&format!("You read these fields as empty: {}. ", quoted(empty)));
    }
    if refusal.times > 1 {
        text.push_str("Work out what is wrong with the answer it names before you set it again: the same value is refused the same way. ");
    }
    text.push_str("Go by its words for which answers are missing or wrong, and take no other answer for the cause. An answer that looks chosen on the screen may not be registered by the page. ");
    text.push_str(if fills {
        "Set each field it names again with one fill, which enters each anew also where it shows the answer already. "
    } else {
        "Set each field it names again: for a choice, open its list and click the option you want; for a box, click it, clear it and enter the value again. "
    });
    text.push_str("A message that is not new, beside a field that already shows the right answer, may be left from the last send: do not change that field, it clears when the page is sent again. Plan only those fields on this look");
    text.push_str(if fills { ", and after the fill the click that sends the page." } else { ". The click that sends the page is held until your next look, when you have seen the fields set." });
    text
}

fn for_another_reason(refusal: &Refusal) -> String {
    let mut text = "It names no answer as missing or wrong, so enter no answer again because of it; a field it emptied for another try (a code, a password) is no sign that its answer was wrong. Its words are all it says of the reason: anything else you think of is a guess, to be checked before you act on it. ".to_string();
    if refusal.same > 1 {
        text.push_str("What was done between the two did not change its answer, so do not send it again as it is. Unless something on the page gives you another cause that you can put right, end now: ");
    } else {
        text.push_str("When its words ask for something (to wait, to try again, another way), do that once. Else check the one other cause you find most likely, when there is one you can check here. If the page then answers the same, end: ");
    }
    text.push_str("report \"need_person\" with reason \"account_rejected\" when it is about an account or a sign-in, else \"stuck\" with reason \"unavailable\", with the page's sentence in \"problem\" and what the person can do themselves in \"action\".");
    text
}

/// The line that comes with every look while the page stands by a refusal: for one with a reason that is no answer of the
/// person's, and for a cause the model gave that the page does not state. It is shown now and kept in no history.
pub(super) fn standing(refusal: &Refusal) -> String {
    if !refusal.other && refusal.guess.is_none() {
        return String::new();
    }
    let mut line = format!("The page refused {}{}", refusal.click, in_a_row(refusal.times));
    line.push_str(&if refusal.said.is_empty() { ". ".to_string() } else { format!(", and still says: {}. ", quote(&refusal.said)) });
    if refusal.other {
        line.push_str("It names no answer as wrong. ");
    }
    if let Some(guess) = &refusal.guess {
        line.push_str(&format!("You gave this as the cause: {}. The page does not say so: it is a guess. ", quote(guess)));
    }
    format!("{}\n", line.trim_end())
}

/// The cause the model gave, told as the guess it is.
pub(super) fn a_guess(refusal: &Refusal, guess: &str) -> String {
    let said = if refusal.said.is_empty() { "it gives no reason in words".to_string() } else { format!("its words are {}", quote(&refusal.said)) };
    format!(
        "You gave this as the cause why the page did not accept {}: {}. No sentence of the page says so: {said}. Keep it in your notes as a guess, and find something on the page that bears it out before you act on it.",
        refusal.click,
        quote(guess)
    )
}

/// Why a stop at the first refusal goes back once.
pub(super) fn check_one_cause(refusal: &Refusal) -> String {
    let said = if refusal.said.is_empty() { String::new() } else { format!(", {}", quote(&refusal.said)) };
    format!(
        "You asked to stop because the page did not accept {}. Before you end, do once what its words ask{said}, or check the one other cause you find most likely, when there is one you can check without the person. If the page answers the same, report the stop again, with its sentence in \"problem\" and what the person can do themselves in \"action\".",
        refusal.click
    )
}

fn in_a_row(times: u32) -> String {
    if times > 1 { format!(" {times} times in a row") } else { String::new() }
}
