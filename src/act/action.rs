//! What the model may ask the browser to do, and how actions group into batches that run
//! without the model looking in between.
//!
//! An action serializes flat, as `{"id": ..., "kind": "click", "x": ..., "y": ...}`, the shape
//! Sid's extension protocol uses. Fields the browser never needs (what the model called the
//! control, what the click commits, what the screen should show after) stay on the harness.

mod batch;
mod kind;
mod labels;
pub use labels::{LONG_LABEL_AGREE_CHARS, MIN_LABEL_AGREE_CHARS, label_words, labels_agree, labels_overlap};
pub use kind::{Kind, Want};
pub use batch::{Batch, split_plan, split_plan_for_checks, drop_opening_checks, COMBINED_CHECK_PREFIX, MIN_FILLS_FOR_ONE_CHECK};

use serde::{Deserialize, Serialize};

use crate::task::Irreversible;

/// One thing for the browser to do, at one point of the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    /// Given by the harness as the plan is taken, as `s<step>a<n>`; the model does not name it.
    #[serde(default)]
    pub id: String,
    #[serde(flatten)]
    pub kind: Kind,
    /// The scroll position (screenshot pixels) the page must be at before the action, because
    /// its point was measured on that screen of a survey. `None` means the current position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll_to: Option<f64>,
    /// The page's height when the point was measured, so the browser can tell the page changed
    /// shape since and refuse rather than act at a point that moved. 0 when unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub page_height: f64,
    /// The survey screen (from 1) the action belongs to, so the browser can take a photo when
    /// the last action of a zone is done. 0 when the plan was made from one screen.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub zone: u32,
    /// What the model called the control at the point, in the page's words. Read from the
    /// model's reply; never sent to the browser. The point is checked against it before the
    /// action goes out.
    #[serde(default, skip_serializing)]
    pub label: String,
    /// What the model said this click does beyond the click. Never sent to the browser.
    #[serde(default, skip_serializing)]
    pub commit: Commit,
    /// What the screen should show once this action has run, in the model's words. A batch
    /// ends here and the screen is checked against it. Empty means no check.
    #[serde(default, skip_serializing)]
    pub check: String,
    /// The node of the page map the action acts on, in DOM mode: the browser measures it again
    /// just before acting and finds it anew by role and name when its number has gone stale.
    /// The point is then only a hint of where it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    /// Set by the harness on every action of a batch but the first: when the page changed its
    /// structure under the action before (a section added, a field shown or hidden, a list
    /// opened), the browser stops there and reports the rest as held, since the controls they
    /// name may be redrawn or gone. The harness finds them again on a fresh look and sends them on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hold_on_change: bool,
    /// Set by the harness when it sends a click that commits (goes on to the next step, sends, makes an account):
    /// the browser gives the page time to start answering before it waits for it, so that the look that follows
    /// shows the page the click led to and not the one it left.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub commits: bool,
    /// A click named by what the model called its control and no number, for a control the map
    /// of the look does not hold yet (the option of a list the click before it opens). It is
    /// bound to a node on the look it runs on (`anchor.rs`); never sent to the browser.
    #[serde(default, skip_serializing)]
    pub deferred: bool,
    /// For a choose: the kind of the control the nearest action before it took hold of
    /// (`PageNode::sig`), for what the run learns of that kind (`recipes.rs`). Never sent.
    #[serde(default, skip_serializing)]
    pub recipe_sig: String,
    /// For a click named by words: the part of the page the model said the control is in ("Work
    /// Experience 2"), as the map names it. A control that is in that part is the one meant, and
    /// one that is not there yet is waited for. Never sent.
    #[serde(default, skip_serializing)]
    pub within: String,
    /// Set on each action a `fill` was spread into (`model::entries`): the control is to end up holding what the action
    /// says, whatever that takes, and one that does not take it holds nothing else up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<Entry>,
}

/// What makes an action one entry of a `fill`: the harness's own single action for one of the controls the fill names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The id of the fill (`s1a2`), which all its entries share.
    pub of: String,
    /// For a control that is on or off (a box, a radio, a switch, a button that stays pressed): which it is to be. A click
    /// flips such a control; an entry sets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// The value is given anew also where the control shows it already: the page refused the form for want of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub anew: bool,
}

/// A node of the page map named by an action: its number on the map the model was shown, and
/// what that map said it was, for finding it again on a page that was redrawn since.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub id: u32,
    pub role: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub frame: u32,
    /// The labelled part of the page the node sits in, when the page has twins of it (a checkbox
    /// in each of three jobs): what finds it again by more than its role and name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    /// Its place among its twins in that section, from 1; 0 when it has none there.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub nth: u32,
    /// Where a link leads, as the map says; empty for what is no link. It is for who judges the action before it
    /// runs: what a link does may show in its address when its name is in a language they have no words for.
    #[serde(skip)]
    pub href: String,
}

impl Target {
    /// What names the node across two maps, which number it differently: its role, name, section
    /// and place. Two targets with the same identity are the same control of the page.
    pub fn identity(&self) -> String {
        format!("{} {:?} {} #{}", self.role, self.name, self.section, self.nth)
    }

    /// The node as the model is told it, for a note: `checkbox "I currently work here" in "Work Experience 2"`.
    pub fn describe(&self) -> String {
        let mut text = if self.name.is_empty() { self.role.clone() } else { format!("{} {:?}", self.role, self.name) };
        if !self.section.is_empty() {
            text.push_str(&format!(" in {:?}", self.section));
        }
        if self.nth > 0 {
            text.push_str(&format!(" #{}", self.nth));
        }
        text
    }
}

impl Action {
    /// An action with no survey placement and nothing said about it.
    pub fn new(id: impl Into<String>, kind: Kind) -> Self {
        Action {
            id: id.into(),
            kind,
            scroll_to: None,
            page_height: 0.0,
            zone: 0,
            label: String::new(),
            commit: Commit::None,
            check: String::new(),
            target: None,
            hold_on_change: false,
            commits: false,
            deferred: false,
            recipe_sig: String::new(),
            within: String::new(),
            entry: None,
        }
    }

    /// The point the action acts at, when it has one.
    pub fn point(&self) -> Option<Point> {
        self.kind.point()
    }

    /// Whether the browser itself shows that the action did what it was for (`Kind::proves_itself`). What a fill put into
    /// a control is read back from it, whatever kind of action brought it there.
    pub fn proves_itself(&self) -> bool {
        self.entry.is_some() || self.kind.proves_itself()
    }

    /// Whether that proof is one the browser reads back and can fail to bring (`Kind::needs_proof`).
    pub fn needs_proof(&self) -> bool {
        self.entry.is_some() || self.kind.needs_proof()
    }
}

/// A point of the page, in screenshot pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}


/// Whether a batch needs no check of the model's to be followed by the rest of the plan: each of its actions is
/// proved by the browser (`Action::proves_itself`), or is the click that opens the list the choose after it picks in
/// (a list that did not open fails the choose), or that brings what the fill after it fills in.
pub fn batch_proves_itself(actions: &[Action]) -> bool {
    !actions.is_empty()
        && actions.iter().enumerate().all(|(at, action)| {
            action.proves_itself()
                || (matches!(action.kind, Kind::Click { .. })
                    && action.commit == Commit::None
                    && actions.get(at + 1).is_some_and(|next| next.entry.is_some() || matches!(next.kind, Kind::Choose { .. })))
        })
}

/// What a click does beyond the click, in the model's judgment of the screen. The kinds that
/// commit something beyond the page are the gate's to let out, as the person allows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Commit {
    /// An ordinary click.
    #[default]
    None,
    /// Goes on to another page or step of the same task.
    Next,
    /// Sends or submits to someone: an application, a message, an order.
    Send,
    Pay,
    /// Publishes where others see it.
    Post,
    Delete,
    CreateAccount,
    /// Ticks or presses what agrees, certifies, consents or signs in the person's name.
    Attest,
}

impl Commit {
    /// The kind of action that cannot be taken back the click is, when it is one.
    pub fn irreversible(self) -> Option<Irreversible> {
        match self {
            Commit::Send => Some(Irreversible::Send),
            Commit::Pay => Some(Irreversible::Pay),
            Commit::Post => Some(Irreversible::Post),
            Commit::Delete => Some(Irreversible::Delete),
            Commit::CreateAccount => Some(Irreversible::CreateAccount),
            Commit::Attest => Some(Irreversible::Attest),
            Commit::None | Commit::Next => None,
        }
    }
}

/// Gives the actions without a point (typing, keys, scrolls, waits) the zone of the action before
/// them, and the ones before the first point the first zone, so a zone's photo is taken once its
/// typing is done too. Changes nothing when no action has a zone.
pub fn inherit_zones(actions: &mut [Action]) {
    let Some(first) = actions.iter().map(|a| a.zone).find(|zone| *zone > 0) else { return };
    let mut current = first;
    for action in actions {
        if action.zone > 0 {
            current = action.zone;
        } else {
            action.zone = current;
        }
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[cfg(test)]
mod tests;
