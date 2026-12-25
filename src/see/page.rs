//! The page map: what the browser knows of the page, as a list of lines the model can read
//! without a picture. It is the material of DOM mode, the second way the harness sees a page.
//!
//! The browser builds the map with the harness's page script (`SCRIPT`), which every platform
//! runs in an isolated world of the page, and sends it with the observation: the script's
//! snapshot is an `Observation` as it comes. A map is a flat, depth-first list of nodes, each with a
//! role, a name, its live state, and its box in page coordinates (CSS pixels from the top left
//! of the document, the frame's offset already added). Nodes are numbered from 1 in the order
//! they are listed; in DOM mode the model names a node by that number, never by a point.
//!
//! The map is written for the model in two parts: the part of the page in view, one line per
//! node with its box, and a minimap of the rest, one line per screen's worth of page, so a long
//! page costs a few lines until the model scrolls to it. The whole stays under a budget.
//!
//! In stage 1 the map is only built and written to the trace; the model still sees screenshots.

/// The page script (docs/agent-core.md H3.1 in the app): one function of an operation and its arguments,
/// `(SCRIPT)("snapshot", null)`, that every platform runs in an isolated world of the page (CDP `Runtime.evaluate` on
/// Sid's desktop, a content world of WebKit's on the iPhone). Its operations read the page (`snapshot`, `measure`,
/// `read`), find or work its controls (`target`, `cursor`, `scroll`, `choose`, `paste`, `file_control`, `fill`), wait until it
/// is at rest (`rest`), find its forms for the person's private details (`forms`, `form_field`), and give it the events of a
/// person's input where the platform has no real input (`input`, H4.4). It is the function of `page.js`
/// with the script-event input of `page_input.js`, the frames of other sites of `page_frames.js`, the script page API of
/// `page_eval.js`, the search for words of `page_find.js`, the events of `page_events.js`, the filling in of a form of
/// `page_fill.js`, the choosing in a list of `page_choose.js`, the page's rest of `page_rest.js`, where a control is pressed of
/// `page_press.js`, what no model reads of a page of `page_private.js` and the forms of a page of `page_forms.js` it calls, put
/// together here as `page_script.mjs` puts them together for their tests (`node --test`).
pub const SCRIPT: &str = concat!(
    "((input, frames, evalPage, findWords, events, fillIn, chooseIn, resting, press, privacy, formsOf) => ",
    include_str!("page.js"),
    ")(",
    include_str!("page_input.js"),
    ", ",
    include_str!("page_frames.js"),
    ", ",
    include_str!("page_eval.js"),
    ", ",
    include_str!("page_find.js"),
    ", ",
    include_str!("page_events.js"),
    ", ",
    include_str!("page_fill.js"),
    ", ",
    include_str!("page_choose.js"),
    ", ",
    include_str!("page_rest.js"),
    ", ",
    include_str!("page_press.js"),
    ", ",
    include_str!("page_private.js"),
    ", ",
    include_str!("page_forms.js"),
    ")"
);

/// Whether an operation of the page script answers with a promise, which the platform has to wait for (CDP's `awaitPromise`).
pub fn answers_later(operation: &str) -> bool {
    matches!(operation, "paste" | "fill" | "rest")
}

mod panes;
mod presentation;
mod written;
pub use written::Written;

use serde::{Deserialize, Serialize};

use crate::observe::Viewport;

/// The most bytes a map's text takes by default.
pub const BUDGET: usize = 64 * 1024;
/// The most minimap lines kept when the text is over budget.
const MIN_MINIMAP_LINES: usize = 4;
/// The most names one minimap line quotes.
const MINIMAP_NAMES: usize = 4;
const MINIMAP_HEADINGS: usize = 2;
const MINIMAP_NAME_CHARS: usize = 40;
const MINIMAP_HEADING_CHARS: usize = 60;
/// Deeper nesting than this is drawn at this depth: the indentation says enough.
const MAX_INDENT: u32 = 8;
/// A run of blocks of the same shape (the cards of a list of results) is folded once it has
/// this many: the first `FULL_BLOCKS` keep their lines, the rest get one line each.
const FOLD_AFTER: usize = 4;
const FULL_BLOCKS: usize = 2;
/// The longest shape of block looked for in a run of nodes with no list round them.
const MAX_PERIOD: usize = 16;
/// The most text lines a folded block keeps (a price, a rating).
const FOLDED_TEXTS: usize = 2;
/// The most characters of a control's value a folded block keeps.
const FOLDED_VALUE_CHARS: usize = 60;
/// The states that say a control is set: what the page has chosen. A block that holds such a control is never folded,
/// since a folded line keeps the state of its first control only: a row of options folded two by two hid which one
/// was chosen, and a run read the choice off the picture instead, wrongly.
const SET_STATES: &[&str] = &["checked", "selected", "pressed"];

/// The roles of a table's parts: each cell holds data of its own, never a repeat of the one
/// before, so a table's rows and cells are never folded however alike their shapes.
const TABLE_ROLES: &[&str] = &["table", "grid", "row", "rowgroup", "cell", "gridcell", "columnheader", "rowheader"];

/// The roles of the parts of a page that frame it (header, navigation, footer): the controls inside them are not named as
/// sections of the page, and are not reported as unreadable. Whether a page is still loading is the decision model's to say
/// (`Agent::page_loading`), never read off what these hold.
const CHROME_ROLES: &[&str] = &["banner", "navigation", "contentinfo"];

/// The roles a person acts on.
const CONTROL_ROLES: &[&str] = &[
    "link", "button", "textbox", "searchbox", "combobox", "checkbox", "radio", "menuitem", "menuitemcheckbox", "menuitemradio", "tab", "option", "switch", "slider", "spinbutton", "listbox", "treeitem", "menubutton",
    "disclosure", "clickable", "frame", SEEN,
];

/// The input types one types no words into.
pub const NOT_TYPED: &[&str] = &["checkbox", "radio", "button", "submit", "reset", "image", "file", "range", "color", "hidden"];
/// The roles of what one types words into, for a field that is no input.
const WORD_ROLES: &[&str] = &["textbox", "searchbox", "spinbutton"];

/// The role of a line of words the browser read off the picture of the screen where the map has no node for them:
/// the rows of a list the page draws over itself, words drawn in an image. It is numbered like a control and a click
/// on it is a click where its words are, but it has no state and no value, and it is only the screen: it is listed
/// apart from the page's own nodes, and does not count as what the page holds.
pub const SEEN: &str = "seen";

/// The heading of the lines read off the screen.
const SEEN_HEADER: &str = "SEEN ON THE SCREEN (read off the picture, where the map has no node; click one by its number)";

/// The page as the browser reports it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageMap {
    /// Depth first. A node has its number for as long as the page holds it (`page.js`): on a page just loaded they count up from 1 in this
    /// order, and what comes later has a higher one, wherever it stands.
    #[serde(default)]
    pub nodes: Vec<PageNode>,
}

/// One line of the map.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageNode {
    pub id: u32,
    /// `text` for plain text; otherwise the control's or landmark's role as the browser names
    /// it (`button`, `link`, `textbox`, `heading`, `radiogroup`, `clickable` for a part of the
    /// page that is pressed but has no role, `frame` for an embedded page).
    pub role: String,
    /// The name the browser computed: its label, its `alt`, its `aria-label`, or its text.
    #[serde(default)]
    pub name: String,
    pub depth: u32,
    /// The box in page coordinates (CSS pixels from the document's top left).
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Which embedded page the node is in: 0 for the page itself.
    #[serde(default)]
    pub frame: u32,
    /// The live state: `checked`, `selected`, `expanded`, `disabled`, `required`, `invalid`,
    /// `focused`, `level=2`, ...
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
    /// What a control holds: the text typed, the option chosen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// An input's type when it is not plain text (`email`, `search`, `file`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// What a control that takes files says it takes, as the page wrote it (`.pdf,.docx`), and whether it takes several.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub takes: String,
    /// Readable class tokens, only on a node with no name of its own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub href: String,
    /// What tells the node from the controls that look like it, as the model reads it after the
    /// name (`in "Work Experience 2" #2`): set by `PageMap::annotate`, never sent or kept.
    #[serde(skip)]
    pub scope: String,
    /// A control the browser could read nothing from: no name, no value, no text, nothing it
    /// holds (a part of the page that is pressed and draws its content some way the page does
    /// not describe). What it shows is only in the picture.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub opaque: bool,
    /// What kind of control this is, by structure only (its role, its input's type, which popup
    /// attributes it carries), as the browser reads it: what a run learns of one control serves
    /// the others of its kind (`recipes.rs`). Never shown to the model.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sig: String,
    /// For a part of the page that scrolls on its own (a list beside a map, a panel): where it stands. Its line says
    /// `scrolls 600-1300 of 3400`, so that a scroll is aimed at it, by its number, and not at the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll: Option<Scrolls>,
    /// A field one signs in with, as the page itself marks it: a password box, or one for a code that is sent once. What a wait for the
    /// person's own hand goes by (`run/by_hand.rs`). Never shown to the model.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
    /// Whether a field shows something private in letters: a password box the page shows open, or one the run typed a detail of the
    /// person's into. What it holds is told to no model, and it is painted over in the pictures (`person/secrets/fields.rs`). False for one
    /// that held such a detail and does not any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub veiled: Option<bool>,
}

/// Where a part of the page that scrolls on its own stands, in CSS pixels: the top of what shows, how much shows, and
/// its whole height; and the words that name it (its `aria-label`), for a `pane` line, which has no name of its own so
/// that it labels no section of what it holds (`identities`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scrolls {
    pub top: f64,
    pub view: f64,
    pub height: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

impl PageMap {
    /// A page read out of sight as the model reads it: its nodes in order, each with its role,
    /// its words and its state, without numbers or boxes, since nothing on it is acted on from
    /// here; nodes with no words of their own (a list round its items) are left out. Within
    /// `budget` bytes, then a line saying the rest did not fit.
    pub fn reading_text(&self, budget: usize) -> String {
        let mut out = String::new();
        for node in self.nodes.iter().filter(|node| !node.name.is_empty() || !node.value.is_empty()) {
            let line = node.plain_line();
            if out.len() + line.len() + 1 > budget {
                out.push_str("(the rest of the page did not fit)\n");
                break;
            }
            out.push_str(&line);
            out.push('\n');
        }
        out
    }

    /// A page read out of sight as the history keeps it past a fold (`kept`): the lines of `reading_text` without the page's frame,
    /// its header, navigation and footer (`CHROME_ROLES`) and all they hold, within `budget` bytes. A page with no frame is read whole.
    pub fn content_text(&self, budget: usize) -> String {
        let mut out = String::new();
        let mut frame: Option<u32> = None;
        for node in &self.nodes {
            if let Some(depth) = frame {
                if node.depth > depth {
                    continue;
                }
                frame = None;
            }
            if CHROME_ROLES.contains(&node.role.as_str()) {
                frame = Some(node.depth);
                continue;
            }
            if node.name.is_empty() && node.value.is_empty() {
                continue;
            }
            let line = node.plain_line();
            if out.len() + line.len() + 1 > budget {
                out.push_str("(the rest of the page did not fit)\n");
                break;
            }
            out.push_str(&line);
            out.push('\n');
        }
        out
    }
}

/// One line's words with the spaces squeezed and quotes round it dropped.
pub fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(['"', '“', '”', '\'']).to_string()
}

/// A text as it is compared with the map: lowercase, the map's ellipsis dropped.
pub fn comparable(text: &str) -> String {
    text.to_lowercase().replace('…', "")
}

impl PageNode {
    /// Whether a person acts on the node.
    pub fn is_control(&self) -> bool {
        CONTROL_ROLES.contains(&self.role.as_str())
    }

    pub fn is_text(&self) -> bool {
        self.role == "text"
    }

    /// Whether one types words into it.
    pub fn takes_words(&self) -> bool {
        if self.kind.is_empty() { WORD_ROLES.contains(&self.role.as_str()) } else { !NOT_TYPED.contains(&self.kind.as_str()) }
    }

    /// Whether the node is a line of words read off the screen, which the map has no node for (`SEEN`).
    pub fn is_seen(&self) -> bool {
        self.role == SEEN
    }

    /// Whether the node has no box at all (an option of a closed native list, say).
    fn boxless(&self) -> bool {
        self.w <= 0.0 && self.h <= 0.0
    }

    /// The edge of the view that cuts the node, when one does: a row half below the screen has
    /// its words in the map but not on the screen, which is what the person sees. A node as
    /// tall as the view or taller is not cut, it is the view's surroundings.
    fn cut_by(&self, viewport: &Viewport) -> Option<&'static str> {
        if self.boxless() || self.h >= viewport.height as f64 {
            return None;
        }
        let (top, bottom) = (viewport.scroll_y, viewport.scroll_y + viewport.height as f64);
        if self.y < top && self.y + self.h > top {
            Some("top")
        } else if self.y < bottom && self.y + self.h > bottom {
            Some("bottom")
        } else {
            None
        }
    }

    /// The line the model reads, with a note when the screen cuts the node.
    fn line_in(&self, viewport: &Viewport) -> String {
        match self.cut_by(viewport) {
            Some(edge) => format!("{} (cut off at the screen's {edge})", self.line()),
            None => self.line(),
        }
    }

    /// The node's line on a page read out of sight: role, words, value and states, no number.
    pub(crate) fn plain_line(&self) -> String {
        if self.is_text() {
            return format!("{}\"{}\"", indent(self.depth), self.name);
        }
        let mut parts = vec![self.role.clone()];
        if !self.name.is_empty() {
            parts.push(format!("\"{}\"", self.name));
        }
        if let Some(destination) = self.destination() {
            parts.push(format!("href={destination}"));
        }
        if !self.value.is_empty() {
            parts.push(format!("value=\"{}\"", self.value));
        }
        let states: Vec<&str> = self.states.iter().map(String::as_str).filter(|state| *state != "focused").collect();
        if !states.is_empty() {
            parts.push(states.join(" "));
        }
        format!("{}{}", indent(self.depth), parts.join(" "))
    }

    // Keep link targets in both the interactive map and the readers' plain text.
    fn destination(&self) -> Option<url::Url> {
        if self.href.is_empty() || self.href == self.name { return None; }
        let url = url::Url::parse(&self.href).ok()?;
        if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty()
            || url.password().is_some() || url.fragment().is_some_and(|s| s.contains('='))
            || url.query_pairs().any(|(k,_)| ["token","auth","signature","credential","password","session","code","key","secret"]
                .iter().any(|s| k.to_ascii_lowercase().contains(s))) { return None; }
        Some(url)
    }

    /// The line the model reads. Text has no number, since it is not acted on.
    fn line(&self) -> String {
        let place = if self.is_text() || self.boxless() { String::new() } else { format!(" @{:.0},{:.0} {:.0}x{:.0}", self.x, self.y, self.w, self.h) };
        format!("{}{}{place}", indent(self.depth), self.said(&self.states))
    }

    /// What the line says of the node, with these of its states: all but where it stands.
    fn said(&self, states: &[String]) -> String {
        if self.is_text() {
            return format!("\"{}\"", self.name);
        }
        let mut parts = vec![format!("{}[{}]", self.role, self.id)];
        if !self.name.is_empty() {
            parts.push(format!("\"{}\"", self.name));
        }
        if let Some(destination) = self.destination() {
            parts.push(format!("href={destination}"));
        }
        if !self.scope.is_empty() {
            parts.push(self.scope.clone());
        }
        if self.opaque {
            parts.push("unreadable".to_string());
        }
        if !self.kind.is_empty() {
            parts.push(format!("type={}", self.kind));
        }
        if !self.takes.is_empty() {
            parts.push(format!("takes {}", self.takes));
        }
        if !self.value.is_empty() {
            parts.push(format!("value=\"{}\"", self.value));
        }
        if !states.is_empty() {
            parts.push(states.join(" "));
        }
        if !self.hint.is_empty() {
            parts.push(format!("class={}", self.hint));
        }
        if let Some(scroll) = &self.scroll {
            let mut text = format!("scrolls {:.0}-{:.0} of {:.0}", scroll.top, (scroll.top + scroll.view).min(scroll.height), scroll.height);
            if !scroll.label.is_empty() {
                text.push_str(&format!(" (\"{}\")", scroll.label));
            }
            parts.push(text);
        }
        parts.join(" ")
    }
}

fn indent(depth: u32) -> String {
    "  ".repeat(depth.min(MAX_INDENT) as usize)
}

/// One screen's worth of the page outside the view, summed up.
#[derive(Default)]
struct Band {
    controls: usize,
    headings: Vec<String>,
    names: Vec<String>,
}

/// What tells a node from the nodes that look like it: the labelled parts of the page it sits in,
/// and its place among its twins there. A page of repeated sections (three jobs, two addresses) has
/// the same control in each, with the same role and name, and only these say which is meant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// The names of the labelled parts the node sits in, the outermost first, the nearest two:
    /// `Work Experience 2 > From`. Empty when it sits in none.
    pub section: String,
    /// Its place among the nodes with the same role, name and section, from 1; 0 when it is the
    /// only one there.
    pub nth: u32,
    /// How many controls of the page have its role and name; 0 for what is not a control.
    pub alike: usize,
}

impl Identity {
    /// The section and place a reference to the node carries, which is empty for a control with no
    /// twins on the page. A control with twins names its section, and its place there; one with
    /// twins that stands in no labelled part names that, by its place among the others that do not,
    /// so that "the first of the boxes outside every section" is not read as "any of them".
    pub fn placed(&self) -> (String, u32) {
        if self.alike < 2 {
            return (String::new(), 0);
        }
        (self.section.clone(), if self.section.is_empty() { self.nth.max(1) } else { self.nth })
    }
}

/// The most nearest-ancestor names a section holds.
const SECTION_NAMES: usize = 2;
/// The most characters of one name in a section.
const SECTION_NAME_CHARS: usize = 40;

#[cfg(test)]
mod tests;
