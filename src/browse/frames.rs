//! The frames of other sites on a page, joined to its map. Chromium keeps a frame that shows another site's document (an
//! account form a site embeds from its sign-in domain) in a process of its own, which the page script of the main frame
//! cannot enter: the map held only the frame's box, the run filled such a form blind, from the picture, and "choose"
//! found no dropdown in it (2026-12-20: Apple's Create Your Apple Account form, five minutes and no birthday). The
//! platform runs the page script in each such frame (`Page::frames`, `Page::frame_script`); `Framed` puts the frame's
//! nodes into the map under the frame's element, numbered after the page's own, and sends each operation on one of
//! them, or on the control that has the keyboard there, to the frame that holds it. Every other ask goes to the
//! platform as it came.

mod fill;
mod forms;
mod join;
mod place;
mod rest;
#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    sync::{Mutex, atomic::AtomicBool},
};

use serde_json::{Value, json};

use super::{Asked, ChildFrame, Download, FileAsk, Frame, Input, Navigation, Page, PageError, PageId, SessionFetch, Shot, SitePage};
use crate::action::Kind;
use join::join;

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
    /// The last thing the run did to a control was done in a joined frame.
    inside: AtomicBool,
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
        Self { inner, joined: Mutex::default(), inside: AtomicBool::new(false) }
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
            // The id in a child document is local to it. A focus outside the joined map
            // has no matching id; never compare its local number against the parent.
            state["focusId"] = json!(part.as_ref().and_then(|part| {
                number(&inner["focusId"]).filter(|n| *n > 0 && *n <= part.count)
                    .and_then(|n| part.base.checked_add(n))
            }).unwrap_or(0));
            // Without the frame's place the whole frame stays the focused box: more is painted over, never less.
            if let Some(placed) = part.and_then(|part| self.placed(page, &part)) {
                state["focusBox"] = shifted(&inner["focusBox"], placed.x, placed.y);
            }
        }
        Ok(state)
    }

    /// Runs an operation on the control that has the keyboard (an option chosen in a dropdown, a field told what is typed
    /// into it): the page's own, else, when the page answers null, the one in the frame of another site that has it.
    fn at_keyboard(&self, page: PageId, operation: &str, args: Value) -> Result<Value, PageError> {
        let answer = self.inner.script(page, operation, args.clone())?;
        if !answer.is_null() {
            return Ok(answer);
        }
        let state = self.inner.script(page, "measure", Value::Null)?;
        match self.focused(page, &state) {
            Some((frame, _, _)) => self.inner.frame_script(page, &frame, operation, args),
            None => Ok(answer),
        }
    }

    /// Has the page, and each frame joined to its last map, keep its password boxes in mind (`page_private.js`).
    fn mind_passwords(&self, page: PageId) -> Result<Value, PageError> {
        for part in self.parts(page) {
            // One that is gone has none.
            let _ = self.inner.frame_script(page, &part.frame, "mind_passwords", Value::Null);
        }
        self.inner.script(page, "mind_passwords", Value::Null)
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

impl Page for Framed {
    fn frame(&self, page: PageId) -> Result<Frame, PageError> {
        self.inner.frame(page)
    }

    fn ready(&self, page: PageId) -> Result<(), PageError> {
        self.inner.ready(page)
    }

    fn script(&self, page: PageId, operation: &str, args: Value) -> Result<Value, PageError> {
        self.works_at(page, operation, &args);
        match operation {
            "snapshot" => self.snapshot(page),
            "measure" => self.measure(page),
            "rest" => self.rest(page, args),
            "choose" | "private" => self.at_keyboard(page, operation, args),
            "mind_passwords" => self.mind_passwords(page),
            "fill" => self.fill(page, args),
            "forms" => self.forms(page),
            "form_field" => {
                let id = number(&args["id"]);
                self.on_node(page, operation, args, id, |args, local| args["id"] = json!(local))
            }
            "target" => match number(&args[0]).and_then(|id| self.holder(page, id)) {
                Some((part, local)) => self.target(page, &part, local, args[1].as_bool().unwrap_or(false)),
                None => self.inner.script(page, operation, args),
            },
            "read" => {
                let id = number(&args);
                self.on_node(page, operation, args, id, |args, local| *args = json!(local))
            }
            "box" => match number(&args).and_then(|id| self.holder(page, id)) {
                Some((part, local)) => self.box_of(page, &part, local),
                None => self.inner.script(page, operation, args),
            },
            "scroll" => {
                let id = number(&args[3]);
                self.on_node(page, operation, args, id, |args, local| args[3] = json!(local))
            }
            "paste" => {
                let id = number(&args["target"]["id"]);
                self.on_node(page, operation, args, id, |args, local| args["target"]["id"] = json!(local))
            }
            "input" if args["type"] == "refocus" || args["type"] == "focusField" => {
                if let Some((part, local)) = number(&args["id"]).and_then(|id| self.holder(page, id)) {
                    let Some(place) = self.placed(page, &part) else { return Ok(json!(false)) };
                    let mut args = args;
                    args["id"] = json!(local);
                    args["x"] = json!(args["x"].as_f64().unwrap_or(-1.) - place.x);
                    args["y"] = json!(args["y"].as_f64().unwrap_or(-1.) - place.y);
                    self.inner.frame_script(page, &part.frame, operation, args)
                } else {
                    self.inner.script(page, operation, args)
                }
            }
            // The dropdown a click names is given the keyboard in the frame that holds it (`tab/dropdown.rs`), and a field typed into
            // again is asked there for what it holds (`tab/act/form.rs`).
            "input" if (args["type"] == "dropdown" || args["type"] == "retype") && args["id"].is_u64() => {
                let id = number(&args["id"]);
                self.on_node(page, operation, args, id, |args, local| args["id"] = json!(local))
            }
            // One clicked by its place is asked of the frame under the point when the page has none there (`place.rs`).
            "input" if args["type"] == "dropdown" && args["x"].is_number() => self.dropdown_at(page, args),
            _ => self.inner.script(page, operation, args),
        }
    }

    fn picture(&self, page: PageId) -> Result<Vec<u8>, PageError> {
        self.inner.picture(page)
    }

    fn shot(&self, shot: Shot) -> Result<Vec<u8>, PageError> {
        self.inner.shot(shot)
    }

    fn downloads(&self) -> Result<Vec<Download>, PageError> {
        self.inner.downloads()
    }

    fn download(&self, url: &str) -> Result<(), PageError> {
        self.inner.download(url)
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

    fn asked(&self, page: PageId) -> Option<Vec<Asked>> {
        self.asks(page)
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
