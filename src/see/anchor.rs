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
    Target { id: node.id, role: node.role.clone(), name: node.name.clone(), frame: node.frame, section, nth }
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
        if !TOGGLES.contains(&target.role.as_str()) {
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
        _ => {
            let identities = page.identities();
            let list = fits
                .iter()
                .take(4)
                .map(|at| {
                    let node = &page.nodes[*at];
                    if identities[*at].section.is_empty() { format!("[{}] {} {:?}", node.id, node.role, node.name) } else { format!("[{}] {} {:?} in {:?}", node.id, node.role, node.name, identities[*at].section) }
                })
                .collect::<Vec<_>>()
                .join(", ");
            Err(format!("{label:?} is the name of {} controls: {list}", fits.len()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Kind;

    fn node(id: u32, role: &str, name: &str, depth: u32, y: f64) -> PageNode {
        PageNode { id, role: role.into(), name: name.into(), depth, x: 100.0, y, w: 40.0, h: 20.0, ..Default::default() }
    }

    fn click(id: &str) -> Action {
        Action::new(id, Kind::Click { x: 0.0, y: 0.0, modifiers: String::new() })
    }

    /// Two jobs alike, then an add button; `shift` nodes come before them (the page numbered afresh).
    fn jobs(shift: u32, entries: usize) -> PageMap {
        let mut nodes: Vec<PageNode> = (0..shift).map(|i| node(1 + i, "button", "Menu", 0, 10.0 * (1 + i) as f64)).collect();
        for job in 0..entries as u32 {
            let first = 100 + shift + 10 * job;
            nodes.push(node(first, "group", &format!("Work Experience {}", job + 1), 0, 200.0 + 100.0 * job as f64));
            nodes.push(node(first + 1, "checkbox", "I currently work here", 1, 220.0 + 100.0 * job as f64));
            nodes.push(node(first + 2, "button", "Delete", 1, 240.0 + 100.0 * job as f64));
        }
        nodes.push(node(900 + shift, "button", "Add Another", 0, 900.0));
        PageMap { nodes }
    }

    fn target_on(page: &PageMap, id: u32) -> Target {
        let (at, identity) = page.identity(id).unwrap();
        target_of(&page.nodes[at], &identity)
    }

    #[test]
    fn a_batch_is_bound_to_the_controls_of_the_look_it_runs_on_by_what_they_are_not_by_number() {
        let before = jobs(0, 2);
        let viewport = Viewport { width: 800, height: 600, scroll_y: 100.0, page_width: 800.0, page_height: 1200.0, ..Default::default() };
        // The second job's checkbox, as the plan named it, and the add button.
        let mut actions = vec![click("a"), click("b")];
        actions[0].target = Some(target_on(&before, 111));
        actions[1].target = Some(target_on(&before, 900));
        assert_eq!(actions[0].target.as_ref().unwrap().section, "Work Experience 2");
        // On the map it was made from, nothing moves.
        let mut same = actions.clone();
        bind(&mut same, &before, &viewport).unwrap();
        assert_eq!(same, actions);
        // On a map numbered afresh, with three nodes before them, the numbers and the points follow the controls.
        let after = jobs(3, 2);
        bind(&mut actions, &after, &viewport).unwrap();
        assert_eq!(actions[0].target.as_ref().map(|t| t.id), Some(114));
        assert_eq!(actions[1].target.as_ref().map(|t| t.id), Some(903));
        assert_eq!(actions[1].kind, Kind::Click { x: 120.0, y: 810.0, modifiers: String::new() });
    }

    #[test]
    fn a_control_that_is_gone_or_has_become_several_is_not_guessed() {
        let before = jobs(0, 2);
        let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
        let mut second_job = vec![click("a")];
        second_job[0].target = Some(target_on(&before, 111));
        // A page with only one job has no second job's checkbox, and the first's is not put in its place.
        let gone = bind(&mut second_job, &jobs(0, 1), &viewport).unwrap_err();
        assert_eq!(gone.at, 0);
        assert!(!gone.waits);
        assert_eq!(gone.why, "checkbox \"I currently work here\" in \"Work Experience 2\" is no longer on the page");
        // A control that had no twin and now has two, on a page numbered afresh, is not told from them.
        let one = jobs(0, 1);
        let mut delete = vec![click("a"), click("b")];
        delete[1].target = Some(target_on(&one, 102));
        delete[1].target.as_mut().unwrap().id = 5;
        let many = bind(&mut delete, &jobs(0, 2), &viewport).unwrap_err();
        assert_eq!(many.at, 1);
        assert!(many.why.contains("is now one of 2 controls alike"), "{}", many.why);
    }

    /// An address group of two unnamed boxes, then two unnamed boxes that stand in no part of the page; `shift` nodes before them.
    fn boxes(shift: u32) -> PageMap {
        let mut nodes: Vec<PageNode> = (0..shift).map(|i| node(1 + i, "button", "Menu", 0, 10.0 * (1 + i) as f64)).collect();
        let first = 100 + shift;
        nodes.push(node(first, "group", "Address", 0, 200.0));
        nodes.push(node(first + 1, "textbox", "", 1, 210.0));
        nodes.push(node(first + 2, "textbox", "", 1, 220.0));
        nodes.push(node(first + 3, "textbox", "", 0, 300.0));
        nodes.push(node(first + 4, "textbox", "", 0, 310.0));
        PageMap { nodes }
    }

    #[test]
    fn twins_that_stand_in_no_part_of_the_page_are_told_from_the_ones_that_do() {
        let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
        let before = boxes(0);
        // The last two boxes: the first and the second of those outside every part, not of all four.
        let (third, fourth) = (target_on(&before, 103), target_on(&before, 104));
        assert_eq!((third.section.as_str(), third.nth, fourth.section.as_str(), fourth.nth), ("", 1, "", 2));
        let mut actions = vec![click("a"), click("b")];
        actions[0].target = Some(third);
        actions[1].target = Some(fourth);
        // Numbered afresh, three higher, the numbers follow them and not the address group's boxes.
        bind(&mut actions, &boxes(3), &viewport).unwrap();
        assert_eq!((actions[0].target.as_ref().map(|t| t.id), actions[1].target.as_ref().map(|t| t.id)), (Some(106), Some(107)));
        // A box that had no twin, and a twin that has since taken its number, are not told apart: nothing says which.
        let alone = PageMap { nodes: vec![node(1, "textbox", "Phone", 0, 10.0)] };
        let mut phone = vec![click("a")];
        phone[0].target = Some(target_on(&alone, 1));
        assert_eq!(phone[0].target.as_ref().map(|t| (t.section.as_str(), t.nth)), Some(("", 0)));
        let crowded = PageMap { nodes: vec![node(1, "textbox", "Phone", 0, 10.0), node(2, "textbox", "Phone", 0, 20.0)] };
        let many = bind(&mut phone, &crowded, &viewport).unwrap_err();
        assert!(many.why.contains("is now one of 2 controls alike"), "{}", many.why);
        // On the map the plan was made from, the number is exact: the box it names is the box, twins or not.
        // (A target nothing placed among its twins, as a node of a role the page gives no place to is: a group.)
        let mut same = vec![click("a")];
        same[0].target = Some(Target { id: 2, role: "textbox".into(), name: "Phone".into(), ..Default::default() });
        bind_exact(&mut same, &crowded, &viewport).unwrap();
        assert_eq!(same[0].target.as_ref().map(|t| t.id), Some(2));
        assert!(bind(&mut same, &crowded, &viewport).is_err(), "on a map that may have been rebuilt it is still refused");
    }

    /// The rows of a list the page draws over itself are words read off the screen: a click names one by its words, or
    /// by the beginning of them as a list's item is named, and is aimed at the middle of the words.
    #[test]
    fn a_row_read_off_the_screen_is_named_by_its_words_and_aimed_at_their_middle() {
        let viewport = Viewport { width: 800, height: 600, scroll_y: 100.0, page_width: 800.0, page_height: 1200.0, ..Default::default() };
        let page = PageMap {
            nodes: vec![
                node(1, "textbox", "How Did You Hear About Us?", 0, 425.0),
                node(2, crate::page::SEEN, "Current or Former Employee", 0, 470.0),
                node(3, crate::page::SEEN, "External Career Site Sources", 0, 505.0),
                node(4, crate::page::SEEN, "Referral", 0, 540.0),
            ],
        };
        assert_eq!(find_by_label(&page, "External Career Site Sources", false, ""), Ok(2));
        assert_eq!(find_by_label(&page, "external career site", false, ""), Ok(2), "the beginning of a row's words names it");
        assert!(find_by_label(&page, "Career Site", false, "").is_err(), "a part of the words from the middle does not");
        let mut named = click("a");
        named.label = "Referral".into();
        named.deferred = true;
        let mut front = vec![named];
        bind(&mut front, &page, &viewport).unwrap();
        assert_eq!(front[0].target.as_ref().map(|t| (t.id, t.role.as_str())), Some((4, "seen")));
        assert_eq!(front[0].kind, Kind::Click { x: 120.0, y: 450.0, modifiers: String::new() });
        // The next look numbers the page afresh: the plan finds the words again.
        let later = PageMap { nodes: vec![node(1, "textbox", "How Did You Hear About Us?", 0, 425.0), node(2, crate::page::SEEN, "Referral", 0, 470.0)] };
        let mut again = vec![click("b")];
        again[0].target = front[0].target.clone();
        bind(&mut again, &later, &viewport).unwrap();
        assert_eq!(again[0].target.as_ref().map(|t| t.id), Some(2));
    }

    #[test]
    fn a_click_named_by_words_is_bound_on_the_look_right_before_it_runs_and_by_its_whole_name() {
        let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
        // A header link of the same name is there already: the click before the named one may open a list, so it is not bound ahead.
        let page = PageMap { nodes: vec![node(1, "link", "Home", 0, 10.0), node(2, "button", "Phone Device Type", 0, 50.0)] };
        let mut opener = click("a");
        opener.target = Some(target_on(&page, 2));
        let mut named = click("b");
        named.label = "Home".into();
        named.deferred = true;
        let mut actions = vec![opener, named.clone()];
        let waits = bind(&mut actions, &page, &viewport).unwrap_err();
        assert_eq!((waits.at, waits.waits), (1, true));
        assert!(actions[1].deferred && actions[1].target.is_none(), "nothing was bound to the link");
        // At the front of a batch, on the look it runs on, it is bound.
        let mut front = vec![named];
        bind(&mut front, &page, &viewport).unwrap();
        assert_eq!(front[0].target.as_ref().map(|t| t.id), Some(1));
        // A control that only begins with the words is another control, but an item of a list is named by a beginning of its words,
        // and a click that commits is named whole.
        let page = PageMap { nodes: vec![node(1, "textbox", "Mobile Phone Number", 0, 10.0), node(2, "button", "Delete account", 0, 20.0), node(3, "option", "Mobile phone", 0, 30.0)] };
        assert_eq!(find_by_label(&page, "Delete", false, ""), Err("no control on the page is named \"Delete\"".to_string()));
        assert_eq!(find_by_label(&page, "Mobile", false, ""), Ok(2));
        assert!(find_by_label(&page, "Mobile", true, "").is_err());
        assert_eq!(find_by_label(&page, "Delete account", true, ""), Ok(1));
    }

    #[test]
    fn a_click_named_by_the_models_words_is_bound_to_the_one_control_of_that_name() {
        let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
        let page = PageMap { nodes: vec![node(1, "listbox", "", 0, 100.0), node(2, "option", "Mobile", 1, 120.0), node(3, "option", "Home", 1, 140.0), node(4, "option", "Work phone", 1, 160.0), node(5, "option", "Work", 1, 180.0)] };
        let mut mobile = click("a");
        mobile.label = "Mobile".into();
        mobile.deferred = true;
        let mut actions = vec![mobile];
        bind(&mut actions, &page, &viewport).unwrap();
        assert_eq!(actions[0].target.as_ref().map(|t| (t.id, t.role.as_str())), Some((2, "option")));
        assert!(!actions[0].deferred);
        assert_eq!(actions[0].kind, Kind::Click { x: 120.0, y: 130.0, modifiers: String::new() });
        // "Work" is the name of one option and begins another's: the exact reading settles it.
        assert_eq!(find_by_label(&page, "Work", false, ""), Ok(4));
        // A name no control has, and a name that fits several with nothing to choose by, are told.
        assert_eq!(find_by_label(&page, "Fax", false, ""), Err("no control on the page is named \"Fax\"".to_string()));
        let twins = PageMap { nodes: vec![node(1, "group", "A", 0, 10.0), node(2, "button", "Delete", 1, 20.0), node(3, "group", "B", 0, 30.0), node(4, "button", "Delete", 1, 40.0)] };
        let why = find_by_label(&twins, "Delete", false, "").unwrap_err();
        assert!(why.contains("is the name of 2 controls: [2] button \"Delete\" in \"A\", [4] button \"Delete\" in \"B\""), "{why}");
        let mut lost = vec![click("a"), click("b")];
        lost[1].label = "Fax".into();
        lost[1].deferred = true;
        let waiting = bind(&mut lost, &page, &viewport).unwrap_err();
        assert_eq!((waiting.at, waiting.waits), (1, true));
    }

    fn flip_click(page: &PageMap, id: u32, check: &str) -> Action {
        let mut action = click(&format!("a{id}"));
        action.target = Some(target_on(page, id));
        action.check = check.to_string();
        action
    }

    #[test]
    fn a_click_that_would_flip_a_box_away_from_what_the_plan_expects_is_not_sent() {
        let mut page = jobs(0, 2);
        // The first job's box is ticked, the second's is clear.
        page.nodes[1].states = vec!["checked".into()];
        let one = "I currently work here\" in \"Work Experience 1\"";
        let two = "I currently work here\" in \"Work Experience 2\"";
        let mut actions = vec![
            // Ticked, and expected ticked: the click would clear it.
            flip_click(&page, 101, &format!("[checkbox \"{one}] checked")),
            // Clear, and expected clear: the click would tick it.
            flip_click(&page, 111, &format!("[checkbox \"{two}] unchecked")),
            // Clear, and expected ticked: the click does what was meant.
            flip_click(&page, 111, &format!("[checkbox \"{two}] checked")),
            // Ticked, and expected clear: the same.
            flip_click(&page, 101, &format!("[checkbox \"{one}] unchecked")),
            // No expectation, one that names the other job's box, and one of another kind of check.
            flip_click(&page, 111, ""),
            flip_click(&page, 111, &format!("[checkbox \"{one}] unchecked")),
            flip_click(&page, 111, "[checkbox \"I currently work here\" in \"Work Experience 2\"] focused"),
        ];
        // A button is not flipped by a click, whatever it is said to be after it.
        let mut add = click("add");
        add.target = Some(target_on(&page, 900));
        add.check = "[button \"Add Another\"] unchecked".to_string();
        actions.push(add);
        let told = drop_flips(&mut actions, &page);
        assert_eq!(actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["a111", "a101", "a111", "a111", "a111", "add"]);
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[0].starts_with("a101") && told[0].contains("already checked") && told[0].contains("clear it"), "{}", told[0]);
        assert!(told[1].starts_with("a111") && told[1].contains("already clear") && told[1].contains("tick it"), "{}", told[1]);
    }

    #[test]
    fn a_control_said_to_be_in_a_part_of_the_page_is_found_there_and_waited_for_where_it_is_not_yet() {
        let before = jobs(0, 1);
        let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
        let mut later = click("later");
        later.deferred = true;
        later.label = "I currently work here".to_string();
        later.within = "Work Experience 2".to_string();
        let mut add = click("add");
        add.target = Some(target_on(&before, 900));
        // The second job is not on the page yet: the batch is cut before the click that names it.
        let mut batch = vec![add.clone(), later.clone()];
        let failed = bind(&mut batch, &before, &viewport).unwrap_err();
        assert_eq!((failed.at, failed.waits), (1, true));
        assert!(failed.why.contains("Work Experience 2"), "{}", failed.why);
        // Once it is, the same click is bound to the box of that part, though the first job has one alike.
        let after = jobs(0, 2);
        let mut batch = vec![later.clone()];
        bind(&mut batch, &after, &viewport).unwrap();
        assert_eq!(batch[0].target.as_ref().map(|t| t.id), Some(111));
        // A later action in the batch is bound too, when its part is there now.
        let mut now = later.clone();
        now.within = "work experience 1".to_string();
        let mut batch = vec![add, now];
        bind(&mut batch, &after, &viewport).unwrap();
        assert_eq!(batch[1].target.as_ref().map(|t| t.id), Some(101));
        // "Work Experience 2" is not "Work Experience 20".
        assert!(find_by_label(&after, "I currently work here", false, "Work Experience 20").is_err());
        assert_eq!(find_by_label(&after, "I currently work here", false, "Work Experience 2"), Ok(4));
    }
}
