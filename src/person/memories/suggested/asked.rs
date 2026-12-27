//! Whether the person asked for what the writer would change: whoever says "remember that …" has said yes already.

use std::collections::BTreeMap;

use super::{Op, Waiting};
use crate::memories::writer::{Said, spoken};
use crate::ports::{Decider, Decision, Part, Question};

/// How sure the decision model must be that the person asked for it. Wrong the one way, something is kept without a yes,
/// with a line that says so and Undo; wrong the other way, they are asked once more than they need to be.
const ASKED_AT: f64 = 0.8;

/// Which of the changes `found` the person asked for in what was `said`, all judged in one call. None of them when the
/// decision model cannot be asked: they are then suggested.
pub(super) fn asked_for(decider: &dyn Decider, said: &[Said], found: &[Waiting]) -> Vec<bool> {
    let state = vec![Part::Text(format!("What was said while a helper worked on a task for a person in their browser, in order:\n{}", spoken(said)))];
    let questions = found.iter().enumerate().map(|(at, change)| (key(at), Question::yes_no(question(change)))).collect::<BTreeMap<_, _>>();
    let Ok(verdicts) = decider.decide(Decision { state, questions, rule: "remember" }) else {
        return vec![false; found.len()];
    };
    (0..found.len()).map(|at| verdicts.yes(&key(at)).is_some_and(|sure| sure >= ASKED_AT)).collect()
}

fn key(at: usize) -> String {
    format!("asked{}", at + 1)
}

fn question(change: &Waiting) -> String {
    let (text, old) = (&change.suggestion.text, &change.old);
    let asked = match change.suggestion.op {
        Op::Add => format!("Did the person ask the helper, in whatever words, to remember this for later tasks: {text:?}?"),
        Op::Update => format!("Did the person ask the helper, in whatever words, to remember for later tasks {text:?}, or to change what it remembers from {old:?} to that?"),
        Op::Remove => format!("Did the person ask the helper, in whatever words, to forget this: {text:?}?"),
    };
    format!("{asked} Only a request to remember, change or forget it counts. Something they said on the way, gave as an answer, or wanted done in this task does not, however useful it would be later.")
}
