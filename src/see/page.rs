//! The page map: what the browser knows of the page, as a list of lines the model can read
//! without a picture. It is the material of DOM mode, the second way the harness sees a page.
//!
//! The browser builds the map from its own knowledge of the page (in Chromium, the
//! accessibility tree joined with the DOM snapshot) and sends it with the observation. The
//! harness neither knows nor cares how: a map is a flat, depth-first list of nodes, each with a
//! role, a name, its live state, and its box in page coordinates (CSS pixels from the top left
//! of the document, the frame's offset already added). Nodes are numbered from 1 in the order
//! they are listed; in DOM mode the model names a node by that number, never by a point.
//!
//! The map is written for the model in two parts: the part of the page in view, one line per
//! node with its box, and a minimap of the rest, one line per screen's worth of page, so a long
//! page costs a few lines until the model scrolls to it. The whole stays under a budget.
//!
//! In stage 1 the map is only built and written to the trace; the model still sees screenshots.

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
    /// Depth first, numbered from 1 in this order.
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
        if !self.value.is_empty() {
            parts.push(format!("value=\"{}\"", self.value));
        }
        let states: Vec<&str> = self.states.iter().map(String::as_str).filter(|state| *state != "focused").collect();
        if !states.is_empty() {
            parts.push(states.join(" "));
        }
        format!("{}{}", indent(self.depth), parts.join(" "))
    }

    /// The line the model reads. Text has no number, since it is not acted on.
    fn line(&self) -> String {
        if self.is_text() {
            return format!("{}\"{}\"", indent(self.depth), self.name);
        }
        let mut parts = vec![format!("{}[{}]", self.role, self.id)];
        if !self.name.is_empty() {
            parts.push(format!("\"{}\"", self.name));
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
        if !self.value.is_empty() {
            parts.push(format!("value=\"{}\"", self.value));
        }
        if !self.states.is_empty() {
            parts.push(self.states.join(" "));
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
        if !self.boxless() {
            parts.push(format!("@{:.0},{:.0} {:.0}x{:.0}", self.x, self.y, self.w, self.h));
        }
        format!("{}{}", indent(self.depth), parts.join(" "))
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

impl PageMap {
    /// The identity of every node, in the map's order. A labelled part is any node that is not a
    /// control, text or a landmark of the page's frame, and has a name: a group, a list, a dialog.
    pub fn identities(&self) -> Vec<Identity> {
        let norm = |text: &str| text.trim().to_lowercase();
        let mut out: Vec<Identity> = Vec::with_capacity(self.nodes.len());
        // The open ancestors, as (depth, the name when it labels a part of the page).
        let mut open: Vec<(u32, Option<String>)> = Vec::new();
        let mut places: std::collections::HashMap<(String, String, String), u32> = std::collections::HashMap::new();
        let mut alike: std::collections::HashMap<(String, String), usize> = std::collections::HashMap::new();
        for node in &self.nodes {
            while open.last().is_some_and(|(depth, _)| *depth >= node.depth) {
                open.pop();
            }
            let names: Vec<&str> = open.iter().filter_map(|(_, name)| name.as_deref()).collect();
            let section = section_of(&names);
            let place = places.entry((node.role.clone(), norm(&node.name), section.clone())).or_insert(0);
            *place += 1;
            if node.is_control() {
                *alike.entry((node.role.clone(), norm(&node.name))).or_insert(0) += 1;
            }
            out.push(Identity { section, nth: *place, alike: 0 });
            let labels = !node.is_control() && !node.is_text() && !CHROME_ROLES.contains(&node.role.as_str()) && !node.name.trim().is_empty();
            open.push((node.depth, labels.then(|| cut(node.name.trim(), SECTION_NAME_CHARS))));
        }
        for (node, identity) in self.nodes.iter().zip(out.iter_mut()) {
            let twins = places.get(&(node.role.clone(), norm(&node.name), identity.section.clone())).copied().unwrap_or(1);
            if twins == 1 {
                identity.nth = 0;
            }
            if node.is_control() {
                identity.alike = alike.get(&(node.role.clone(), norm(&node.name))).copied().unwrap_or(1);
            }
        }
        out
    }

    /// The identity of the node with this number, with its index in the map.
    pub fn identity(&self, id: u32) -> Option<(usize, Identity)> {
        let at = self.nodes.iter().position(|node| node.id == id)?;
        Some((at, self.identities().swap_remove(at)))
    }

    /// Writes into each control that has twins on the page what tells it from them (`scope`), so
    /// that the map the model reads says `checkbox[56] "I currently work here" in "Work Experience
    /// 2"`, and the model takes the number of the one it means.
    pub fn annotate(&mut self) {
        let identities = self.identities();
        for (node, identity) in self.nodes.iter_mut().zip(identities) {
            node.scope = scope_text(node, &identity);
        }
    }

    /// How many controls the page's own map holds (not the lines read off the screen).
    pub fn controls(&self) -> usize {
        self.nodes.iter().filter(|n| n.is_control() && !n.is_seen()).count()
    }

    /// How many nodes the page's own map holds (not the lines read off the screen): a page that drew little has few.
    pub fn mapped(&self) -> usize {
        self.nodes.iter().filter(|n| !n.is_seen()).count()
    }

    /// For each node, whether it is a landmark of the page's frame or sits inside one.
    fn in_frame(&self) -> Vec<bool> {
        // The open ancestors, as (depth, whether it is part of the frame).
        let mut open: Vec<(u32, bool)> = Vec::new();
        let mut out = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            while open.last().is_some_and(|(depth, _)| *depth >= node.depth) {
                open.pop();
            }
            let chrome = CHROME_ROLES.contains(&node.role.as_str());
            out.push(chrome || open.iter().any(|(_, chrome)| *chrome));
            open.push((node.depth, chrome));
        }
        out
    }

    /// The controls in view that the browser could read nothing from (`PageNode::opaque`), outside
    /// the frame of the page, each as its identity (what `Target::identity` gives it) and number.
    pub fn unreadable_in_view(&self, viewport: &Viewport) -> Vec<(String, u32)> {
        let (top, bottom) = (viewport.scroll_y, viewport.scroll_y + viewport.height as f64);
        let (identities, framed) = (self.identities(), self.in_frame());
        self.nodes
            .iter()
            .zip(identities)
            .zip(framed)
            .filter(|((node, _), framed)| node.opaque && !framed && !node.boxless() && node.y + node.h / 2.0 >= top && node.y + node.h / 2.0 < bottom)
            .map(|((node, identity), _)| {
                let (section, nth) = identity.placed();
                (format!("{} {:?} {} #{}", node.role, node.name, section, nth), node.id)
            })
            .collect()
    }

    /// Where each node lies against the view: on it (a control when its centre is, text when
    /// any of it is), above it or below it. A node with no box follows its parent.
    fn placements(&self, viewport: &Viewport) -> Vec<Place> {
        let top = viewport.scroll_y;
        let bottom = viewport.scroll_y + viewport.height as f64;
        let mut out = Vec::with_capacity(self.nodes.len());
        // The nearest line above at each depth, to find a node's parent.
        let mut parents: Vec<Place> = Vec::new();
        for node in &self.nodes {
            parents.truncate(node.depth as usize);
            let place = if node.boxless() {
                parents.last().copied().unwrap_or(Place::View)
            } else if node.is_text() {
                if node.y + node.h <= top {
                    Place::Above
                } else if node.y >= bottom {
                    Place::Below
                } else {
                    Place::View
                }
            } else {
                let centre = node.y + node.h / 2.0;
                if centre < top {
                    Place::Above
                } else if centre >= bottom {
                    Place::Below
                } else {
                    Place::View
                }
            };
            out.push(place);
            parents.push(place);
        }
        out
    }

    /// The map as the model reads it, within the default budget.
    pub fn text(&self, viewport: &Viewport) -> String {
        self.text_within(viewport, BUDGET)
    }

    /// The map as the model reads it, within `budget` bytes: the view, then the rest of the
    /// page in the same form (BELOW THE SCREEN, then ABOVE THE SCREEN), so a page that fits is
    /// read whole without a scroll and any node of it acted on by number; what does not fit
    /// is summed up in a minimap, one line per screen's worth. Over budget, the lines farthest
    /// from the screen go first (the part above it, then the part below from its far end),
    /// then the text lines of the view from its bottom up, then the minimap is cut short;
    /// controls in view are always kept.
    pub fn text_within(&self, viewport: &Viewport, budget: usize) -> String {
        let places = self.placements(viewport);
        let top = viewport.scroll_y;
        let bottom = viewport.scroll_y + viewport.height as f64;
        let header = format!("VIEW y={top:.0}..{bottom:.0} of {:.0}", viewport.page_height);
        let of = |place: Place| -> Vec<&PageNode> { self.nodes.iter().zip(&places).filter(|(node, p)| **p == place && !node.is_seen()).map(|(node, _)| node).collect() };
        let mut view = fold(&of(Place::View), viewport);
        // What the screen shows that the map has no node for, after the page's own lines of the view, top to bottom.
        let mut on_screen: Vec<&PageNode> = self.nodes.iter().filter(|node| node.is_seen()).collect();
        on_screen.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        let seen: Vec<Line> = on_screen.iter().map(|node| Line { text: false, line: node.line(), y: node.y }).collect();
        let mut above = fold(&of(Place::Above), viewport);
        let mut below = fold(&of(Place::Below), viewport);
        // Nodes above `above_from`, and from `below_to` down, are not listed and go to the minimap.
        let mut above_from = f64::NEG_INFINITY;
        let mut below_to = f64::INFINITY;
        let mut minimap = self.minimap(viewport, &places, above_from, below_to);
        let size = |view: &[Line], below: &[Line], above: &[Line], minimap: &[String]| {
            let lines = |part: &[Line]| part.iter().map(|l| l.line.len() + 1).sum::<usize>();
            let section = |part: &[Line]| if part.is_empty() { 0 } else { BELOW_HEADER.len() + 1 + lines(part) };
            let on_screen = if seen.is_empty() { 0 } else { SEEN_HEADER.len() + 1 + lines(&seen) };
            header.len() + lines(view) + on_screen + section(below) + section(above) + if minimap.is_empty() { 0 } else { 8 + minimap.iter().map(|l| l.len() + 1).sum::<usize>() } + 32
        };
        let mut left_out = 0;
        while size(&view, &below, &above, &minimap) > budget {
            if !above.is_empty() {
                above.remove(0);
                above_from = above.first().map(|l| l.y).unwrap_or(f64::INFINITY);
                minimap = self.minimap(viewport, &places, above_from, below_to);
            } else if let Some(last) = below.pop() {
                below_to = last.y;
                minimap = self.minimap(viewport, &places, above_from, below_to);
            } else if let Some(i) = view.iter().rposition(|l| l.text) {
                view.remove(i);
            } else if minimap.len() > MIN_MINIMAP_LINES {
                minimap.pop();
            } else {
                break;
            }
            left_out += 1;
        }
        let mut out = header;
        for line in &view {
            out.push('\n');
            out.push_str(&line.line);
        }
        if !seen.is_empty() {
            out.push('\n');
            out.push_str(SEEN_HEADER);
            for line in &seen {
                out.push('\n');
                out.push_str(&line.line);
            }
        }
        for (name, lines) in [(BELOW_HEADER, &below), (ABOVE_HEADER, &above)] {
            if lines.is_empty() {
                continue;
            }
            out.push('\n');
            out.push_str(name);
            for line in lines {
                out.push('\n');
                out.push_str(&line.line);
            }
        }
        if !minimap.is_empty() {
            out.push_str("\nMINIMAP");
            for line in &minimap {
                out.push('\n');
                out.push_str(line);
            }
        }
        if left_out > 0 {
            out.push_str(&format!("\n({left_out} lines left out for room)"));
        }
        out
    }

    /// One line per screen's worth of the page for the nodes the map does not list: those above
    /// `above_from` and those from `below_to` down.
    fn minimap(&self, viewport: &Viewport, places: &[Place], above_from: f64, below_to: f64) -> Vec<String> {
        let height = (viewport.height as f64).max(1.0);
        let mut bands: std::collections::BTreeMap<i64, Band> = std::collections::BTreeMap::new();
        for (node, &place) in self.nodes.iter().zip(places) {
            let summed = match place {
                Place::View => false,
                Place::Above => node.y < above_from,
                Place::Below => node.y >= below_to,
            };
            if !summed || node.is_text() || node.is_seen() || node.boxless() {
                continue;
            }
            let band = bands.entry((node.y / height).floor() as i64).or_default();
            if node.is_control() {
                band.controls += 1;
                let name = cut(&node.name, MINIMAP_NAME_CHARS);
                if !name.is_empty() && band.names.len() < MINIMAP_NAMES && !band.names.contains(&name) {
                    band.names.push(name);
                }
            } else if node.role == "heading" && band.headings.len() < MINIMAP_HEADINGS {
                band.headings.push(cut(&node.name, MINIMAP_HEADING_CHARS));
            }
        }
        bands
            .iter()
            .filter(|(_, band)| band.controls > 0 || !band.headings.is_empty())
            .map(|(i, band)| {
                let mut line = format!("  y={:.0}..{:.0}  {} controls", *i as f64 * height, (*i + 1) as f64 * height, band.controls);
                if !band.headings.is_empty() {
                    line.push_str(&format!("  headings: {}", quoted(&band.headings)));
                }
                if !band.names.is_empty() {
                    line.push_str(&format!("  e.g. {}", quoted(&band.names)));
                }
                line
            })
            .collect()
    }
}

/// The part names a node sits in as one section: the nearest [`SECTION_NAMES`], outermost first,
/// without a name that only begins the next one's words ("Work Experience" before "Work Experience 2").
fn section_of(names: &[&str]) -> String {
    let near: Vec<&str> = names.iter().rev().take(SECTION_NAMES).rev().copied().collect();
    let mut kept: Vec<&str> = Vec::new();
    for (i, name) in near.iter().enumerate() {
        let begins_next = near.get(i + 1).is_some_and(|next| next.to_lowercase().strip_prefix(&name.to_lowercase()).is_some_and(|rest| rest.is_empty() || rest.starts_with(' ')));
        if !begins_next {
            kept.push(name);
        }
    }
    kept.join(" > ")
}

/// What the line of a control says of its twins: its section and its place there, only for a
/// control that has twins (the same role and name) on the page.
fn scope_text(node: &PageNode, identity: &Identity) -> String {
    if !node.is_control() || identity.alike < 2 {
        return String::new();
    }
    let mut text = String::new();
    if !identity.section.is_empty() {
        text.push_str(&format!("in \"{}\"", identity.section));
    }
    if identity.nth > 0 {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&format!("#{}", identity.nth));
    }
    text
}

/// Where a node lies against the view.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Above,
    View,
    Below,
}

const BELOW_HEADER: &str = "BELOW THE SCREEN";
const ABOVE_HEADER: &str = "ABOVE THE SCREEN";

/// One line of the map's text, with what it stands for: whether it is plain text (the first to
/// go for room) and where on the page it is.
struct Line {
    text: bool,
    line: String,
    y: f64,
}

/// The lines of the view, with runs of blocks of the same shape folded: a list of results is
/// many cards alike, and the model needs the first few whole and the rest one line each, with
/// the number to act on. A block is a list item with what is under it, or, with no list round
/// them, one period of a run of nodes whose roles repeat.
fn fold(nodes: &[&PageNode], viewport: &Viewport) -> Vec<Line> {
    let blocks = blocks_of(nodes);
    let mut out = Vec::new();
    let mut i = 0;
    let whole = |block: &Block| -> Vec<Line> { block.nodes.iter().map(|node| Line { text: node.is_text(), line: node.line_in(viewport), y: node.y }).collect() };
    while i < blocks.len() {
        // How many blocks from here have the same shape as this one; a table's parts are
        // never folded (`TABLE_ROLES`).
        let shape = &blocks[i].shape;
        let foldable = shape.len() > 1 && !shape.iter().any(|role| TABLE_ROLES.contains(role));
        let mut run = 1;
        while foldable && i + run < blocks.len() && blocks[i + run].shape == *shape {
            run += 1;
        }
        if run < FOLD_AFTER {
            for block in &blocks[i..i + run] {
                out.extend(whole(block));
            }
        } else {
            for (k, block) in blocks[i..i + run].iter().enumerate() {
                if k < FULL_BLOCKS || block.holds_set_control() {
                    out.extend(whole(block));
                } else {
                    out.push(Line { text: false, line: block.folded(), y: block.nodes[0].y });
                }
            }
        }
        i += run;
    }
    out
}

/// A block of the view: nodes that go together, and the shape they make.
struct Block<'a> {
    nodes: Vec<&'a PageNode>,
    shape: Vec<&'a str>,
}

impl Block<'_> {
    /// Whether a control of the block is set (`SET_STATES`).
    fn holds_set_control(&self) -> bool {
        self.nodes.iter().any(|node| node.is_control() && node.states.iter().any(|state| SET_STATES.contains(&state.as_str())))
    }

    /// The block in one line: its first control, its texts with a number in them (a price, a
    /// rating), and how many more controls it holds.
    fn folded(&self) -> String {
        let depth = self.nodes.first().map(|n| n.depth).unwrap_or(0);
        let mut parts: Vec<String> = Vec::new();
        let mut controls = 0;
        // The texts with a number in them, prices first: what tells the cards apart.
        let mut texts: Vec<&str> = self.nodes.iter().filter(|n| n.is_text() && n.name.chars().any(|c| c.is_ascii_digit())).map(|n| n.name.as_str()).collect();
        texts.sort_by_key(|t| !t.contains(['$', '£', '€', '¥', '₩']));
        for node in &self.nodes {
            if node.is_control() {
                controls += 1;
                if controls == 1 {
                    // What the control holds and its state are kept: a run of boxes alike (a code, a row
                    // of fields) folded to its numbers read as empty boxes, and the model believed them.
                    let mut first = format!("{}[{}]", node.role, node.id);
                    if !node.name.is_empty() {
                        first.push_str(&format!(" \"{}\"", node.name));
                    }
                    if !node.value.is_empty() {
                        first.push_str(&format!(" value=\"{}\"", cut(&node.value, FOLDED_VALUE_CHARS)));
                    }
                    if !node.states.is_empty() {
                        first.push_str(&format!(" {}", node.states.join(" ")));
                    }
                    parts.push(first);
                }
            }
        }
        // A block with no control keeps the number of its first node, when that is more than a line of text: what a
        // person sees as one thing to press (a header that opens its part of a list of filters, a card the page takes a
        // click on) stays a thing to act on by number, folded or not, with its first words.
        if controls == 0
            && let Some(head) = self.nodes.first().filter(|n| !n.is_text())
        {
            match self.nodes.iter().find(|n| !n.name.is_empty()) {
                Some(named) => parts.push(format!("{}[{}] \"{}\"", head.role, head.id, named.name)),
                None => parts.push(format!("{}[{}]", head.role, head.id)),
            }
        }
        parts.extend(texts.iter().take(FOLDED_TEXTS).map(|t| format!("\"{t}\"")));
        // A block with no control and no figure still says what it is: its first words.
        if parts.is_empty()
            && let Some(first) = self.nodes.iter().find(|n| !n.name.is_empty())
        {
            parts.push(format!("\"{}\"", first.name));
        }
        if controls > 1 {
            parts.push(format!("(+{} controls)", controls - 1));
        }
        format!("{}· {}", indent(depth), parts.join("  "))
    }
}

/// Cuts the view into blocks: each list item with what is under it is one; a run of nodes with
/// roles that repeat with a period is cut at that period; anything else is a block of its own.
fn blocks_of<'a>(nodes: &[&'a PageNode]) -> Vec<Block<'a>> {
    let mut out: Vec<Block<'a>> = Vec::new();
    let mut i = 0;
    while i < nodes.len() {
        if nodes[i].role == "listitem" {
            let depth = nodes[i].depth;
            let mut end = i + 1;
            while end < nodes.len() && nodes[end].depth > depth {
                end += 1;
            }
            out.push(Block { nodes: nodes[i..end].to_vec(), shape: nodes[i..end].iter().map(|n| n.role.as_str()).collect() });
            i = end;
            continue;
        }
        // A run from here whose roles repeat with the shortest period that holds for at least
        // FOLD_AFTER periods.
        let roles: Vec<&str> = nodes[i..].iter().map(|n| n.role.as_str()).collect();
        let found = (2..=MAX_PERIOD.min(roles.len() / FOLD_AFTER)).find(|&p| {
            roles[p..].iter().zip(&roles).take(p * (FOLD_AFTER - 1)).all(|(a, b)| a == b) && roles[0] != "text" && nodes[i].depth <= nodes[i + p].depth
        });
        match found {
            Some(p) => {
                // As many whole periods as hold, cut one block each.
                let mut periods = 1;
                while (periods + 1) * p <= roles.len() && roles[periods * p..(periods + 1) * p] == roles[..p] {
                    periods += 1;
                }
                for k in 0..periods {
                    let slice = &nodes[i + k * p..i + (k + 1) * p];
                    out.push(Block { nodes: slice.to_vec(), shape: slice.iter().map(|n| n.role.as_str()).collect() });
                }
                i += periods * p;
            }
            None => {
                out.push(Block { nodes: vec![nodes[i]], shape: vec![nodes[i].role.as_str()] });
                i += 1;
            }
        }
    }
    out
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn quoted(names: &[String]) -> String {
    names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport(scroll_y: f64) -> Viewport {
        Viewport { width: 1280, height: 800, scroll_y, page_height: 1170.0, ..Default::default() }
    }

    #[test]
    fn a_part_that_scrolls_on_its_own_says_where_it_stands_and_names_no_section() {
        let scroll = Scrolls { top: 600.0, view: 700.0, height: 3400.0, label: "Results".into() };
        let pane = PageNode { id: 4, role: "pane".into(), x: 0.0, y: 80.0, w: 400.0, h: 500.0, scroll: Some(scroll), ..Default::default() };
        assert_eq!(pane.line(), "pane[4] scrolls 600-1300 of 3400 (\"Results\") @0,80 400x500");
        let row = PageNode { id: 5, role: "link".into(), name: "Target".into(), depth: 1, x: 10.0, y: 100.0, w: 300.0, h: 40.0, ..Default::default() };
        let map = PageMap { nodes: vec![pane, row] };
        assert_eq!(map.identities()[1].section, "", "a pane's words are not a section of what it holds");
    }

    /// The map of a public service's form page, as the reference builder made it from the
    /// accessibility tree and the DOM snapshot of a copy of the page.
    fn service_form() -> PageMap {
        serde_json::from_str(include_str!("fixtures/service.page.json")).unwrap()
    }

    /// Rows of a list the page draws over itself are in no node of the map, and the screen shows them: the browser reads
    /// them off the picture and adds them at the end as `seen` nodes, which are listed apart, under their own heading,
    /// numbered like a control, and counted as nothing the page itself holds.
    #[test]
    fn lines_read_off_the_screen_are_listed_apart_numbered_and_not_counted_as_the_page() {
        let node = |id: u32, role: &str, name: &str, y: f64| PageNode { id, role: role.into(), name: name.into(), x: 172.0, y, w: 160.0, h: 18.0, ..Default::default() };
        let mut map = PageMap { nodes: vec![node(1, "heading", "My Information", 100.0), node(2, "textbox", "How Did You Hear About Us?", 425.0), node(3, "button", "Save and Continue", 760.0)] };
        // Out of order on purpose: the list is written top to bottom.
        map.nodes.push(node(5, SEEN, "Referral", 501.0));
        map.nodes.push(node(4, SEEN, "External Career Site Sources", 469.0));
        map.annotate();
        let text = map.text(&viewport(0.0));
        let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle} is not in\n{text}"));
        assert!(at("button[3] \"Save and Continue\"") < at("SEEN ON THE SCREEN"), "the page's own lines come first: {text}");
        assert!(at("seen[4] \"External Career Site Sources\" @172,469 160x18") < at("seen[5] \"Referral\" @172,501 160x18"), "{text}");
        assert!(!text.contains("BELOW THE SCREEN") && !text.contains("MINIMAP"), "the lines are not folded into the page's parts: {text}");
        // They are controls to act on by number and by words, and nothing the page holds.
        assert!(map.nodes[3].is_control() && map.nodes[3].is_seen() && !map.nodes[0].is_seen());
        assert_eq!((map.controls(), map.mapped()), (2, 3));
        let only_seen = PageMap { nodes: vec![node(1, SEEN, "Loading", 100.0), node(2, SEEN, "Please wait", 130.0)] };
        assert_eq!(only_seen.mapped(), 0);
        // Two lines of the same words are told apart by their place, as twins of a control are.
        let twins = {
            let mut twins = PageMap { nodes: vec![node(1, SEEN, "Yes", 100.0), node(2, SEEN, "Yes", 300.0)] };
            twins.annotate();
            twins.text(&viewport(0.0))
        };
        assert!(twins.contains("seen[1] \"Yes\" #1") && twins.contains("seen[2] \"Yes\" #2"), "{twins}");
    }

    #[test]
    fn the_map_reads_as_lines_with_live_state_and_the_rest_of_the_page_below() {
        let map = service_form();
        let text = map.text(&viewport(0.0));
        assert!(text.starts_with("VIEW y=0..800 of 1170\n"), "{text}");
        // The name comes from the alt of the image in the link; the state is the live one.
        assert!(text.contains("link[2] \"PORTAL\" @30,12 77x17"), "{text}");
        assert!(text.contains("    radio[10] \"Jobs, community work or training\" value=\"jobs\" checked @181,224 13x13"), "{text}");
        assert!(text.contains("radio[12] \"Passage (passing through a town)\" value=\"passage\" disabled"), "{text}");
        // A select's options have no box: they follow their list into the view.
        assert!(text.contains("combobox[15] \"Select a country\" value=\"United States\" hasPopup=menu @279,335 103x19\n    option[16] \"Choose\"\n    option[17] \"United States\" selected\n"), "{text}");
        // A pressed div with no role is a clickable, named from its text.
        assert!(text.contains("clickable[19] \"Community members plan Read about eligibility\" class=card"), "{text}");
        // The footer is out of view, and the page fits: it is listed whole, after the view, to
        // act on by number without a scroll.
        assert!(text.contains("\nBELOW THE SCREEN\ncontentinfo[23] @0,916 1280x254\n  heading[24] \"Support links\" level=2 @30,976 1220x28\n"), "{text}");
        assert!(text.contains("      link[27] \"Help\" @70,1024 33x17"), "{text}");
        assert!(!text.contains("MINIMAP"), "{text}");
        assert_eq!(map.controls(), 20);
    }

    #[test]
    fn scrolling_moves_the_view_and_what_was_passed_is_listed_above() {
        let map = service_form();
        let text = map.text(&viewport(600.0));
        assert!(text.starts_with("VIEW y=600..1400 of 1170\n"));
        let (view, above) = text.split_once("\nABOVE THE SCREEN\n").unwrap();
        assert!(view.contains("link[27] \"Help\""), "{text}");
        assert!(!view.contains("radio[10]"), "{text}");
        assert!(above.contains("radio[10] \"Jobs, community work or training\""), "{text}");
        assert!(!text.contains("MINIMAP"), "{text}");
    }

    /// The same page, captured by the reference builder scrolled to its foot (370 px down), with
    /// the viewport it reported. Page coordinates do not move with the scroll: the header's link
    /// is at y=12 as it was, and the view shows the foot. A builder that added the scroll to
    /// boxes the browser already gives from the document's top would put every node 370 px
    /// lower, and the view would show what lies a screen above where the page is.
    #[test]
    fn a_map_captured_scrolled_keeps_page_coordinates_and_shows_the_view_it_was_at() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!("fixtures/service-scrolled.page.json")).unwrap();
        let map: PageMap = serde_json::from_value(fixture.clone()).unwrap();
        let viewport: Viewport = serde_json::from_value(fixture["viewport"].clone()).unwrap();
        assert_eq!(viewport.scroll_y, 370.0);
        let header = map.nodes.iter().find(|n| n.name == "PORTAL").unwrap();
        assert_eq!((header.x, header.y), (30.0, 12.0));
        let text = map.text(&viewport);
        assert!(text.starts_with("VIEW y=370..1170 of 1170\n"), "{text}");
        let (view, above) = text.split_once("\nABOVE THE SCREEN\n").unwrap();
        assert!(view.contains("link[27] \"Help\""), "{text}");
        assert!(!view.contains("radio[10]"), "{text}");
        assert!(above.contains("radio[10]"), "{text}");
    }

    /// The table's last row sat half below the screen in a run: the map held its cells, so the
    /// model called the task done, while the person, reading the screen, saw the row cut off.
    #[test]
    fn a_node_the_screen_cuts_is_marked_so_it_is_scrolled_whole_into_view() {
        let map = PageMap {
            nodes: vec![
                PageNode { id: 1, role: "main".into(), y: 100.0, w: 1000.0, h: 3000.0, ..Default::default() },
                PageNode { id: 2, role: "text".into(), name: "Weekend".into(), depth: 1, y: 1700.0, w: 100.0, h: 20.0, ..Default::default() },
                PageNode { id: 3, role: "cell".into(), name: "10:00 to 16:00".into(), depth: 1, x: 443.0, y: 1845.0, w: 168.0, h: 89.0, ..Default::default() },
            ],
        };
        let text = map.text(&Viewport { width: 1254, height: 890, scroll_y: 1000.0, page_height: 3478.0, ..Default::default() });
        assert!(text.contains("\n  \"Weekend\"\n  cell[3] \"10:00 to 16:00\" @443,1845 168x89 (cut off at the screen's bottom)"), "{text}");
        assert!(text.contains("\nmain[1] @0,100 1000x3000\n"), "{text}");
    }

    #[test]
    fn a_long_text_is_kept_whole_and_text_has_no_number() {
        let long = "A paragraph the browser holds to its end, however long it runs, with a figure at the very last: 42 kg.";
        let map = PageMap {
            nodes: vec![
                PageNode { id: 1, role: "text".into(), name: "A whole line".into(), y: 10.0, w: 100.0, h: 10.0, ..Default::default() },
                PageNode { id: 2, role: "text".into(), name: long.into(), y: 30.0, w: 100.0, h: 10.0, ..Default::default() },
            ],
        };
        let text = map.text(&viewport(0.0));
        assert!(text.contains(&format!("\n\"A whole line\"\n\"{long}\"")), "{text}");
    }

    #[test]
    fn a_frame_hangs_under_its_line_in_page_coordinates() {
        let map: PageMap = serde_json::from_str(include_str!("fixtures/frame.page.json")).unwrap();
        let text = map.text(&Viewport { width: 1280, height: 800, page_height: 800.0, ..Default::default() });
        assert!(text.contains("frame[3] \"Payment\" @300,150 400x300\n  textbox[4] \"Card number\" @404,170 185x21\n  button[5] \"Pay $10\""), "{text}");
        assert_eq!(map.nodes[3].frame, 1);
    }

    /// A design system's radios and checkboxes are transparent inputs over drawn circles, named by
    /// their labels. A run that dropped them for their opacity saw nameless labels and read them one
    /// by one until the stale count ended it.
    #[test]
    fn a_transparent_control_styled_through_its_label_keeps_its_line_and_name() {
        let map: PageMap = serde_json::from_str(include_str!("fixtures/transparent.page.json")).unwrap();
        let text = map.text(&Viewport { width: 1280, height: 800, page_height: 800.0, ..Default::default() });
        assert!(text.contains("radio[5] \"Jobs, community work or training\" value=\"jobs\" @28,158 44x44"), "{text}");
        assert!(text.contains("checkbox[7] \"I agree to the terms\" value=\"on\" @28,208 44x44"), "{text}");
    }

    #[test]
    fn a_run_of_cards_alike_is_folded_after_the_first_two() {
        let map: PageMap = serde_json::from_str(include_str!("fixtures/shop.page.json")).unwrap();
        let text = map.text(&Viewport { width: 1280, height: 800, page_width: 1280.0, page_height: 1600.0, ..Default::default() });
        // The first two cards whole, the rest one line each with the number to act on.
        assert!(text.contains("link[13] \"Acer Aspire 5 15.6in Laptop (1)\" @29,289 274x120\nlink[14] \"Acer Aspire 5 15.6in Laptop (1)\" @29,427 274x22\n\"4.3 out of 5 stars\"\n  \"★★★★☆\"\n  \"(1,023)\"\n\"$199.00\"\nbutton[19] \"Add to cart\""), "{text}");
        assert!(text.contains("· link[27] \"Lenovo IdeaPad 3 (3)\"  \"$214.00\"  \"4.3 out of 5 stars\"  (+2 controls)"), "{text}");
        assert!(text.contains("· link[34] \"ASUS Vivobook 16 (4)\""), "{text}");
        assert!(!text.contains("button[33]"), "{text}");
        // The controls above the list are untouched.
        assert!(text.contains("searchbox[2] \"Search Shopmart\" value=\"laptop\""), "{text}");
        let (view, below) = text.split_once("\nBELOW THE SCREEN\n").unwrap();
        let lines = view.lines().count();
        assert!(lines < 60, "{lines} lines:\n{text}");
        // The rest of the page follows in the same form, folded alike, down to the pagination,
        // which the model can press without scrolling to it.
        assert!(below.contains("· button[82] \"Add to cart\"  \"$274.00\""), "{text}");
        assert!(below.contains("link[129] \"Next\""), "{text}");
    }

    #[test]
    fn a_run_of_boxes_alike_is_folded_with_what_each_holds_and_its_state() {
        // A code in eight boxes, as the map had them: each a textbox with the character as its text.
        let mut nodes = vec![PageNode { id: 1, role: "group".into(), name: "A verification code was sent".into(), depth: 0, x: 80.0, y: 100.0, w: 852.0, h: 146.0, ..Default::default() }];
        for (i, c) in "w1RZEYyn".chars().enumerate() {
            let x = 80.0 + 58.0 * i as f64;
            let states = if i == 7 { vec!["required".to_string(), "invalid".to_string(), "focused".to_string()] } else { vec!["required".to_string(), "invalid".to_string()] };
            nodes.push(PageNode { id: 10 + 2 * i as u32, role: "textbox".into(), name: if i == 0 { "Security code".into() } else { String::new() }, depth: 1, x, y: 200.0, w: 50.0, h: 60.0, value: c.to_string(), states, ..Default::default() });
            nodes.push(PageNode { id: 11 + 2 * i as u32, role: "text".into(), name: c.to_string(), depth: 2, x: x + 20.0, y: 220.0, w: 10.0, h: 20.0, ..Default::default() });
        }
        let map = PageMap { nodes };
        let text = map.text(&Viewport { width: 1000, height: 800, page_width: 1000.0, page_height: 800.0, ..Default::default() });
        // The first two boxes whole, the rest one line each: and each line says what its box holds.
        assert!(text.contains("textbox[10] \"Security code\" value=\"w\" required invalid @80,200 50x60"), "{text}");
        for (i, c) in "w1RZEYyn".chars().enumerate().skip(2) {
            assert!(text.contains(&format!("· textbox[{}] value=\"{c}\" required invalid", 10 + 2 * i)), "{text}");
        }
        // The state the page gives the box that has the keyboard is not lost in the fold either.
        assert!(text.contains("textbox[24] value=\"n\" required invalid focused"), "{text}");
        // A value is cut, and a card with no value or state is folded as it was.
        let wide = PageNode { id: 7, role: "textbox".into(), value: "x".repeat(100), ..Default::default() };
        let long = Block { nodes: vec![&wide], shape: vec!["textbox"] };
        assert_eq!(long.folded(), format!("· textbox[7] value=\"{}\"", "x".repeat(FOLDED_VALUE_CHARS)));
    }

    #[test]
    fn a_table_is_never_folded_and_a_folded_block_keeps_its_first_words() {
        // A price table: a header row of four column headers alike in shape (a header with two
        // lines of text), which a fold would cut from the third on.
        let node = |id: u32, role: &str, name: &str, depth: u32, x: f64| PageNode { id, role: role.into(), name: name.into(), depth, x, y: 100.0, w: 120.0, h: 80.0, ..Default::default() };
        let mut nodes = vec![node(1, "table", "", 0, 0.0), node(2, "row", "", 1, 0.0), node(3, "columnheader", "", 2, 0.0)];
        let mut id = 4;
        for (n, fare) in ["Plan Basic", "Plan Standard", "Plan Plus", "Plan Premium"].iter().enumerate() {
            let x = 120.0 * (n as f64 + 1.0);
            nodes.push(node(id, "columnheader", fare, 2, x));
            let (first, second) = fare.split_once(' ').unwrap();
            nodes.push(node(id + 1, "text", first, 3, x));
            nodes.push(node(id + 2, "text", second, 3, x));
            id += 3;
        }
        let map = PageMap { nodes };
        let text = map.text(&Viewport { width: 1280, height: 800, page_width: 1280.0, page_height: 800.0, ..Default::default() });
        for fare in ["Plan Basic", "Plan Standard", "Plan Plus", "Plan Premium"] {
            assert!(text.contains(&format!("columnheader[{}] \"{fare}\"", map.nodes.iter().find(|n| n.name == fare).unwrap().id)), "{text}");
        }
        assert!(!text.contains('·'), "{text}");
        // Outside a table, a run of blocks with no control and no figure folds to its first words.
        let block = Block { nodes: vec![&map.nodes[4], &map.nodes[5]], shape: vec!["text", "text"] };
        assert_eq!(block.folded(), "      · \"Plan\"");
        // One whose first node is more than a line of text (a header that opens its part of a list of filters) keeps
        // that node's number, to act on.
        let header = PageNode { id: 40, role: "group".into(), name: " Price".into(), depth: 1, ..Default::default() };
        let words = PageNode { id: 41, role: "text".into(), name: "Price".into(), depth: 2, ..Default::default() };
        let block = Block { nodes: vec![&header, &words], shape: vec!["group", "text"] };
        assert_eq!(block.folded(), "  · group[40] \" Price\"");
    }

    #[test]
    fn over_budget_the_far_part_of_the_page_goes_first_then_text_in_view_and_controls_stay() {
        let map = service_form();
        let full = map.text(&viewport(0.0));
        // A little over: the last lines below the screen go, summed up in the minimap instead;
        // the view keeps its text.
        let small = map.text_within(&viewport(0.0), full.len() - 40);
        assert!(small.contains("\"You need a plan if you are staying for more than 6 weeks.\""), "{small}");
        assert!(small.contains("\nBELOW THE SCREEN\ncontentinfo[23]"), "{small}");
        assert!(!small.contains("link[34]"), "{small}");
        assert!(small.contains("\nMINIMAP\n  y=800..1600  "), "{small}");
        assert!(small.ends_with("lines left out for room)"), "{small}");
        // Far over: the text in view goes too; the controls in view stay, and the rest of the
        // page is a minimap line.
        let tiny = map.text_within(&viewport(0.0), 1);
        assert!(tiny.contains("button[20] \"Continue\""), "{tiny}");
        assert!(!tiny.contains("\"You need a plan"), "{tiny}");
        assert!(!tiny.contains("BELOW THE SCREEN") && tiny.contains("MINIMAP\n  y=800..1600  5 controls"), "{tiny}");
    }

    #[test]
    fn a_long_page_lists_the_nearest_screens_whole_and_sums_up_the_rest() {
        let map: PageMap = serde_json::from_str(include_str!("fixtures/shop.page.json")).unwrap();
        let viewport = Viewport { width: 1280, height: 800, page_width: 1280.0, page_height: 1600.0, ..Default::default() };
        let text = map.text_within(&viewport, 2500);
        assert!(text.contains("button[4] \"Search\""), "{text}");
        assert!(text.contains("\nMINIMAP\n  y=800..1600  ") && text.ends_with("lines left out for room)"), "{text}");
        assert!(text.len() <= 2500 + 40, "{}", text.len());
    }

    #[test]
    fn a_page_read_out_of_sight_is_its_words_in_order_without_numbers() {
        let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, w: 10.0, h: 10.0, ..Default::default() };
        let mut checked = node(4, "checkbox", "Large print", 1);
        checked.states = vec!["checked".into(), "focused".into()];
        let map = PageMap { nodes: vec![node(1, "heading", "Reading room", 0), node(2, "list", "", 0), node(3, "text", "40 seats by the window", 1), checked] };
        let text = map.reading_text(1000);
        assert_eq!(text, "heading \"Reading room\"\n  \"40 seats by the window\"\n  checkbox \"Large print\" checked\n");
        assert!(!text.contains('['), "no numbers: nothing on it is acted on");
        let cut = map.reading_text(40);
        assert!(cut.ends_with("(the rest of the page did not fit)\n"), "{cut}");
    }

    /// Two work-history entries alike, as a recorded form listed them: a group for each, a checkbox, and a
    /// date of two unnamed parts.
    fn entries() -> PageMap {
        let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
        let mut nodes = vec![node(29, "group", "Work Experience", 0)];
        for (first, title) in [(30, "Work Experience 1"), (50, "Work Experience 2")] {
            nodes.extend([
                node(first, "group", title, 1),
                node(first + 1, "heading", title, 2),
                node(first + 2, "textbox", "Job Title", 2),
                node(first + 3, "checkbox", "I currently work here", 2),
                node(first + 4, "group", "From", 2),
                node(first + 5, "clickable", "", 3),
                node(first + 6, "clickable", "", 3),
                node(first + 7, "button", "Delete", 2),
            ]);
        }
        nodes.push(node(90, "button", "Add Another", 1));
        PageMap { nodes }
    }

    #[test]
    fn controls_with_twins_are_told_apart_by_their_section_and_their_place() {
        let map = entries();
        let (_, first) = map.identity(33).unwrap();
        let (_, second) = map.identity(53).unwrap();
        // A part that only begins the next one's words is left out of the section.
        assert_eq!((first.section.as_str(), first.nth, first.alike), ("Work Experience 1", 0, 2));
        assert_eq!((second.section.as_str(), second.nth, second.alike), ("Work Experience 2", 0, 2));
        // The two unnamed parts of a date are told apart by place within their own group.
        let (_, month) = map.identity(35).unwrap();
        let (_, year) = map.identity(56).unwrap();
        assert_eq!((month.section.as_str(), month.nth, month.alike), ("Work Experience 1 > From", 1, 4));
        assert_eq!((year.section.as_str(), year.nth), ("Work Experience 2 > From", 2));
        // A control with no twin needs no place, and is told in no section.
        let (_, add) = map.identity(90).unwrap();
        assert_eq!((add.section.as_str(), add.nth, add.alike), ("Work Experience", 0, 1));
        assert!(map.identity(999).is_none());
        // What the model reads: the number of the one it means, in the section it means.
        let mut map = entries();
        map.annotate();
        let text = map.text(&Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() });
        assert!(text.contains("checkbox[33] \"I currently work here\" in \"Work Experience 1\""), "{text}");
        assert!(text.contains("checkbox[53] \"I currently work here\" in \"Work Experience 2\""), "{text}");
        assert!(text.contains("clickable[35] in \"Work Experience 1 > From\" #1") && text.contains("clickable[56] in \"Work Experience 2 > From\" #2"), "{text}");
        assert!(text.contains("button[90] \"Add Another\" @") && !text.contains("\"Add Another\" in"), "{text}");
        // Before annotate, or for a page nothing repeats on, the map reads as it always did.
        let plain = entries().text(&Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() });
        assert!(!plain.contains(" in \"Work Experience"), "{plain}");
    }
}
