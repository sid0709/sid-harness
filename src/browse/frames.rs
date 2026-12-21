//! The frames of other sites on a page, joined to its map. Chromium keeps a frame that shows another site's document (an
//! account form a site embeds from its sign-in domain) in a process of its own, which the page script of the main frame
//! cannot enter: the map held only the frame's box, the run filled such a form blind, from the picture, and "choose"
//! found no dropdown in it (2026-12-20: Apple's Create Your Apple Account form, five minutes and no birthday). The
//! platform runs the page script in each such frame (`Page::frames`, `Page::frame_script`); `Framed` puts the frame's
//! nodes into the map under the frame's element, numbered after the page's own, and sends each operation on one of
//! them, or on the control that has the keyboard there, to the frame that holds it. Every other ask goes to the
//! platform as it came.

#[cfg(test)]
mod tests;

use std::{collections::HashMap, sync::Mutex};

use serde_json::{Value, json};

use super::{ChildFrame, FileAsk, Frame, Input, Navigation, Page, PageError, PageId, SessionFetch, SitePage};
use crate::action::Kind;

/// How far a frame's document may be from the size of the frame element it is matched with, in CSS pixels.
const SIZE_SLACK: f64 = 2.0;
/// The most frames of other sites joined to one map, the biggest first: a page full of advertisements' frames costs no
/// more than a few reads at each look.
const MOST_JOINED: usize = 4;

/// The platform's page, with the frames of other sites joined to its map.
pub(super) struct Framed {
    inner: Box<dyn Page>,
    /// The frames joined to each page's last map.
    joined: Mutex<HashMap<PageId, Vec<Part>>>,
}

/// A frame of another site joined to a page's last map.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    /// The platform's name for the frame.
    frame: String,
    /// The node of the page's own map that is the frame element.
    host: u32,
    /// The frame's node `n` is node `base + n` of the joined map.
    base: u32,
    /// How many nodes the frame's own map numbered.
    count: u32,
}

/// Where a joined frame's document is on the screen now, and the viewport's size (`frame_box` in `page_frames.js`).
#[derive(Clone, Copy, Debug)]
struct Placed {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    vw: f64,
    vh: f64,
}

impl Framed {
    pub(super) fn new(inner: Box<dyn Page>) -> Self {
        Self { inner, joined: Mutex::default() }
    }

    fn parts(&self, page: PageId) -> Vec<Part> {
        self.joined.lock().ok().and_then(|joined| joined.get(&page).cloned()).unwrap_or_default()
    }

    /// The joined frame that holds node `id` of the last map, and the node's number in the frame's own map.
    fn holder(&self, page: PageId, id: u32) -> Option<(Part, u32)> {
        self.parts(page).into_iter().find(|part| id > part.base && id - part.base <= part.count).map(|part| {
            let local = id - part.base;
            (part, local)
        })
    }

    /// The page's map, with the frames of other sites the platform reads joined to it. Nothing is asked of a frame
    /// when the map holds no frame element of another site; then each frame is measured (its size and address) and
    /// only those that fit a frame element are read whole. What was found is told in the look's record of its frame
    /// (`otherFrames`: the frame elements, the frames listed, measured and joined, and the first error), as the run of
    /// 2026-12-21 07:13 left nothing to tell why the form of such a frame was not on its map.
    fn snapshot(&self, page: PageId) -> Result<Value, PageError> {
        let mut parts = Vec::new();
        let map = self.inner.script(page, "snapshot", Value::Null).map(|mut map| {
            let sealed = map.pointer("/page/nodes").and_then(Value::as_array).map_or(0, |nodes| nodes.iter().filter(|node| node["sealed"].is_object()).count());
            if sealed == 0 {
                return map;
            }
            let mut found = json!({ "sealed": sealed });
            match self.inner.frames(page) {
                Err(error) => found["error"] = json!(error.message),
                Ok(frames) => {
                    found["listed"] = json!(frames.len());
                    let mut failed: Option<String> = None;
                    let measured: Vec<(ChildFrame, Value)> = frames
                        .into_iter()
                        .filter_map(|frame| match self.inner.frame_script(page, &frame.id, "measure", Value::Null) {
                            Ok(state) => Some((frame, state)),
                            Err(error) => {
                                failed.get_or_insert(error.message);
                                None
                            }
                        })
                        .collect();
                    found["measured"] = json!(measured.len());
                    parts = join(&mut map, &measured, |frame| self.inner.frame_script(page, &frame.id, "snapshot", Value::Null).ok());
                    found["joined"] = json!(parts.len());
                    if let Some(error) = failed {
                        found["error"] = json!(error);
                    }
                }
            }
            if map["frame"].is_object() {
                map["frame"]["otherFrames"] = found;
            }
            map
        });
        if let Ok(mut joined) = self.joined.lock() {
            joined.insert(page, parts);
        }
        map
    }

    /// Where the frame's document is on the screen now.
    fn placed(&self, page: PageId, part: &Part) -> Option<Placed> {
        let found = self.inner.script(page, "frame_box", json!(part.host)).ok()?;
        let number = |key: &str| found[key].as_f64().filter(|n| n.is_finite());
        Some(Placed { x: number("x")?, y: number("y")?, w: number("w")?, h: number("h")?, vw: number("vw")?, vh: number("vh")? })
    }

    /// The frame of another site that has the keyboard, when the page passed it on to one (`sealedFocus` in what it
    /// measured), with what the page script measured there: the one whose document has the focus, else the one with a
    /// control that holds it (a window behind another app has the focus in none). Every frame the platform lists is
    /// asked, joined to the map or not: a dropdown clicked by its place on the picture is chosen in all the same. Its
    /// part of the map, when it was joined, comes with it.
    fn focused(&self, page: PageId, state: &Value) -> Option<(String, Option<Part>, Value)> {
        if state["sealedFocus"] != true {
            return None;
        }
        let parts = self.parts(page);
        let measured: Vec<(String, Value)> = self
            .inner
            .frames(page)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|frame| {
                let state = self.inner.frame_script(page, &frame.id, "measure", Value::Null).ok()?;
                state["focusBox"].is_object().then_some((frame.id, state))
            })
            .collect();
        let at = measured.iter().position(|(_, state)| state["hasFocus"] == true).unwrap_or(0);
        let (frame, state) = measured.into_iter().nth(at)?;
        let part = parts.into_iter().find(|part| part.frame == frame);
        Some((frame, part, state))
    }

    /// What the page measured, with the keyboard's control in a frame of another site when it is there: whether it
    /// takes text, whether it is a password box, and where it is on the screen (what a private value typed into it is
    /// painted over at). The address and the viewport stay the page's own.
    fn measure(&self, page: PageId) -> Result<Value, PageError> {
        let mut state = self.inner.script(page, "measure", Value::Null)?;
        if let Some((_, part, inner)) = self.focused(page, &state) {
            for key in ["editable", "secretField", "offscreenEditor"] {
                state[key] = inner[key].clone();
            }
            // Without the frame's place the whole frame stays the focused box: more is painted over, never less.
            if let Some(placed) = part.and_then(|part| self.placed(page, &part)) {
                state["focusBox"] = shifted(&inner["focusBox"], placed.x, placed.y);
            }
        }
        Ok(state)
    }

    /// Where a node of a joined frame is to be clicked, on the screen: the frame's script finds it in the frame's
    /// document, and the point is moved by where the frame is. A frame taller than the screen holds nodes its own
    /// script sees as shown that the screen does not: the page is scrolled to them when they are to be revealed.
    fn target(&self, page: PageId, part: &Part, local: u32, reveal: bool) -> Result<Value, PageError> {
        let mut found = self.inner.frame_script(page, &part.frame, "target", json!([local, reveal]))?;
        let (Some(x), Some(y)) = (found["x"].as_f64(), found["y"].as_f64()) else {
            crate::words::diagnostic("frames", &format!("frame {} gives node {local} no point: {found}", part.frame));
            return Ok(found);
        };
        let Some(mut placed) = self.placed(page, part) else {
            crate::words::diagnostic("frames", &format!("frame {} has no place for node {local} (host {})", part.frame, part.host));
            return Ok(covered(found));
        };
        if reveal && !(0.0..placed.vh).contains(&(placed.y + y)) {
            let by = placed.y + y - placed.vh / 2.0;
            if self.inner.script(page, "scroll", json!([0.0, by, false, Value::Null])).is_ok()
                && let Some(moved) = self.placed(page, part)
            {
                placed = moved;
            }
        }
        let (px, py) = (placed.x + x, placed.y + y);
        let shown = px >= placed.x.max(0.0)
            && px < (placed.x + placed.w).min(placed.vw)
            && py >= placed.y.max(0.0)
            && py < (placed.y + placed.h).min(placed.vh);
        if !shown {
            crate::words::diagnostic("frames", &format!("node {local} of frame {} at {px:.0},{py:.0} is off {placed:?}", part.frame));
            return Ok(covered(found));
        }
        found["x"] = json!(px);
        found["y"] = json!(py);
        Ok(found)
    }

    /// Chooses an option of the dropdown that has the keyboard: the page's own, else the one in the frame of another
    /// site that has it.
    fn choose(&self, page: PageId, args: Value) -> Result<Value, PageError> {
        let chosen = self.inner.script(page, "choose", args.clone())?;
        if !chosen.is_null() {
            return Ok(chosen);
        }
        let state = self.inner.script(page, "measure", Value::Null)?;
        match self.focused(page, &state) {
            Some((frame, _, _)) => self.inner.frame_script(page, &frame, "choose", args),
            None => Ok(chosen),
        }
    }

    /// Runs `operation` in the joined frame that holds node `id`, with the node's own number written in by `local`,
    /// or on the page as it came.
    fn on_node(&self, page: PageId, operation: &str, args: Value, id: Option<u32>, local: impl FnOnce(&mut Value, u32)) -> Result<Value, PageError> {
        match id.and_then(|id| self.holder(page, id)) {
            Some((part, number)) => {
                let mut args = args;
                local(&mut args, number);
                self.inner.frame_script(page, &part.frame, operation, args)
            }
            None => self.inner.script(page, operation, args),
        }
    }
}

/// A node number given as an argument.
fn number(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|id| u32::try_from(id).ok())
}

/// A target the page script found with a point that is not on the screen: no point, and covered.
fn covered(mut found: Value) -> Value {
    if let Some(object) = found.as_object_mut() {
        object.remove("x");
        object.remove("y");
        object.insert("covered".into(), json!(true));
    }
    found
}

/// A box (`{x, y, w, h}`) moved by `dx`, `dy`; anything else as it is.
fn shifted(found: &Value, dx: f64, dy: f64) -> Value {
    let mut moved = found.clone();
    if let (Some(x), Some(y)) = (found["x"].as_f64(), found["y"].as_f64()) {
        moved["x"] = json!(x + dx);
        moved["y"] = json!(y + dy);
    }
    moved
}

/// The scheme, host and port of an address.
fn origin(url: &str) -> &str {
    let after = url.find("://").map_or(0, |at| at + 3);
    url[after..].find('/').map_or(url, |end| &url[..after + end])
}

/// A frame element of the page's own map whose document the page script could not enter.
struct Host {
    /// Its place in the map's nodes.
    at: usize,
    id: u32,
    depth: u64,
    /// Its document's box, in the page's coordinates.
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    origin: String,
}

/// Joins the maps of `frames`, each measured (its size and address) and read by `read`, to the page's own `map`: each
/// under the frame element whose box fits it (the same size, of the same site when several do), its nodes moved to
/// where the frame is on the page, numbered after the page's own, and cut to the frame's box; the fields it requires
/// join the page's, and the control that has the keyboard in it becomes the page's focus when the page passed the
/// keyboard on to it. A frame that fits no frame element (one the page hides, one of a frame of another site) is left
/// out, and so are all but the `MOST_JOINED` biggest.
fn join(map: &mut Value, frames: &[(ChildFrame, Value)], read: impl Fn(&ChildFrame) -> Option<Value>) -> Vec<Part> {
    let Some(nodes) = map.pointer("/page/nodes").and_then(Value::as_array).cloned() else {
        return Vec::new();
    };
    let at = |node: &Value, key: &str| node[key].as_f64().unwrap_or(0.0);
    let hosts: Vec<Host> = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node["sealed"].is_object())
        .map(|(at_index, node)| Host {
            at: at_index,
            id: number(&node["id"]).unwrap_or(0),
            depth: node["depth"].as_u64().unwrap_or(0),
            x: at(node, "x") + at(&node["sealed"], "dx"),
            y: at(node, "y") + at(&node["sealed"], "dy"),
            w: at(&node["sealed"], "w"),
            h: at(&node["sealed"], "h"),
            origin: origin(node["sealed"]["src"].as_str().unwrap_or_default()).to_owned(),
        })
        .collect();
    let mut next = nodes.iter().filter_map(|node| number(&node["id"])).max().unwrap_or(0);
    let mut next_frame = nodes.iter().filter_map(|node| number(&node["frame"])).max().unwrap_or(0);
    let mut used = vec![false; hosts.len()];
    let mut parts = Vec::new();
    // The page passed the keyboard on to a frame of another site: the control that has it there is the focus, taken
    // from the frame whose document has the focus, else from the first with a focused control.
    let focus_in_frame = map["focus"]["tag"] == "iframe";
    let mut focus_from: Option<bool> = None;
    let mut under: HashMap<usize, Vec<Value>> = HashMap::new();
    let mut matched: Vec<(&ChildFrame, usize)> = Vec::new();
    for (frame, measured) in frames {
        let (width, height) = (at(&measured["viewport"], "width"), at(&measured["viewport"], "height"));
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        let url = measured["url"].as_str().unwrap_or(frame.url.as_str());
        let fits: Vec<usize> = (0..hosts.len())
            .filter(|&i| !used[i] && (hosts[i].w - width).abs() <= SIZE_SLACK && (hosts[i].h - height).abs() <= SIZE_SLACK)
            .collect();
        let Some(&i) = fits.iter().find(|&&i| hosts[i].origin == origin(url)).or(fits.first()) else { continue };
        used[i] = true;
        matched.push((frame, i));
    }
    matched.sort_by(|(_, a), (_, b)| (hosts[*b].w * hosts[*b].h).total_cmp(&(hosts[*a].w * hosts[*a].h)));
    matched.truncate(MOST_JOINED);
    matched.sort_by_key(|(_, i)| hosts[*i].at);
    for (frame, i) in matched {
        let Some(child) = read(frame) else { continue };
        let host = &hosts[i];
        let own = child.pointer("/page/nodes").and_then(Value::as_array).cloned().unwrap_or_default();
        let count = own.iter().filter_map(|node| number(&node["id"])).max().unwrap_or(0);
        let frames_inside = own.iter().filter_map(|node| number(&node["frame"])).max().unwrap_or(0);
        let (dx, dy) = (host.x - at(&child["viewport"], "scrollX"), host.y - at(&child["viewport"], "scrollY"));
        let mut kept = Vec::new();
        for mut node in own {
            let (x, y, w, h) = (at(&node, "x") + dx, at(&node, "y") + dy, at(&node, "w"), at(&node, "h"));
            if x >= host.x + host.w || x + w < host.x || y >= host.y + host.h || y + h < host.y {
                continue;
            }
            node["id"] = json!(next + number(&node["id"]).unwrap_or(0));
            node["x"] = json!(x);
            node["y"] = json!(y);
            node["depth"] = json!(host.depth + 1 + node["depth"].as_u64().unwrap_or(0));
            node["frame"] = json!(next_frame + 1 + number(&node["frame"]).unwrap_or(0));
            kept.push(node);
        }
        under.insert(host.at, kept);
        if let Some(required) = child["required"].as_array() {
            let mut moved: Vec<Value> = required.iter().map(|field| shifted_y(field, dy)).collect();
            if let Some(page_required) = map["required"].as_array_mut() {
                page_required.append(&mut moved);
            }
        }
        let has_focus = child["hasFocus"] == true;
        if focus_in_frame && child["focus"].is_object() && (focus_from.is_none() || has_focus && focus_from == Some(false)) {
            map["focus"] = shifted(&child["focus"], dx, dy);
            focus_from = Some(has_focus);
        }
        parts.push(Part { frame: frame.id.clone(), host: host.id, base: next, count });
        next += count;
        next_frame += frames_inside + 1;
    }
    if !under.is_empty() {
        let mut joined = Vec::with_capacity(nodes.len());
        for (index, node) in nodes.into_iter().enumerate() {
            joined.push(node);
            if let Some(kept) = under.remove(&index) {
                joined.extend(kept);
            }
        }
        map["page"]["nodes"] = Value::Array(joined);
    }
    parts
}

/// A required field (`{label, answered, y}`) moved down by `dy`.
fn shifted_y(field: &Value, dy: f64) -> Value {
    let mut moved = field.clone();
    if let Some(y) = field["y"].as_f64() {
        moved["y"] = json!(y + dy);
    }
    moved
}

impl Page for Framed {
    fn frame(&self, page: PageId) -> Result<Frame, PageError> {
        self.inner.frame(page)
    }

    fn ready(&self, page: PageId) -> Result<(), PageError> {
        self.inner.ready(page)
    }

    fn script(&self, page: PageId, operation: &str, args: Value) -> Result<Value, PageError> {
        match operation {
            "snapshot" => self.snapshot(page),
            "measure" => self.measure(page),
            "choose" => self.choose(page, args),
            "target" => match number(&args[0]).and_then(|id| self.holder(page, id)) {
                Some((part, local)) => self.target(page, &part, local, args[1].as_bool().unwrap_or(false)),
                None => self.inner.script(page, operation, args),
            },
            "read" => {
                let id = number(&args);
                self.on_node(page, operation, args, id, |args, local| *args = json!(local))
            }
            "scroll" => {
                let id = number(&args[3]);
                self.on_node(page, operation, args, id, |args, local| args[3] = json!(local))
            }
            "paste" => {
                let id = number(&args["target"]["id"]);
                self.on_node(page, operation, args, id, |args, local| args["target"]["id"] = json!(local))
            }
            // The dropdown a click names is given the keyboard in the frame that holds it (`tab/dropdown.rs`).
            "input" if args["type"] == "dropdown" && args["id"].is_u64() => {
                let id = number(&args["id"]);
                self.on_node(page, operation, args, id, |args, local| args["id"] = json!(local))
            }
            _ => self.inner.script(page, operation, args),
        }
    }

    fn picture(&self, page: PageId) -> Result<Vec<u8>, PageError> {
        self.inner.picture(page)
    }

    fn real_input(&self) -> bool {
        self.inner.real_input()
    }

    fn input(&self, input: Input) -> Result<(), PageError> {
        self.inner.input(input)
    }

    fn navigate(&self, to: Navigation) -> Result<Value, PageError> {
        self.inner.navigate(to)
    }

    fn tab_state(&self) -> Result<Value, PageError> {
        self.inner.tab_state()
    }

    fn tabs(&self) -> Result<Value, PageError> {
        self.inner.tabs()
    }

    fn tab(&self, action: &Kind) -> Result<Value, PageError> {
        self.inner.tab(action)
    }

    fn open_research(&self, urls: Vec<String>) -> Result<Value, PageError> {
        self.inner.open_research(urls)
    }

    fn close_research(&self) {
        self.inner.close_research();
    }

    fn files(&self, ask: FileAsk) -> Result<Value, PageError> {
        // A file control's node is found by the main frame's script, which knows none of a joined frame's.
        if let FileAsk::Control { node, .. } = &ask
            && self.holder(PageId::Run, *node).is_some()
        {
            return Err(PageError::new("That file control is in a frame of another site, which Sid cannot hand a file yet."));
        }
        self.inner.files(ask)
    }

    fn session_fetch(&self, request: SessionFetch) -> Result<Value, PageError> {
        self.inner.session_fetch(request)
    }

    fn session_cookies(&self, address: &str) -> Result<Value, PageError> {
        self.inner.session_cookies(address)
    }

    fn site_page(&self, call: SitePage) -> Result<Value, PageError> {
        self.inner.site_page(call)
    }

    fn frames(&self, page: PageId) -> Result<Vec<ChildFrame>, PageError> {
        self.inner.frames(page)
    }

    fn frame_script(&self, page: PageId, frame: &str, operation: &str, args: Value) -> Result<Value, PageError> {
        self.inner.frame_script(page, frame, operation, args)
    }

    fn looked(&self) {
        self.inner.looked();
    }
}
