//! Which control an action means when the three things the model wrote of it (the number of a control, the words it read
//! on it, a point on the picture) do not agree. The number is easily one off.

use super::*;
use crate::action::{label_words, labels_agree, labels_overlap};

/// What says which control an action's label names, when the label does not fit the control the number points at: the
/// decision model, in the engine (`run.rs`). It is given the label, the control the number points at and the controls the
/// words of the label may point at, and answers with the id of the control that is meant when that is another than the
/// numbered one. The label's words alone never decide: they only find the controls to put to it.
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

/// How far beside a control's box a point may lie and still be on it, in pixels: a button is drawn wider than its words.
const POINT_SLACK: f64 = 8.0;

/// The control that is meant when it is another than the numbered one, or why nothing is pressed.
///
/// A point that lies elsewhere says nothing alone: of 576 numbered clicks of the runs kept until 2026-12-23, 6 had one,
/// and in 5 of them the numbered control had the label's very words. In the sixth the words and the point were both on
/// "Sign in with Google" and the number was that of the tab above it, "Employers", which took the run to another site.
/// So where the words and the point are one control's, it is that one, with nothing asked; and where neither is the
/// numbered control's and the resolver names no other, the model is asked again, which costs a step and not a wrong click.
pub(super) fn meant(input: &RawAction, target: &Target, page: &PageMap, vp: &Viewport, resolver: &dyn LabelResolver) -> Result<Option<u32>, String> {
    let label = input.label.as_deref().unwrap_or("").trim();
    let wanted = label_words(label);
    let Some(numbered) = page.nodes.iter().find(|node| node.id == target.id) else { return Ok(None) };
    if wanted.is_empty() || label_words(&target.name) == wanted {
        return Ok(None);
    }
    let elsewhere = point_of(input, vp).filter(|point| !holds(numbered, *point));
    if let Some(point) = elsewhere {
        let named = || page.nodes.iter().filter(|node| !node.is_text() && holds(node, point) && label_words(&node.name) == wanted);
        if let Some(node) = named().find(|node| node.is_control()).or_else(|| named().next()) {
            return Ok(Some(node.id));
        }
    }
    let candidates = label_candidates(label, &wanted, target, page);
    if !candidates.is_empty()
        && let Some(id) = resolver.which(label, numbered, &candidates, page)
        && id != target.id
    {
        return Ok(Some(id));
    }
    match elsewhere {
        Some(_) if !target.name.trim().is_empty() && !labels_overlap(label, &target.name) => Err(format!(
            "not sent, since its number, its label and its point are not one control: [{}] is {} {:?}, the label is {label:?}, and the point is outside [{}]. Name the control you mean by its own number, with x and y 0",
            target.id, target.role, target.name, target.id
        )),
        _ => Ok(None),
    }
}

/// The point the model gave a pointed action beside its number, on the page. A point of 0,0 is none.
fn point_of(input: &RawAction, vp: &Viewport) -> Option<Point> {
    let pointed = matches!(input.kind.as_str(), "click" | "double_click" | "triple_click" | "right_click" | "hover");
    let (x, y) = (input.x?, input.y?);
    (pointed && input.screen.is_none() && (x != 0.0 || y != 0.0)).then(|| Point { x: x + vp.scroll_x, y: y + vp.scroll_y })
}

fn holds(node: &PageNode, point: Point) -> bool {
    let within = |at: f64, from: f64, size: f64| at >= from - POINT_SLACK && at <= from + size + POINT_SLACK;
    within(point.x, node.x, node.w) && within(point.y, node.y, node.h)
}

/// The controls of the map other than the numbered one that the words of an action's label may point at: the controls
/// with the label's very words, else, when the numbered node shares no word with the label (or has no name to share one
/// with), what else on the page has them, or the controls that agree with the label as a page's own label does
/// (`labels_agree`). Nothing when the numbered node has a word in common with the label and no other control has the
/// label's very words, so that a label that merely words its control loosely ("the search box") goes through. This is a
/// search for what to put to the resolver; what it finds is not taken for an answer.
fn label_candidates<'a>(label: &str, wanted: &str, target: &Target, page: &'a PageMap) -> Vec<&'a PageNode> {
    let named = !target.name.trim().is_empty();
    // A label next to an unnamed field can belong to an adjacent button.
    let field = |role: &str| matches!(role, "textbox" | "searchbox" | "combobox" | "spinbutton");
    let others = || page.nodes.iter().filter(|node| node.id != target.id && node.is_control()
        && (named || !field(&target.role) || field(&node.role)));
    let exact: Vec<&PageNode> = others().filter(|node| label_words(&node.name) == wanted).take(MAX_LABEL_CANDIDATES).collect();
    if !exact.is_empty() {
        return exact;
    }
    if named && labels_overlap(label, &target.name) {
        return Vec::new();
    }
    // A page may draw a button as a heading or a picture, with nothing to say that it is pressed. The heading of the part
    // the numbered control stands in is not one: "Shipping address" for the "Edit" under it says where that is.
    let around = page.identity(target.id).map(|(_, identity)| identity.section).unwrap_or_default();
    if named && !around.split(" > ").any(|part| labels_agree(label, part)) {
        let drawn: Vec<&PageNode> = page.nodes.iter()
            .filter(|node| node.id != target.id && !node.is_text() && !node.is_control() && label_words(&node.name) == wanted)
            .take(MAX_LABEL_CANDIDATES).collect();
        if !drawn.is_empty() {
            return drawn;
        }
    }
    others().filter(|node| labels_agree(label, &node.name)).take(MAX_LABEL_CANDIDATES).collect()
}
