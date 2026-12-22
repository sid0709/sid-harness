//! The words a page shows beside its controls at one look, so that what came with a click and what went away with it are told
//! apart from what the page said before it. Lines are only compared whole, to find those; what they mean is the decision
//! model's to say.

use std::collections::HashSet;

use crate::page::{PageMap, PageNode, squeeze};

/// A box of the page a person may click that has words of its own: a control to the map, and often where a message lies.
const CLICKABLE: &str = "clickable";
/// The roles a page gives a message it wants read at once.
const LOUD: [&str; 3] = ["alert", "alertdialog", "status"];
/// The roles that take an answer.
const FIELDS: [&str; 9] = ["textbox", "searchbox", "combobox", "listbox", "checkbox", "radio", "switch", "slider", "spinbutton"];
/// The state of a field the page itself marks as wrong.
const INVALID: &str = "invalid";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageWords {
    /// Each line once, in the order of the page.
    pub lines: Vec<String>,
    /// The lines the page puts forward as messages.
    pub loud: Vec<String>,
    /// The fields the page marks as wrong.
    pub marked: Vec<String>,
    fields: Vec<String>,
    presses: HashSet<String>,
}

impl PageWords {
    /// The words of a page; none for a look without a map (image mode).
    pub fn of(page: Option<&PageMap>) -> Self {
        let mut words = PageWords::default();
        let mut seen = HashSet::new();
        for node in page.iter().flat_map(|page| &page.nodes) {
            let name = squeeze(&node.name);
            if FIELDS.contains(&node.role.as_str()) {
                if node.states.iter().any(|state| state == INVALID) {
                    keep(&mut words.marked, if name.is_empty() { node.role.clone() } else { name });
                }
                keep(&mut words.fields, control(node));
                continue;
            }
            if node.is_control() {
                words.presses.insert(control(node));
            }
            if name.is_empty() || (node.is_control() && node.role != CLICKABLE) {
                continue;
            }
            if LOUD.contains(&node.role.as_str()) {
                keep(&mut words.loud, name.clone());
            }
            if seen.insert(name.clone()) {
                words.lines.push(name);
            }
        }
        words
    }

    /// The lines this look shows and `before` did not.
    pub fn new_since(&self, before: &PageWords) -> Vec<String> {
        without(&self.lines, &before.lines)
    }

    /// The lines `before` showed and this look does not.
    pub fn gone_since(&self, before: &PageWords) -> Vec<String> {
        without(&before.lines, &self.lines)
    }

    /// The line this look shows for `line`, whose numbers may have moved on since ("try again in 58 seconds").
    pub fn still(&self, line: &str) -> Option<&String> {
        self.lines.iter().find(|shown| *shown == line).or_else(|| self.lines.iter().find(|shown| alike(shown, line)))
    }

    /// Whether this page shows the form `before` did, at whatever address: the control that was pressed is there, and at least
    /// half of the fields. A site often answers a form by drawing it again where the form was sent to.
    pub fn same_form(&self, before: &PageWords, pressed: &str) -> bool {
        let kept = before.fields.iter().filter(|field| self.fields.contains(field)).count();
        self.presses.contains(pressed) && kept > 0 && kept * 2 >= before.fields.len()
    }
}

/// What tells a control from the others of its page across two looks, which number it differently.
pub(super) fn identity(role: &str, name: &str) -> String {
    format!("{role} {:?}", squeeze(name))
}

fn control(node: &PageNode) -> String {
    identity(&node.role, &node.name)
}

fn keep(into: &mut Vec<String>, line: String) {
    if !into.contains(&line) {
        into.push(line);
    }
}

fn without(lines: &[String], others: &[String]) -> Vec<String> {
    let others: HashSet<&String> = others.iter().collect();
    lines.iter().filter(|line| !others.contains(line)).cloned().collect()
}

/// Whether two lines are the same but for their numbers.
pub(super) fn alike(one: &str, other: &str) -> bool {
    let words = |line: &str| line.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
    one == other || (words(one) == words(other) && one.chars().any(char::is_alphabetic))
}
