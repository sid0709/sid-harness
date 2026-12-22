//! A `fill` taken together: the single actions one answer's list of controls was spread into (`action::Entry`,
//! `model::entries`), which the plan and what is told of it count as the one action the model wrote.

use crate::action::{Action, label_words};

/// Whether this action is the last of its fill: the page is looked at there, since what follows was planned for a page
/// that holds what the fill says.
pub(crate) fn ends_at(actions: &[Action], at: usize) -> bool {
    let of = |at: usize| actions.get(at).and_then(|action| action.entry.as_ref()).map(|entry| entry.of.as_str());
    of(at).is_some() && of(at) != of(at + 1)
}

/// How many actions of the model's these are: the entries of one fill are one.
pub(crate) fn count<'a>(actions: impl IntoIterator<Item = &'a Action>) -> usize {
    let mut before: Option<&str> = None;
    let mut count = 0;
    for action in actions {
        let of = action.entry.as_ref().map(|entry| entry.of.as_str());
        if of.is_none() || of != before {
            count += 1;
        }
        before = of;
    }
    count
}

/// Which of its two states a box is asked for: a yes or a no, however it was written, or the box's own name, which picks it.
pub(crate) fn on_of(written: &str, name: &str) -> Option<bool> {
    let words = label_words(written);
    if !words.is_empty() && words == label_words(name) {
        return Some(true);
    }
    match words.as_str() {
        "true" | "on" | "yes" | "checked" | "selected" | "1" => Some(true),
        "false" | "off" | "no" | "unchecked" | "0" => Some(false),
        _ => None,
    }
}
