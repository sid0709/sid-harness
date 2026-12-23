use super::entries::{self, Single};
use super::*;
use crate::act::fill;
use crate::action::Entry;

/// Turns the model's actions into ones the browser can run, and says why it refused the rest.
/// An action that would land outside the screenshot, type nothing, or press no key is refused
/// here, so the browser never receives a nonsense command. `screens` are the scroll positions
/// of the survey the look was, empty for a plain look. `page` is the map the look carried: an
/// action that names a node of it by number (`target`) gets the node's centre as its point,
/// and a check that names one is bound to the node's role and name (`check.rs`).
/// An action whose label may name another control than the node it points at is put to the `resolver` (the decision
/// model, in the engine): the words of the label only find the controls it may mean, and which of them is meant is the
/// resolver's to say. The control it names is the one clicked (the words are what the model read on the page, and a
/// number is easily one off); when it names none, the number stands. No action is refused for its label, and no plan
/// with it. A `fill` is spread into the single actions of its entries (`entries.rs`), and counts as the one action it is.
pub fn check_actions(step: u32, raw: Vec<RawAction>, vp: &Viewport, max_actions: usize, screens: &[f64], page: Option<&PageMap>, resolver: &dyn LabelResolver) -> (Vec<Action>, Vec<String>) {
    let max_actions = if raw.iter().all(|a| a.kind == "read") {
        max_actions.max(crate::model::MAX_READ_PAGES)
    } else { max_actions };
    let mut valid = Vec::new();
    let mut dropped = Vec::new();
    // The action that went to another tab, or let one go: what the model planned after it was made for the page it left.
    let mut tab_action: Option<usize> = None;
    let mut mail_action: Option<usize> = None;
    let mut fresh_look = None;
    // Whether every action from the first that waits for its result on is a read out of sight: reads that follow it go with it. A run
    // of 2026-12-10 had a script's read of Notion and the store's pages planned together, and the pages were left for another step.
    let mut reads_only = false;
    // An action refused whole: a fill is told of once, not for each of its entries.
    let mut refused_whole = 0;
    for Single { n, mark, place, input, on, refused } in entries::spread(raw, page) {
        if n == refused_whole {
            continue;
        }
        let of = format!("s{step}a{n}");
        let entry = !mark.is_empty();
        let whole = format!("action {n} ({})", if entry { "fill" } else { input.kind.as_str() });
        let begun = entry && valid.last().and_then(|action: &Action| action.entry.as_ref()).is_some_and(|entry| entry.of == of);
        if let Some(first) = tab_action {
            dropped.push(format!("{whole}: not sent, since action {first} is a tab action and the rest of the plan was made for the page it leaves; plan it again at the next look"));
            refused_whole = n;
            continue;
        }
        if let Some(first) = mail_action {
            dropped.push(format!("{whole}: not sent, since action {first} takes a code or a link from the mail, which comes with the next look; plan it again then"));
            refused_whole = n;
            continue;
        }
        if !begun && fill::count(&valid) >= max_actions {
            dropped.push(format!("{whole}: only {max_actions} actions run per step"));
            refused_whole = n;
            continue;
        }
        let said = format!("{whole}{place}");
        if let Some(why) = refused {
            dropped.push(format!("{said}: {why}"));
            continue;
        }
        let mut input = input;
        // A choice that names its dropdown only in its check (`[111] value="January"`) is made on that dropdown: the node
        // becomes its target, which the browser gives the keyboard before it chooses (`tab/dropdown.rs`). A model that
        // chose without clicking the dropdown first had each such choice refused, and the rest of its batch with it
        // (2026-12-21, a sign-up form's birthday).
        if input.kind == "choose"
            && input.target.is_none()
            && let Some(page) = page
        {
            input.target = checked_dropdown(input.check.as_deref().unwrap_or(""), page);
        }
        // A model sometimes supplies the field id only in its value check.
        if input.kind == "type" && input.target.is_none() && let Some(page) = page
            && let Some(Check { node: Some(crate::check::Node::Number(id)), test: crate::check::Test::Value(_) | crate::check::Test::Typed(_) }) = Check::parse(input.check.as_deref().unwrap_or(""))
            && page.nodes.iter().any(|n| n.id == id && n.role == "textbox" && !n.opaque && !n.name.is_empty())
        {
            input.target = Some(id);
        }
        let mut target = match aim(&input, vp, page) {
            Ok(target) => target,
            Err(why) => {
                dropped.push(format!("{said}: {why}"));
                continue;
            }
        };
        let says = match (&target, page) {
            (Some((node, _)), Some(page)) => {
                let candidates = label_candidates(&input, node, page);
                if candidates.is_empty() { None } else { Some((node.id, candidates, page)) }
            }
            _ => None,
        };
        if let Some((old, candidates, page)) = says
            && let Some(numbered) = page.nodes.iter().find(|node| node.id == old)
            && let Some(id) = resolver.which(input.label.as_deref().unwrap_or("").trim(), numbered, &candidates, page)
            && id != old
        {
            // The words win over the number: the control the label names is the one clicked, and a check that named
            // the number names that control now. No look, no refusal and no second planning call are spent on it.
            if let Some(check) = input.check.as_mut() {
                *check = check.replace(&format!("[{old}]"), &format!("[{id}]"));
            }
            input.target = Some(id);
            target = match aim(&input, vp, page.into()) {
                Ok(target) => target,
                Err(why) => {
                    dropped.push(format!("{said}: {why}"));
                    continue;
                }
            };
        }
        // A click that names its control by the model's words alone. With nothing before it in the plan,
        // the map the plan was made on is the look it runs on: the one control of that name is it, and
        // none is the model's mistake. With actions before it, what they do may bring the control (the
        // option of a list the click before it opens), and a control of the same name that is there
        // already is another one: it is bound on the look right before it runs (`anchor::bind`).
        let mut deferred = entry && target.is_none();
        let target = match (target, page) {
            (None, Some(page)) if !entry && names_by_words(&input) => {
                if valid.is_empty() {
                    let commits = input.commit.as_deref().map(str::trim).is_some_and(|commit| !commit.is_empty());
                    match anchor::find_by_label(page, input.label.as_deref().unwrap_or(""), commits, input.within.as_deref().unwrap_or("")) {
                        Ok(at) => {
                            let identity = page.identities().swap_remove(at);
                            Some((anchor::target_of(&page.nodes[at], &identity), anchor::centre_of(&page.nodes[at], vp)))
                        }
                        Err(why) => {
                            dropped.push(format!("{said}: {why}"));
                            continue;
                        }
                    }
                } else {
                    deferred = true;
                    None
                }
            }
            (target, _) => target,
        };
        // A link names the file by the address it leads to, which is judged and kept in the log as one the model wrote.
        if input.kind == "download"
            && input.url.as_deref().is_none_or(|url| url.trim().is_empty())
            && let (Some((link, _)), Some(page)) = (&target, page)
        {
            input.url = page.nodes.iter().find(|node| node.id == link.id).map(|node| node.href.clone());
        }
        let aimed = target.as_ref().map(|(_, point)| *point).or(deferred.then_some(Point { x: 0.0, y: 0.0 }));
        let kind = match if entry { entries::kind_of(&input, vp, aimed) } else { kind_of(&input, vp, aimed) } {
            Ok(kind) => kind,
            Err(why) => {
                dropped.push(format!("{said}: {why}"));
                continue;
            }
        };
        if let Some(first) = fresh_look
            && !(reads_only && kind.out_of_sight())
        {
            dropped.push(format!("{whole}: wait for the result of action {first} before planning the next action"));
            refused_whole = n;
            // What the model planned after an action that does not go out was planned on top of it.
            reads_only = false;
            continue;
        }
        let mut action = Action::new(format!("{of}{mark}"), kind);
        action.entry = entry.then_some(Entry { of, on, ..Default::default() });
        // A targeted action is placed by the browser, on the node, wherever the page is scrolled.
        if target.is_none()
            && !deferred
            && let Err(why) = place_on_screen(&mut action, input.screen, vp, screens)
        {
            dropped.push(format!("{said}: {why}"));
            continue;
        }
        // A scroll keeps its node in its kind (`Kind::Scroll::node`), for the browser to bring it into view or to scroll
        // the part of the page that holds it, and no target: a target only gives the gates a control to find again and
        // refuse, and a radio group with twins stopped a run's scroll six times in eight looks ("is now one of 3
        // controls alike"), each costing the driving model a call. Re-aiming never moves a scroll. A line read off the
        // screen has no node behind it: its point is where the wheel turns.
        if let Kind::Scroll { node, .. } = &mut action.kind {
            *node = target.as_ref().filter(|(target, _)| target.role != crate::page::SEEN).map(|(target, _)| target.clone());
        }
        action.target = if matches!(action.kind, Kind::Scroll { .. }) { None } else { target.map(|(target, _)| target) };
        action.deferred = deferred;
        action.within = clip_text(input.within.as_deref().unwrap_or("").trim(), MAX_LABEL_CHARS);
        let check = clip_text(&clean_check(input.check.as_deref().unwrap_or("")), MAX_CHECK_CHARS);
        action.check = match page {
            Some(page) => Check::bind(&check, page),
            None => check,
        };
        action.label = clip_text(input.label.as_deref().unwrap_or("").trim(), MAX_LABEL_CHARS);
        action.commit = commit_of(&input, &action.kind);
        if action.kind.leaves_page() {
            tab_action = Some(n);
        }
        if action.kind.is_mail() {
            mail_action = Some(n);
        }
        if action.kind.needs_fresh_look() && fresh_look.is_none() {
            fresh_look = Some(n);
            reads_only = action.kind.out_of_sight();
        }
        valid.push(action);
    }
    if let Some(page) = page {
        withhold_secrets_from_checks(&mut valid, page);
        derive_typing_checks(&mut valid, page);
    }
    entries::settle_checks(&mut valid);
    (valid, dropped)
}

/// A check as the model wrote it, without what a broken reply leaves in it. A reply whose string was closed too early
/// (a quote inside a check, unescaped) is repaired to JSON that holds the rest of the reply in the check: a recorded plan
/// had checks like `[75] value=""},{`, which no page could ever show. A check is a sentence or a bracketed claim about the
/// page and holds no braces; the text is cut where a brace begins, and a check left with a quote unclosed is no check.
pub fn clean_check(check: &str) -> String {
    let cut = check.find(['{', '}']).map_or(check, |at| &check[..at]);
    let cut = cut.trim().trim_end_matches([',', ';']).trim();
    if cut.matches('"').count() % 2 == 1 {
        return String::new();
    }
    cut.to_string()
}

/// The most characters of what was typed that a derived check holds.
const DERIVED_CHECK_CHARS: usize = 48;

/// The roles of the controls that take typed text and show it as their value.
const TYPED_INTO: &[&str] = &["textbox", "searchbox", "spinbutton", "clickable"];

/// Gives the typing that went into a control the map shows a check the model did not write: the control
/// is to hold what was typed, in the way the page writes it (`check::Test::Typed`). A plan whose typing
/// has no check is cut after a few actions for the model to look, and typing is the part of a form that
/// the map can answer for at no cost. The control is the one the nearest action before the typing took
/// hold of; a secret is never checked (`withhold_secrets_from_checks`), and an entry of a fill is read back by the browser.
fn derive_typing_checks(actions: &mut [Action], page: &PageMap) {
    let mut holding: Option<u32> = None;
    for action in actions.iter_mut() {
        if action.entry.is_some() {
            holding = None;
            continue;
        }
        if let Some(target) = &action.target {
            holding = Some(target.id);
        }
        if let Kind::Choose { option, .. } = &action.kind
            && action.check.is_empty() && !option.is_empty() && option.chars().count() <= DERIVED_CHECK_CHARS
            && let Some(node) = holding.and_then(|id| page.nodes.iter().find(|n| n.id == id))
            && node.role == "combobox" && !node.name.is_empty() && !node.opaque
        {
            action.check = Check::bind(&format!("[{}] value={option:?}", node.id), page);
        }
        let typed = match &action.kind {
            Kind::Type { text, secret: false, vault: None } => text.trim().to_string(),
            _ => continue,
        };
        if typed.is_empty() || !action.check.trim().is_empty() || typed.contains('\n') {
            continue;
        }
        let Some(node) = holding.and_then(|id| page.nodes.iter().find(|node| node.id == id)) else { continue };
        if node.kind == "password" || node.opaque || !TYPED_INTO.contains(&node.role.as_str()) {
            continue;
        }
        let typed = clip_text(&typed, DERIVED_CHECK_CHARS);
        action.check = Check::bind(&format!("[{}] value~={typed:?}", node.id), page);
    }
}

/// A check that names what was typed into a password box (`value="…"`) holds the password: it is sent
/// to the checker and kept in the trace, and it could never be met, since the map never shows a
/// password and nor does the screen. What goes into a password box, or is typed from the vault by its
/// key, gets no check on its value. (A code typed as a secret into boxes the page shows is another
/// matter: its boxes are read, and the check says which character each holds.) The control the
/// nearest action before the typing took hold of is the one it goes into. The check of a fill is about all of it
/// (`entries::settle_checks`).
fn withhold_secrets_from_checks(actions: &mut [Action], page: &PageMap) {
    let mut holding: Option<u32> = None;
    for action in actions.iter_mut() {
        if action.entry.is_some() {
            holding = None;
            continue;
        }
        if let Some(target) = &action.target {
            holding = Some(target.id);
        }
        let Kind::Type { vault, secret, .. } = &action.kind else { continue };
        let into_password = holding.and_then(|id| page.nodes.iter().find(|node| node.id == id)).is_some_and(|node| node.kind == "password");
        if vault.is_some() || into_password || (*secret && action.target.is_some()) {
            action.check.clear();
        }
    }
}

/// The node an action names on the page map, with the centre of its box in screenshot pixels
/// (which may lie off the screen: the browser scrolls to it). `None` when the action names
/// none; an error when it names one the map does not have.
fn aim(input: &RawAction, vp: &Viewport, page: Option<&PageMap>) -> Result<Option<(Target, Point)>, String> {
    let Some(id) = input.target else { return Ok(None) };
    let Some(page) = page else { return Err(format!("target [{id}] named, but the look carried no page map")) };
    let Some(node) = page.nodes.iter().find(|node| node.id == id) else { return Err(format!("there is no node [{id}] on the page map")) };
    // Text is read, or kept in a picture, never pressed.
    if node.is_text() && !matches!(input.kind.as_str(), "read" | "capture") {
        return Err(format!("node [{id}] is plain text, not a control"));
    }
    let point = anchor::centre_of(node, vp);
    // A control with twins on the page is told from them by its section and place: the page redrawn,
    // the number means another node, and the section and place still mean this one.
    let identity = page.identity(id).map(|(_, identity)| identity).unwrap_or_default();
    Ok(Some((anchor::target_of(node, &identity), point)))
}

/// Gives the typing that goes into a control the map cannot read a check of its own: the text typed
/// is to show in that control, which only the screen can say. A model that wrote no check for it
/// (it sees nothing in the map to check) would otherwise go on blind and, finding nothing, type again.
/// The control is the one the nearest action before the typing took hold of. A fill tells of one it could not read back.
pub fn check_typing_into_unreadable(actions: &mut [Action], page: &PageMap) {
    let mut holding: Option<u32> = None;
    for action in actions.iter_mut() {
        if action.entry.is_some() {
            holding = None;
            continue;
        }
        if let Some(target) = &action.target {
            holding = Some(target.id);
        }
        let typed = match &action.kind {
            Kind::Type { text, secret: false, vault: None } => text.trim().to_string(),
            _ => continue,
        };
        if typed.is_empty() || !action.check.trim().is_empty() {
            continue;
        }
        let Some(node) = holding.and_then(|id| page.nodes.iter().find(|node| node.id == id)) else { continue };
        if node.opaque {
            action.check = Check::bind(&format!("[{}] value={typed:?}", node.id), page);
        }
    }
}

/// Whether a pointed action names its control by the model's words alone: a label, and neither a
/// number nor a point.
fn names_by_words(input: &RawAction) -> bool {
    input.target.is_none() && input.x.is_none() && input.y.is_none() && input.label.as_deref().is_some_and(|label| !label.trim().is_empty()) && matches!(input.kind.as_str(), "click" | "double_click" | "triple_click" | "right_click" | "hover")
}

/// What says which control an action's label names, when the label does not fit the control the number points at: the
/// decision model, in the engine (`run.rs`). It is given the label, the control the number points at and the controls the
/// words of the label may point at, and answers with the id of the control that is meant when that is another than the
/// numbered one. The label's words are never compared here to decide: they only find the controls to put to it.
pub trait LabelResolver {
    fn which(&self, label: &str, numbered: &PageNode, candidates: &[&PageNode], page: &PageMap) -> Option<u32>;
}

/// A resolver that names none: the number is the control.
pub struct NoResolver;

impl LabelResolver for NoResolver {
    fn which(&self, _label: &str, _numbered: &PageNode, _candidates: &[&PageNode], _page: &PageMap) -> Option<u32> {
        None
    }
}

/// The most controls put to the resolver for one label.
pub const MAX_LABEL_CANDIDATES: usize = 4;

/// The controls of the map other than the numbered one that the words of an action's label may point at: the controls
/// with the label's very words, else, when the numbered node shares no word with the label (or has no name to share one
/// with), the controls that agree with the label as a page's own label does (`labels_agree`). Nothing when the label is
/// the numbered node's own words, or when the numbered node has a word in common with it and no other control has the
/// label's very words, so that a label that merely words its control loosely ("the search box") goes through. This is a
/// search for what to put to the resolver; what it finds is not taken for an answer.
fn label_candidates<'a>(input: &RawAction, target: &Target, page: &'a PageMap) -> Vec<&'a PageNode> {
    let label = input.label.as_deref().unwrap_or("").trim();
    if label.is_empty() {
        return Vec::new();
    }
    let wanted = crate::action::label_words(label);
    let named = !target.name.trim().is_empty();
    // The numbered node has the label's words: the number and the label say the same.
    if named && !wanted.is_empty() && crate::action::label_words(&target.name) == wanted {
        return Vec::new();
    }
    // A label next to an unnamed field can belong to an adjacent button.
    let field = |role: &str| matches!(role, "textbox" | "searchbox" | "combobox" | "spinbutton");
    let others = || page.nodes.iter().filter(|node| node.id != target.id && node.is_control()
        && (named || !field(&target.role) || field(&node.role)));
    let exact: Vec<&PageNode> = others().filter(|node| !wanted.is_empty() && crate::action::label_words(&node.name) == wanted).take(MAX_LABEL_CANDIDATES).collect();
    if !exact.is_empty() {
        return exact;
    }
    if named && crate::action::labels_overlap(label, &target.name) {
        return Vec::new();
    }
    others().filter(|node| crate::action::labels_agree(label, &node.name)).take(MAX_LABEL_CANDIDATES).collect()
}

/// The node a check names by number when it is one that takes a choice: `[111] value="January"` on a combobox or a
/// listbox of the map.
fn checked_dropdown(check: &str, page: &crate::page::PageMap) -> Option<u32> {
    let Check { node: Some(crate::check::Node::Number(id)), .. } = Check::parse(check)? else {
        return None;
    };
    page.nodes.iter().find(|node| node.id == id && matches!(node.role.as_str(), "combobox" | "listbox")).map(|node| node.id)
}
