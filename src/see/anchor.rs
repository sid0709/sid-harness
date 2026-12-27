//! Finding again, on the map of a look, the controls a plan names.
//!
//! A plan is made from one map and may run over several: a page that is redrawn, a section that is
//! added, a list that opens all change what the numbers of a map stand for, and a plan that went
//! on by the numbers it was made with clicked "Add Another" for "Role Description" and then could
//! not find a control that a redraw had replaced. So a plan does not hold numbers: it holds what a
//! control is (its role, name, the labelled part of the page it sits in, its place among its
//! twins), and each batch is bound to the map of the look it is about to run on. A control found
//! once is that control; one not found, or one that is now several, is the model's to look at, with
//! the reason, and nothing is sent in its place.
//!
//! A click can also name its control by the model's words alone (`Action::deferred`): the option
//! of a list the click before it opens is in no map yet. It is bound the same way, to the one
//! control of the look it runs on that has that name.


use crate::action::{self, Action, Kind, Point, Target};
use crate::check::{Check, Node, Test};
use crate::observe::Viewport;
use crate::page::{Identity, PageMap, PageNode};

/// What a control that a plan names is on a map.
enum Found {
    /// The node with the number it had is the same control.
    Same,
    /// The control is this node (by its index in the map).
    At(usize),
    /// No node is it.
    Gone,
    /// This many nodes are it, and nothing says which.
    Many(usize),
}

/// The target a node of the map is named by: its number, what it is, and what tells it from its
/// twins when it has any (`Identity`).
pub fn target_of(node: &PageNode, identity: &Identity) -> Target {
    let (section, nth) = identity.placed();
    Target { id: node.id, role: node.role.clone(), name: node.name.clone(), frame: node.frame, section, nth, href: node.href.clone() }
}

/// The centre of a node in the pixels of the screenshot, whatever the page is scrolled to.
pub fn centre_of(node: &PageNode, viewport: &Viewport) -> Point {
    Point { x: node.x + node.w / 2.0 - viewport.scroll_x, y: node.y + node.h / 2.0 - viewport.scroll_y }
}

/// The kind of reason an action could not be bound: told apart by this and the thing it was about (`Unbound::subject`), never by the words
/// of `Unbound::why`, when the same refusal comes plan after plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnboundCode {
    /// A control named by words, behind actions that may bring it.
    AfterEarlier,
    /// A control named by words that the map has no one control of.
    NotFound,
    /// A control the page no longer has.
    Gone,
    /// A control now one of several alike.
    Alike,
    /// A look with no map to find the control on.
    NoMap,
}

/// Why an action of a batch could not be bound to a map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unbound {
    /// The index of the action in the batch; the actions before it are bound and fit to go.
    pub at: usize,
    pub why: String,
    pub code: UnboundCode,
    /// The control it was about, as the plan named it.
    pub subject: String,
    /// The action names its control by the model's words and the map has no one control of that
    /// name yet: what comes before it may bring it (a list the click before opens).
    pub waits: bool,
}

/// Binds the actions of a batch to `page`: the ones that name a control by what the model called
/// it, and the ones whose number may no longer be the control's. Stops at the first that cannot be.
pub fn bind(actions: &mut [Action], page: &PageMap, viewport: &Viewport) -> Result<(), Unbound> {
    bind_on(actions, page, viewport, false)
}

/// The same for a plan on the very map it was made from: its numbers are exact, so a control with twins
/// that nothing tells apart is the one the number names, not a reason to refuse (`bind` is for a map that may
/// have been rebuilt since, where a number can mean another twin).
pub fn bind_exact(actions: &mut [Action], page: &PageMap, viewport: &Viewport) -> Result<(), Unbound> {
    bind_on(actions, page, viewport, true)
}

fn bind_on(actions: &mut [Action], page: &PageMap, viewport: &Viewport, exact: bool) -> Result<(), Unbound> {
    let identities = page.identities();
    for (at, action) in actions.iter_mut().enumerate() {
        // The browser finds the control of a fill's entry when its turn comes, on the page as the entries before it left it, and
        // says of each that it cannot find: here it is pointed at where its control is now, and refuses nothing.
        if action.entry.is_some() {
            if let Some(target) = &action.target
                && let Found::At(found) = refind(page, &identities, target, exact)
            {
                aim(action, &page.nodes[found], &identities[found], viewport);
            }
            continue;
        }
        if action.deferred {
            // A click named by words is bound on the look right before it runs, never ahead of the
            // actions before it in the batch: what they do may bring the control (a list the click
            // before opens), and a control of the same name that is there already is another one.
            //
            // Said to be in a part of the page ("Job Title" in "Work Experience 2"), it is another matter:
            // a control that is in that part now is the one meant, and one that is not there yet is waited
            // for. That is how the next entry of a repeated part is planned in the same answer that adds it.
            if at > 0 && action.within.trim().is_empty() {
                return Err(Unbound { at, why: format!("{:?} is found on the look after the actions before it", action.label), code: UnboundCode::AfterEarlier, subject: action.label.clone(), waits: true });
            }
            let exact = action.commit != crate::action::Commit::None;
            // Not there yet: what comes before it may bring it, and the batch goes on from there.
            let found = find_by_label(page, &action.label, exact, &action.within).map_err(|why| Unbound { at, why, code: UnboundCode::NotFound, subject: action.label.clone(), waits: true })?;
            aim(action, &page.nodes[found], &identities[found], viewport);
            action.deferred = false;
            continue;
        }
        let Some(target) = &action.target else { continue };
        match refind(page, &identities, target, exact) {
            Found::Same => {}
            Found::At(found) => aim(action, &page.nodes[found], &identities[found], viewport),
            Found::Gone => return Err(Unbound { at, why: format!("{} is no longer on the page", target.describe()), code: UnboundCode::Gone, subject: target.identity(), waits: false }),
            Found::Many(count) => return Err(Unbound { at, why: format!("{} is now one of {count} controls alike, and nothing says which", target.describe()), code: UnboundCode::Alike, subject: target.identity(), waits: false }),
        }
    }
    Ok(())
}

/// The roles of the controls a click flips between two states. A radio is not one: a click sets it and never clears it,
/// so a click on one the map shows set does no harm, and one the map shows set wrongly is the click that sets it. A
/// recorded run lost such a click: the page's own radio still said set after its filters were cleared, while the
/// picture, and the address, showed another option chosen.
const TOGGLES: &[&str] = &["checkbox", "switch", "menuitemcheckbox"];

/// Drops the clicks on a box that is already as the plan expected it to end: a click flips a box, so
/// it would leave it the other way. A model that reads a state wrong clicks "to make sure" a box is
/// clear and ticks it (a recorded run ticked "I currently work here" on two jobs that were clear, and
/// each tick removed the end date of the job). The state the plan expects is what its own check on the
/// click says (`[checkbox "…"] unchecked`), the state now is the map's. Said, one line each, for the model.
pub fn drop_flips(actions: &mut Vec<Action>, page: &PageMap) -> Vec<String> {
    let mut dropped = Vec::new();
    actions.retain(|action| {
        let (Some(target), Kind::Click { .. }) = (&action.target, &action.kind) else { return true };
        // An entry of a fill sets a box to a state, and leaves one that has it.
        if action.entry.is_some() || !TOGGLES.contains(&target.role.as_str()) {
            return true;
        }
        // The check names the box the click is on: another is not this one's word.
        let Some(Check { node: Some(Node::Ref(named)), test: Test::Checked(wanted) }) = Check::parse(&action.check) else { return true };
        if named.role != target.role || !named.name.trim().eq_ignore_ascii_case(target.name.trim()) || named.section != target.section {
            return true;
        }
        let Some(node) = page.nodes.iter().find(|node| node.id == target.id) else { return true };
        if node.states.iter().any(|state| state == "checked") != wanted {
            return true;
        }
        let (state, flip) = if wanted { ("checked", "clear it") } else { ("clear", "tick it") };
        dropped.push(format!("{} ({}) not sent: it is already {state}, as you expected it to be, and a click would {flip}", action.id, crate::memory::describe(action)));
        false
    });
    dropped
}

/// What each of these numbers names on `page`, by what it is (`target_of`); nothing when one is not a node
/// of the page. For a plan to be found again on another map (`plans.rs`).
pub fn targets_of(page: &PageMap, ids: &std::collections::BTreeSet<u32>) -> Option<std::collections::BTreeMap<u32, Target>> {
    let identities = page.identities();
    let mut out = std::collections::BTreeMap::new();
    for id in ids {
        let at = page.nodes.iter().position(|node| node.id == *id)?;
        out.insert(*id, target_of(&page.nodes[at], &identities[at]));
    }
    Some(out)
}

/// The number each of these targets has on `page`, when every one is exactly one control of it: a control that is
/// gone, or one of several alike that nothing tells apart, leaves none.
pub fn find_nodes(page: &PageMap, targets: &std::collections::BTreeMap<u32, Target>) -> Option<std::collections::BTreeMap<u32, u32>> {
    let identities = page.identities();
    let mut out = std::collections::BTreeMap::new();
    for (old, target) in targets {
        let number = match refind(page, &identities, target, false) {
            Found::Same => target.id,
            Found::At(at) => page.nodes[at].id,
            Found::Gone | Found::Many(_) => return None,
        };
        out.insert(*old, number);
    }
    Some(out)
}

/// Points the action at the node.
fn aim(action: &mut Action, node: &PageNode, identity: &Identity, viewport: &Viewport) {
    action.target = Some(target_of(node, identity));
    action.kind.set_point(centre_of(node, viewport));
}

/// The control a target names, on `page`. A target that was told apart from twins when it was made
/// (it has a section or a place) is looked for in that section, and an empty section there means no
/// section at all; one that had no twins is any control of its role and name, and is found only
/// while there is one.
fn refind(page: &PageMap, identities: &[Identity], target: &Target, exact: bool) -> Found {
    let placed = !target.section.is_empty() || target.nth > 0;
    let matches = |at: usize| -> bool {
        let node = &page.nodes[at];
        node.role == target.role && node.name.trim().eq_ignore_ascii_case(target.name.trim()) && (!placed || identities[at].section == target.section)
    };
    let candidates: Vec<usize> = (0..page.nodes.len()).filter(|at| matches(*at)).collect();
    // The node that has the number is the control when it is what the plan says it was, in the
    // place it said: most batches run on the map they were made from. A control that had no twins
    // is not told from one that has since come by its number: with twins now, nothing says which.
    if let Some(at) = page.nodes.iter().position(|node| node.id == target.id)
        && matches(at)
        && (target.nth == 0 || identities[at].nth == target.nth)
        && (placed || candidates.len() == 1 || exact)
    {
        return Found::Same;
    }
    match (target.nth, candidates.len()) {
        (_, 0) => Found::Gone,
        (0, 1) => Found::At(candidates[0]),
        (0, count) => Found::Many(count),
        (nth, _) => candidates.get(nth as usize - 1).copied().map_or(Found::Gone, Found::At),
    }
}

/// The items of a list: what the model may name by a beginning of their words, since a list's options are
/// written out ("Mobile" for "Mobile phone"); any other control is named whole.
const LIST_ITEM_ROLES: &[&str] = &["option", "menuitem", "menuitemradio", "menuitemcheckbox", "treeitem", "listitem", crate::page::SEEN];

/// The one control of the page that the model's words name: the control whose name is the words
/// (case and punctuation aside). Failing that, and only for the items of a list, the one whose name
/// begins with them. Not for a click that commits (`exact_only`): a control that merely begins with
/// the words ("Delete" for "Delete account") is another control. Several that fit are told, each with
/// the part of the page it is in.
///
/// `within` names the part of the page the control is in, when the model said so: only the controls in
/// that part (or a part inside it) are looked at.
pub fn find_by_label(page: &PageMap, label: &str, exact_only: bool, within: &str) -> Result<usize, String> {
    let label = label.trim();
    if label.is_empty() {
        return Err("the action names no control".to_string());
    }
    let words = action::label_words(label);
    let part = action::label_words(within);
    let identities = if part.is_empty() { Vec::new() } else { page.identities() };
    // " work experience 2 " is in " work experience 2 from ", not in " work experience 20 ".
    let in_part = |at: usize| part.is_empty() || format!(" {} ", action::label_words(&identities[at].section)).contains(&format!(" {part} "));
    let controls = || (0..page.nodes.len()).filter(|at| page.nodes[*at].is_control() && !page.nodes[*at].name.trim().is_empty() && in_part(*at));
    let exact: Vec<usize> = controls().filter(|at| action::label_words(&page.nodes[*at].name) == words).collect();
    let near: Vec<usize> = if exact.is_empty() && !exact_only {
        controls().filter(|at| LIST_ITEM_ROLES.contains(&page.nodes[*at].role.as_str()) && action::labels_agree(label, &page.nodes[*at].name)).collect()
    } else {
        Vec::new()
    };
    let fits = if exact.is_empty() { near } else { exact };
    match fits.len() {
        0 if part.is_empty() => Err(format!("no control on the page is named {label:?}")),
        0 => Err(format!("no control named {label:?} is in {:?} on the page", within.trim())),
        1 => Ok(fits[0]),
        count => Err(format!("{label:?} is the name of {count} controls: {}", listed(page, &page.identities(), &fits))),
    }
}

/// The roles of what a form is filled in by, which a label is most often that of.
const FIELD_ROLES: &[&str] = &["textbox", "searchbox", "combobox", "listbox", "spinbutton", "slider", "checkbox", "radio", "switch", "menuitemcheckbox", "menuitemradio", "radiogroup"];

/// The one control that a label names for a value it is to hold: a field of that name, before any other control that has it
/// (a button beside a field is often called what the field is), and else the one field whose label begins with the words or
/// is their beginning, since a page's own label goes on ("Email" for "Email (required)").
pub(crate) fn find_field(page: &PageMap, label: &str, within: &str) -> Result<usize, String> {
    let (words, part) = (action::label_words(label), action::label_words(within));
    if words.is_empty() {
        return Err("it names no control".to_string());
    }
    let identities = page.identities();
    let in_part = |at: usize| part.is_empty() || format!(" {} ", action::label_words(&identities[at].section)).contains(&format!(" {part} "));
    let named = |field: bool, fits: &dyn Fn(&str) -> bool| -> Vec<usize> {
        (0..page.nodes.len()).filter(|at| {
            let node = &page.nodes[*at];
            FIELD_ROLES.contains(&node.role.as_str()) == field && (field || node.is_control() && node.role != "option") && in_part(*at) && fits(&node.name)
        }).collect()
    };
    let whole = |name: &str| action::label_words(name) == words;
    let mut fits = named(true, &whole);
    if fits.is_empty() {
        fits = named(false, &whole);
    }
    if fits.is_empty() {
        fits = named(true, &|name| action::labels_agree(label, name));
    }
    match fits.len() {
        0 if part.is_empty() => Err(format!("no control on the page is named {label:?}")),
        0 => Err(format!("no control named {label:?} is in {:?} on the page", within.trim())),
        1 => Ok(fits[0]),
        count => Err(format!("{label:?} is the name of {count} controls: {}", listed(page, &identities, &fits))),
    }
}

/// The first few of these nodes, each as the model can name it: its number, and the part of the page it is in.
fn listed(page: &PageMap, identities: &[Identity], fits: &[usize]) -> String {
    let named = |at: &usize| {
        let node = &page.nodes[*at];
        if identities[*at].section.is_empty() { format!("[{}] {} {:?}", node.id, node.role, node.name) } else { format!("[{}] {} {:?} in {:?}", node.id, node.role, node.name, identities[*at].section) }
    };
    fits.iter().take(4).map(named).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests;
