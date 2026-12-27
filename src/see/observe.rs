//! What the browser reports at each step: the screenshot, the viewport, the page, the results of
//! the last actions, and what has focus.
//!
//! The harness is image based. The model measures every point in the screenshot it is shown, so
//! the screenshot and the viewport it describes must agree; `run` checks that before a step. A
//! browser that can also describe the page as a map of its controls sends that beside the
//! screenshot (`page`), the material of DOM mode.
//! Field names serialize in camelCase so a browser side written against Sid's extension
//! protocol can talk to this harness unchanged.

use serde::{Deserialize, Serialize};

use crate::page::PageMap;

/// One look at the page, sent by the browser before each step.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    /// A data URL (`image/jpeg` or `image/png`) of the visible page.
    pub screenshot: String,
    pub url: String,
    pub title: String,
    pub viewport: Viewport,
    /// The focused control, when the page has one. The one thing read from the page rather than
    /// the picture: it tells whether a click reached its control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<Focus>,
    /// Things the screenshot cannot show: a dialog the browser closed, a file that downloaded,
    /// a tab the page opened.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The whole page as screenshots from top to bottom, each at its own scroll position. Sent
    /// on the first look of a page and when the model asks; the model plans the whole page from
    /// it. Empty on an ordinary look.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub survey: Vec<SurveyScreen>,
    /// The photos of the zones of the plan just carried out, each taken when the last action of
    /// its zone was done; the zone is the survey screen the actions were measured on. A browser
    /// that can send a photo while the batch still runs hands it to `Agent::receive_shot`
    /// instead, so its review runs meanwhile.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zone_shots: Vec<ZoneShot>,
    /// What became of the actions sent at the step before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ActionResult>,
    /// The page as the browser knows it, for DOM mode (`page.rs`): sent by a browser that can
    /// build it, absent from one that cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageMap>,
    /// The pages a `read_pages` action read out of sight since the last look, each with its
    /// map: the page in view stays the one above.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages_read: Vec<ReadPage>,
    /// The state of the picture of this look, as the browser took it: whether the page was visible and focused, how
    /// long the picture took, and `rafMs`, the time to the animation frame before it (a page the engine throttles does not tick, so
    /// a picture of it may not be live). Only for the run's log of frames (`frames.jsonl`); nothing in a decision reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<serde_json::Value>,
    /// How far the browser says the page has come at this look (`PageLoad`). A browser that cannot tell sends none, and so does one
    /// for a page the question does not arise on (its own blank page, a document that does not paint).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<PageLoad>,
    /// The run's tabs, when it has more than one: which one this look is of and what the others are
    /// doing (`TabInfo`). The runner's desk fills it; a run in one tab has none, and the model is told
    /// nothing of tabs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<TabInfo>,
    /// Every field of the page the page itself marks as required, with whether it holds an
    /// answer now, as the browser reads it from the page (a value in a box, a chosen option in a
    /// list the page draws, a ticked box). A browser that cannot tell sends none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required: Vec<RequiredField>,
    /// The browser's own back, forward and loading buttons. Absent when the browser cannot say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<Shell>,
}

/// What the browser's own buttons can do at this look.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shell {
    #[serde(default)]
    pub can_go_back: bool,
    #[serde(default)]
    pub can_go_forward: bool,
    #[serde(default)]
    pub loading: bool,
}

/// What the browser reports of its own work on the page: facts it knows because it does the work (`PageLoadWatch.swift`), never read
/// off what the page holds, and typed as such. They say when a page may be looked at. What a page that has drawn means, whether a
/// spinner is all it shows, stays the decision model's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLoad {
    /// Whether the page has drawn text or a picture (the browser's first contentful paint). A look at a page that has not is held by
    /// the browser, so false here means it came to nothing in all that time.
    #[serde(default)]
    pub drawn: bool,
    /// How long the browser held this look for the page to draw, in milliseconds.
    #[serde(default)]
    pub held_ms: u64,
    /// The page's requests of any host still open, as far as the browser has seen them.
    #[serde(default)]
    pub open: u32,
    /// Whether the first burst of the page's requests is over.
    #[serde(default)]
    pub idle: bool,
    /// The page was at rest when it was looked at, by all that it and the browser know (`browse/rest.rs`): its document has come,
    /// nothing on it moves, and nothing it asked for is still to come.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub at_rest: bool,
    /// The browser had nothing left to do for the page when it let the look go, rather than running out of time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stalled: bool,
    /// What the browser knows of why nothing was drawn, in a few words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// The stages of the document with their seconds, for the run's log of page loads (`loads.jsonl`) only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<String>,
}

impl PageLoad {
    /// What the browser's report adds to a question about the page, as a line of its own; nothing when it adds nothing.
    pub fn in_words(&self) -> String {
        if !self.drawn {
            format!("\nThe browser itself reports: the page has drawn no text or picture of its own ({}).", self.why)
        } else if !self.idle && self.open > 0 {
            format!("\nThe browser itself reports: the page has drawn, and {} of its requests are still open.", self.open)
        } else if !self.idle {
            "\nThe document is still loading. Wait for its controls to be ready.".into()
        } else {
            String::new()
        }
    }
}

/// One field the page marks as required.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequiredField {
    /// Its label as the page writes it, without the required mark.
    pub label: String,
    /// Whether it holds an answer.
    #[serde(default)]
    pub answered: bool,
    /// True for a field the page does not mark as required.
    #[serde(default)]
    pub optional: bool,
    /// True for a list the page draws itself (a box that opens its own menu): the browser
    /// cannot read its answer from a value, only the words its box shows (`box_text`), and the
    /// harness has a decision model judge from them whether it holds one.
    #[serde(default)]
    pub drawn: bool,
    /// Everything the field's box shows, as one line of text: its label, the option it shows or
    /// the prompt that asks for one, a message about it. Only for a drawn list.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub box_text: String,
    /// The text typed in the list's own input, if any.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub typed: String,
    /// Set by the harness: nobody could judge whether the list holds an answer (no decision
    /// model, or it did not answer), so the field is neither empty nor answered.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsure: bool,
    /// Where it is, in page pixels from the page's top.
    #[serde(default)]
    pub y: f64,
    /// The form it belongs to, as the browser names it for this look (its id or name, else its place among the page's
    /// forms); empty for a field in no form, and from a browser that does not say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub form: String,
}

impl RequiredField {
    /// Whether the page marks it as required and it holds no answer.
    pub fn empty_required(&self) -> bool {
        !self.optional && !self.answered && !self.unsure && !self.label.trim().is_empty()
    }
}

impl Observation {
    /// The labels of the required fields that hold no answer.
    pub fn required_empty(&self) -> Vec<&str> {
        self.required.iter().filter(|f| f.empty_required()).map(|f| f.label.as_str()).collect()
    }

    /// What the answered lists the page draws show, as (label, the words of their box).
    pub fn drawn_shown(&self) -> Vec<(&str, &str)> {
        self.required.iter().filter(|f| f.drawn && f.answered && !f.box_text.is_empty()).map(|f| (f.label.as_str(), f.box_text.as_str())).collect()
    }

    /// The labels of the optional fields that hold no answer.
    pub fn optional_empty(&self) -> Vec<&str> {
        self.required.iter().filter(|f| f.optional && !f.answered && !f.unsure && !f.label.trim().is_empty()).map(|f| f.label.as_str()).collect()
    }
}

/// One tab of the run, as the model is told of it (`Observation::tabs`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    /// The number the model names the tab by in `switch_tab`, `close_tab` and `park_tab`. It stays with the
    /// tab for the whole run.
    pub number: u32,
    pub title: String,
    pub url: String,
    pub state: TabState,
    /// The number of the tab this one was opened from, when a page of the run opened it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
}

/// What a tab of the run is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabState {
    /// The tab the run is in: the look is of it.
    #[default]
    Here,
    /// A tab opened from this one has the run, which means to come back.
    Waiting,
    /// Left open for the person: nobody drives it, and the run does not mean to come back to it.
    Parked,
    /// Opened alongside, and still loading.
    Loading,
    /// Opened alongside, loaded, and not looked at yet.
    Ready,
    /// Opened alongside, loaded, and its map came with an earlier look.
    Read,
    /// Open, as the run left it when it went to another tab.
    Left,
}

/// How the browser's note of the time begins, which is on every look: it says nothing of the page.
pub const CLOCK_NOTE: &str = "Run started at ";

impl Observation {
    /// What the browser has to say with this look, the time apart.
    pub fn said(&self) -> impl Iterator<Item = &String> {
        self.notes.iter().filter(|note| !note.starts_with(CLOCK_NOTE))
    }

    /// The number of the tab this look is of, when the run has more than one.
    pub fn tab_here(&self) -> Option<u32> {
        self.tabs.iter().find(|tab| tab.state == TabState::Here).map(|tab| tab.number)
    }
}

/// A page read out of sight, in a tab of its own that was closed once it was mapped.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPage {
    /// A checked row for the coordinator. Keep the unmodified page alongside it for evidence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub extracted: String,
    /// The address asked for, and the one the page ended on.
    #[serde(default)]
    pub asked: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageMap>,
    /// The words of a page read as a document rather than mapped (a PDF, a page fetched as text by
    /// `read_document`): the model reads them as they are, and a quote from them is looked up in them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Why the page could not be read, or what held it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl ReadPage {
    /// Whether anything was read: a map, or words.
    pub fn was_read(&self) -> bool {
        self.page.is_some() || !self.text.is_empty()
    }
}

/// A URL without its fragment: the page, whatever part of it the address points into.
pub fn without_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

/// The window onto the page, in screenshot pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    /// The page's scroll offset.
    pub scroll_x: f64,
    pub scroll_y: f64,
    /// The page's whole size. With the scroll offset, it says how much page lies off screen.
    pub page_width: f64,
    pub page_height: f64,
}

impl Viewport {
    /// Whether the viewport can hold a screenshot at all.
    pub fn has_size(&self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// The control that has focus, as the page describes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Focus {
    /// The element's tag (`input`, `select`, `textarea`, `button`, ...).
    pub tag: String,
    /// The input's type (`text`, `checkbox`, `file`, ...), when it has one.
    #[serde(default, rename = "type", skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    /// The options of a native select, as text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiple: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// The page's own validation message for the control, when it shows one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub invalid: String,
    /// It shows something private in letters (`PageNode::veiled`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub veiled: bool,
    /// The control's box in page coordinates, as the page map gives them: what ties the focused
    /// control to its node when the map's own `focused` state lags or is missing (a code in eight
    /// boxes, a control a framework draws). Not given for a control inside an embedded frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<f64>,
}

/// How far apart, in pixels, two boxes may be and still be the same control: the map rounds its
/// boxes, the page does not.
const SAME_BOX_PIXELS: f64 = 3.0;

impl Focus {
    /// Whether the focused control is the one the node stands for: the same box.
    pub fn is_at(&self, node: &crate::page::PageNode) -> bool {
        match (self.x, self.y, self.w, self.h) {
            (Some(x), Some(y), Some(w), Some(h)) => {
                (x - node.x).abs() <= SAME_BOX_PIXELS && (y - node.y).abs() <= SAME_BOX_PIXELS && (w - node.w).abs() <= SAME_BOX_PIXELS && (h - node.h).abs() <= SAME_BOX_PIXELS
            }
            _ => false,
        }
    }

    /// Whether the focused control lies wholly apart from the node: its box is known and shares
    /// no area with the node's. A control drawn inside another (a field in its wrapper) overlaps
    /// it and is not apart; a focus with no box says nothing.
    pub fn is_apart_from(&self, node: &crate::page::PageNode) -> bool {
        let (Some(x), Some(y), Some(w), Some(h)) = (self.x, self.y, self.w, self.h) else { return false };
        node.w > 0.0 && node.h > 0.0 && (x + w <= node.x || node.x + node.w <= x || y + h <= node.y || node.y + node.h <= y)
    }
}

/// One screen of a survey: the page at one scroll position.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyScreen {
    pub screenshot: String,
    pub scroll_y: f64,
}

/// The photo of a zone of a plan, taken when its last action was done: the zone's number and
/// where the page was scrolled to (screenshot pixels).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoneShot {
    pub zone: u32,
    pub screenshot: String,
    pub scroll_y: f64,
}

/// What became of one action.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionResult {
    /// The id of the action, as the plan named it.
    pub id: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// Something the action set off that a screenshot cannot show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened: Option<Opened>,
    /// The action reached no control (typing or a key with nothing focused). The rest of the
    /// batch went on, so the plan is not given up for it; the field it was for stays open.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreached: bool,
    /// What the action did to the page's structure, when it did: controls added or removed, a list
    /// opened (`the page changed: 9 added (heading "Work Experience 2"), 0 removed`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub effect: String,
    /// The action did not run: the page changed its structure under the action before it, and the
    /// browser held the rest of the batch (`Action::hold_on_change`). Not a failure.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// The action was not sent: an action before it in the batch failed, a tab opened, or the page changed under the batch. Not a failure of
    /// its own, and set by the browser, so that no word of its message says it. With `ok`, there was nothing to do: a fill found the
    /// control holding what it was to hold.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    /// For a choose: how the option was picked (`native`, `list`, `type`, `enter`; `screen` when the
    /// row was read off the screen because the page names none, `level` when rows were opened on the
    /// way down), for what the run learns of the control (`recipes.rs`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rung: String,
    /// For a choose that failed: what would have let it go on (`enter`: the field may search when
    /// Enter is pressed, which the browser did not press in a field of a form; `pick`: the click
    /// took the list down a level, and the item is one of the rows that came, which the model clicks).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub needs: String,
    /// For a choose: the label of the control it acted on, as the page names it, so that a pick that
    /// never took can be told apart from the one that did on another control.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub control: String,
    /// The browser read back from the page that the action took (a file control holds the file, a dropdown shows
    /// the option, a field holds the pick). A batch the model put no check on goes on when every action of it that
    /// the browser proves brought its proof (`Kind::proves_itself`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub proved: bool,
    /// How long the browser took over the action, in milliseconds, for the trace: where a run's time
    /// goes is read from it.
    #[serde(default, skip_serializing_if = "is_zero_ms")]
    pub ms: u64,
    /// Where those milliseconds went, by step of the browser's work on the action (`locate`, `before`, `do`,
    /// `after`, `structure`), so that the cost of a click is read from the trace and not guessed.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub phases: std::collections::BTreeMap<String, u64>,
}

fn is_zero_ms(ms: &u64) -> bool {
    *ms == 0
}

/// What a click can open outside the page's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opened {
    /// The browser's file picker. The browser side intercepts it; the harness answers with the
    /// file to upload.
    FilePicker,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::PageNode;

    #[test]
    fn the_focus_the_app_reports_carries_its_box_when_it_has_one_and_an_older_app_has_none() {
        let with: Focus = serde_json::from_str(r#"{"tag":"input","type":"text","label":"","x":486,"y":5898,"w":50,"h":60}"#).unwrap();
        assert_eq!((with.x, with.y, with.w, with.h), (Some(486.0), Some(5898.0), Some(50.0), Some(60.0)));
        let node = PageNode { x: 486.0, y: 5898.0, w: 50.0, h: 60.0, ..Default::default() };
        // The map rounds its boxes and the page does not: a pixel or two apart is the same control.
        assert!(with.is_at(&node) && Focus { x: Some(487.4), ..with.clone() }.is_at(&node));
        assert!(!Focus { x: Some(428.0), ..with.clone() }.is_at(&node) && !with.is_at(&PageNode { w: 90.0, ..node.clone() }));
        // An app that does not say gives no box, and the focus names no node.
        let older: Focus = serde_json::from_str(r#"{"tag":"input","type":"text"}"#).unwrap();
        assert!(older.x.is_none() && !older.is_at(&node));
        // Wholly apart is another thing from not the same box: a box that overlaps the node's is not apart, and no box says nothing.
        assert!(Focus { x: Some(428.0), ..with.clone() }.is_apart_from(&node));
        assert!(!Focus { x: Some(500.0), ..with.clone() }.is_apart_from(&node) && !with.is_apart_from(&node) && !older.is_apart_from(&node));
        assert!(!serde_json::to_string(&older).unwrap().contains("\"x\""), "not written back when absent");
    }
}
