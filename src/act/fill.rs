//! A `fill` taken together: the single actions one answer's list of controls was spread into (`action::Entry`,
//! `model::entries`), which the plan, the memory and what is told of it count as the one action the model wrote.

use std::collections::HashMap;

use crate::action::{Action, label_words};
use crate::observe::ActionResult;

/// The fill an action is an entry of, by its id.
fn of(action: &Action) -> Option<&str> {
    action.entry.as_ref().map(|entry| entry.of.as_str())
}

/// Whether this action is the last of its fill: the page is looked at there, since what follows was planned for a page
/// that holds what the fill says.
pub(crate) fn ends_at(actions: &[Action], at: usize) -> bool {
    let here = actions.get(at).and_then(of);
    here.is_some() && here != actions.get(at + 1).and_then(of)
}

/// How many actions of the model's these are: the entries of one fill are one.
pub(crate) fn count(actions: &[Action]) -> usize {
    (0..actions.len()).filter(|at| of(&actions[*at]).is_none() || ends_at(actions, *at)).count()
}

/// Where the first `most` actions of the model's end, a fill never in its middle.
pub(crate) fn end_of(actions: &[Action], most: usize) -> usize {
    (0..=actions.len()).rev().find(|end| count(&actions[..*end]) <= most).unwrap_or(0)
}

/// Takes out of a plan what does not go out while the action at `at` waits for the person: that action with all that comes
/// after it. The other entries of a fill stand for themselves, so of a fill it is the one entry, with what follows the fill.
pub(crate) fn hold_back(planned: &mut Vec<Action>, at: usize) -> Vec<Action> {
    if of(&planned[at]).is_none() {
        return planned.split_off(at);
    }
    let end = (at..planned.len()).find(|at| ends_at(planned, *at)).map_or(planned.len(), |last| last + 1);
    let mut held = planned.split_off(end);
    held.insert(0, planned.remove(at));
    held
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

/// The control of an entry, as the model is told it.
pub(crate) fn control_of(action: &Action) -> String {
    match &action.target {
        Some(target) => target.describe(),
        None if action.within.is_empty() => format!("{:?}", action.label),
        None => format!("{:?} in {:?}", action.label, action.within),
    }
}

/// The most controls of a fill that a line of the history names: what each was given stands in the table of what is filled in.
const NAMED: usize = 3;
/// The most controls that are told of together, for the same reason.
const TOLD_TOGETHER: usize = 12;

/// One short phrase for each action, a fill as the one it is, `phrase` saying what an action of its own did.
pub(crate) fn phrases(actions: &[Action], phrase: impl Fn(&Action) -> String) -> Vec<String> {
    let mut out = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for (at, action) in actions.iter().enumerate() {
        if of(action).is_none() {
            out.push(phrase(action));
            continue;
        }
        let name = action.target.as_ref().map_or(&action.label, |target| &target.name);
        names.push(format!("{:?}", crate::model::clip_text(name, 40)));
        if ends_at(actions, at) {
            out.push(format!("fill {}", some_of(&std::mem::take(&mut names), NAMED)));
        }
    }
    out
}

/// The first `most` of these, and how many more there are.
fn some_of(names: &[String], most: usize) -> String {
    let more = names.len().saturating_sub(most);
    let shown = names[..names.len() - more].join(", ");
    if more == 0 { shown } else { format!("{shown} and {more} more") }
}

/// The results as the model reads them: those of a fill's entries in one line, which says how many of its controls hold what they
/// were given, and tells of each that does not with why, and of each whose page shows its value another way. A result that is
/// one line already stays as it is.
pub(crate) fn told(results: &[ActionResult], by_id: &HashMap<String, Action>) -> Vec<ActionResult> {
    let mut out: Vec<ActionResult> = Vec::new();
    let mut at = 0;
    while at < results.len() {
        let entry = |result: &ActionResult| by_id.get(&result.id).and_then(of);
        let Some(id) = entry(&results[at]) else {
            out.push(results[at].clone());
            at += 1;
            continue;
        };
        let end = at + results[at..].iter().take_while(|result| entry(result) == Some(id)).count();
        out.push(together(id, &results[at..end], by_id));
        at = end;
    }
    out
}

/// The results of one fill's entries, as one.
fn together(id: &str, results: &[ActionResult], by_id: &HashMap<String, Action>) -> ActionResult {
    // Controls that are told of for the same reason are told together: a page the person took leaves every one of them.
    let grouped = |fits: &dyn Fn(&ActionResult) -> bool, why: &dyn Fn(&ActionResult) -> String| -> String {
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for result in results.iter().filter(|result| fits(result)) {
            let (why, name) = (why(result), by_id.get(&result.id).map(control_of).unwrap_or_default());
            match groups.iter_mut().find(|(same, _)| *same == why) {
                Some((_, names)) => names.push(name),
                None => groups.push((why, vec![name])),
            }
        }
        groups.iter().map(|(why, names)| format!("{}: {why}", some_of(names, TOLD_TOGETHER))).collect::<Vec<_>>().join("; ")
    };
    let hold = results.iter().filter(|result| result.ok).count();
    let otherwise = grouped(&|result| result.ok && !result.proved, &|result| result.detail.clone());
    let mut told = ActionResult {
        id: id.to_string(),
        ok: hold == results.len(),
        proved: results.iter().all(|result| result.proved),
        skipped: results.iter().all(|result| result.skipped),
        ms: results.iter().map(|result| result.ms).sum(),
        ..Default::default()
    };
    if told.ok {
        let holds = if hold == 1 { "holds" } else { "hold" };
        told.detail = format!("filled in: {} {holds} what you gave", crate::prompt::count(hold, "control"));
    } else {
        let failed = grouped(&|result| !result.ok, &|result| result.error.clone());
        told.error = format!("{hold} of {} controls hold what you gave, and these do not: {failed}", results.len());
    }
    if !otherwise.is_empty() {
        let and = if told.detail.is_empty() { "" } else { "; " };
        told.detail.push_str(&format!("{and}{otherwise}"));
    }
    told
}

#[cfg(test)]
mod tests;
