//! The actions on the run's page: the pointer, the keys and the text as a person gives them, what the page script does
//! (scrolling, reading, choosing, pasting), what the browser does (going to a page, back, forward, finding), a session
//! script, and the run's tabs. Moved from Sid's desktop browser (`browser/actions.rs`) as it was.

mod form;
mod port;
use form::FieldStep;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use serde_json::json;

use super::Tab;
use crate::{
    action::{Action, Kind},
    browse::{BLANK, Input, MouseButton, MouseEvent, Navigation, PageId, web_address},
    mission::Told,
    observe::{ActionResult, Observation, Opened, Viewport},
    ports::{Browser, Error, ErrorKind},
    words::t,
};

const COVERED: &str = "The control is covered on the live page. Scroll to uncover it or use a different control.";

impl Tab {
    pub(super) fn scroll(
        &self,
        x: f64,
        y: f64,
        absolute: bool,
        id: Option<u32>,
    ) -> Result<(), String> {
        crate::browse::scroll(&*self.page, x, y, absolute, id)
    }

    fn mouse(
        &self,
        kind: &str,
        point: (f64, f64),
        button: &str,
        held: u8,
        count: u8,
        modifiers: u8,
    ) -> Result<(), String> {
        let (x, y) = point;
        let event = match kind {
            "mousePressed" => MouseEvent::Pressed,
            "mouseReleased" => MouseEvent::Released,
            _ => MouseEvent::Moved,
        };
        let button = match button {
            "left" => MouseButton::Left,
            "middle" => MouseButton::Middle,
            "right" => MouseButton::Right,
            _ => MouseButton::None,
        };
        self.input(Input::Mouse {
            event,
            x,
            y,
            button,
            held,
            clicks: count,
            modifiers,
        })?;
        Ok(())
    }

    fn in_viewport(&self, x: f64, y: f64) -> Result<(f64, f64), String> {
        let viewport = self
            .look
            .observation()
            .map(|(_, viewport)| *viewport)
            .unwrap_or_default();
        if (0.0..f64::from(viewport.width)).contains(&x)
            && (0.0..f64::from(viewport.height)).contains(&y)
        {
            Ok((x, y))
        } else {
            Err("The action is outside the current viewport.".into())
        }
    }

    pub(super) fn point(
        &self,
        action: &Action,
        fallback: (f64, f64),
    ) -> Result<(f64, f64), String> {
        if let Some(target) = &action.target {
            let point = self
                .page
                .script(PageId::Run, "target", json!([target.id, true]))?;
            let role = point["role"].as_str().unwrap_or_default();
            let name = point["name"].as_str().unwrap_or_default();
            if role == target.role && (target.name.is_empty() || name == target.name) {
                if let (Some(x), Some(y)) = (point["x"].as_f64(), point["y"].as_f64()) {
                    return self.in_viewport(x, y);
                }
                if point["covered"].as_bool() == Some(true) {
                    if role == "link"
                        && !name.is_empty()
                        && matches!(&action.kind, Kind::Click { modifiers, .. } if modifiers.is_empty())
                        && !action.commits
                        && action.commit == crate::action::Commit::None
                        && let Some(href) = point["href"]
                            .as_str()
                            .filter(|href| href.len() <= 2048)
                            .and_then(web_address)
                    {
                        return Err(format!(
                            "The link is covered on the live page. Its verified destination is {href:?}. If the task only needs to read that page, open this address directly. Otherwise uncover the control first."
                        ));
                    }
                    return Err(COVERED.into());
                }
            }
            // "seen" entries come from a picture and have no live DOM node.
            if target.role != "seen" {
                return Err("The control moved, changed, or is covered.".into());
            }
        }
        self.in_viewport(fallback.0, fallback.1)
    }

    pub(super) fn click(&mut self, point: (f64, f64), button: &str, clicks: u8, mods: u8) -> Result<(), String> {
        self.move_cursor(point.0, point.1, false);
        self.wait(Duration::from_millis(165))?;
        self.measured()?;
        self.send_click(point, button, clicks, mods)
    }

    fn send_click(&mut self, point: (f64, f64), button: &str, clicks: u8, mods: u8) -> Result<(), String> {
        self.mouse("mouseMoved", point, "none", 0, 0, mods)?;
        let held = if button == "right" { 2 } else { 1 };
        for count in 1..=clicks {
            self.mouse("mousePressed", point, button, held, count, mods)?;
            self.mouse("mouseReleased", point, button, 0, count, mods)?;
        }
        self.move_cursor(point.0, point.1, true);
        Ok(())
    }

    fn act_one(&mut self, action: &Action, field: FieldStep<'_>, measured: Option<serde_json::Value>) -> Result<String, String> {
        if action.kind.is_tab() {
            if !self.tabs {
                return Err("Tab actions are unavailable in this run.".into());
            }
            self.release_pickers();
            self.hide_cursor();
            let result = self.page.tab(&action.kind)?;
            if result["switched"].as_bool() == Some(true) {
                self.look.reset_page();
            }
            return Ok(String::new());
        }
        match &action.kind {
            Kind::ReadPages { urls, .. } => return self.read_pages(urls),
            Kind::Wait { ms } => {
                self.wait(Duration::from_millis((*ms).min(10_000)))?;
                return Ok(String::new());
            }
            Kind::Navigate { url } => {
                let url = web_address(url)
                    .filter(|url| url != BLANK)
                    .ok_or_else(|| "Sid can navigate to HTTP and HTTPS addresses.".to_owned())?;
                if self
                    .look
                    .observation()
                    .is_some_and(|(current, _)| *current == url)
                {
                    return Ok(String::new());
                }
                self.page.navigate(Navigation::Load(url))?;
                self.look.navigated();
                self.wait(Duration::from_millis(450))?;
                return Ok(String::new());
            }
            Kind::Back => {
                self.page.navigate(Navigation::Back)?;
                self.look.navigated();
                self.wait(Duration::from_millis(320))?;
                return Ok(String::new());
            }
            Kind::Forward => {
                self.page.navigate(Navigation::Forward)?;
                self.look.navigated();
                self.wait(Duration::from_millis(320))?;
                return Ok(String::new());
            }
            Kind::Reload { hard } => {
                self.page.navigate(Navigation::Reload {
                    ignore_cache: *hard,
                })?;
                self.look.navigated();
                self.wait(Duration::from_millis(320))?;
                return Ok(String::new());
            }
            Kind::Stop => {
                self.page.navigate(Navigation::Stop)?;
                return Ok(String::new());
            }
            Kind::Find { text, next } => {
                self.page.navigate(Navigation::Find {
                    text: text.clone(),
                    forward: true,
                    next: *next,
                })?;
                return Ok(format!("Looking for {text:?}."));
            }
            Kind::Eval {
                origin,
                source,
                write,
                skills,
                allowed,
            } => {
                if !origin.is_empty() {
                    self.signed_in(origin)?;
                }
                // Read only lets a script read, whatever leave the run has for the site; the
                // requests that can change something are held where they are asked for.
                let script = crate::repl::Script {
                    origin: (!origin.is_empty()).then(|| origin.clone()),
                    source: source.clone(),
                    write: *write && !self.read_only,
                    skills: skills.clone(),
                    allowed: allowed.clone(),
                    read_only: self.read_only,
                };
                if self.runtime.is_none() {
                    self.runtime = Some(crate::repl::Runtime::start()?);
                }
                let research = std::mem::take(&mut self.research);
                let answer = self.runtime.as_ref().unwrap().run(&script, &mut super::session::Signed(self), research);
                return match answer {
                    Err(held) if self.read_only && held == crate::repl::NEEDS_LEAVE => {
                        Err(READ_ONLY_SCRIPT.into())
                    }
                    answer => answer,
                };
            }
            Kind::Search { query } => {
                let mut url = url::Url::parse("https://www.google.com/search")
                    .map_err(|err| err.to_string())?;
                url.query_pairs_mut().append_pair("q", query);
                let url = url.to_string();
                if self
                    .look
                    .observation()
                    .is_some_and(|(current, _)| *current == url)
                {
                    return Ok(String::new());
                }
                self.page.navigate(Navigation::Load(url))?;
                self.look.navigated();
                self.wait(Duration::from_millis(450))?;
                return Ok("Opened the search results in this tab.".into());
            }
            _ => {}
        }
        self.look.ready_to_act()?;
        let state = match measured { Some(state) => state, None => self.measured()? };
        let state = match field {
            FieldStep::Type(click) => self.check_field(click, state)?,
            _ if matches!(action.kind, Kind::Type { .. }) => self.direct_field(action, state)?,
            _ => state,
        };
        if action.point().is_some()
            && action.target.is_none()
            && action.scroll_to.is_none()
            && let Some((_, viewport)) = self.look.observation()
            && let Ok(current) = serde_json::from_value::<Viewport>(state["viewport"].clone())
            && ((current.scroll_y - viewport.scroll_y).abs() > 2.
                || (current.scroll_x - viewport.scroll_x).abs() > 2.)
        {
            return Err(
                "The page scrolled after Sid looked. A fresh observation is needed.".into(),
            );
        }
        if let Some(y) = action.scroll_to {
            self.scroll(
                state["viewport"]["scrollX"].as_f64().unwrap_or(0.),
                y,
                true,
                None,
            )?;
            self.wait(Duration::from_millis(70))?;
        }
        match &action.kind {
            Kind::Click { x, y, modifiers }
            | Kind::DoubleClick { x, y, modifiers }
            | Kind::TripleClick { x, y, modifiers }
            | Kind::RightClick { x, y, modifiers } => {
                if matches!(field, FieldStep::Click) {
                    self.click_field(action, (*x, *y))?;
                    return Ok(String::new());
                }
                let point = self.point(action, (*x, *y))?;
                let (button, clicks) = match action.kind {
                    Kind::RightClick { .. } => ("right", 1),
                    Kind::DoubleClick { .. } => ("left", 2),
                    Kind::TripleClick { .. } => ("left", 3),
                    _ => ("left", 1),
                };
                // A native dropdown takes the keyboard without its list (`dropdown.rs`).
                let plain = (button, clicks) == ("left", 1) && modifiers.is_empty();
                if !(plain && self.focus_dropdown(action, point)?) {
                    self.click(point, button, clicks, crate::browse::modifiers(modifiers))?;
                }
            }
            Kind::Hover { x, y, modifiers } => {
                let point = self.point(action, (*x, *y))?;
                self.move_cursor(point.0, point.1, false);
                self.mouse(
                    "mouseMoved",
                    point,
                    "none",
                    0,
                    0,
                    crate::browse::modifiers(modifiers),
                )?;
            }
            Kind::Drag { path, modifiers } => {
                let path: Vec<_> = path
                    .iter()
                    .map(|point| self.in_viewport(point.x, point.y))
                    .collect::<Result<_, _>>()?;
                let (first, rest) = path
                    .split_first()
                    .filter(|(_, rest)| !rest.is_empty())
                    .ok_or_else(|| "A drag needs a start and end point.".to_owned())?;
                let mods = crate::browse::modifiers(modifiers);
                self.move_cursor(first.0, first.1, false);
                self.wait(Duration::from_millis(165))?;
                self.measured()?;
                self.mouse("mouseMoved", *first, "none", 0, 0, mods)?;
                self.mouse("mousePressed", *first, "left", 1, 1, mods)?;
                let mut last = *first;
                let movement = rest.iter().try_for_each(|&point| {
                    self.move_cursor(point.0, point.1, false);
                    self.mouse("mouseMoved", point, "left", 1, 0, mods)?;
                    last = point;
                    Ok::<_, String>(())
                });
                let release = self.mouse("mouseReleased", last, "left", 0, 1, mods);
                movement.and(release)?;
            }
            Kind::Type {
                vault: Some(key), ..
            } => self.type_detail(key, &state)?,
            Kind::Type { text, secret, .. } => self.type_text(text, *secret, &state)?,
            Kind::Paste {
                text,
                table,
                replace,
                find,
            } => {
                if !self.tabs || (*replace && action.target.is_none()) {
                    return Err("This insertion needs an available editor and a target when replacing text.".into());
                }
                if let Some(target) = &action.target {
                    let point = self.point(action, (0.0, 0.0))?;
                    if target.role == "seen" {
                        return Err("Use an editor identified by the page map.".into());
                    }
                    self.click(point, "left", 1, 0)?;
                }
                // The Markdown as the editor's own blocks: the HTML it is given, and the words of each block and the cells of
                // each table, which the page reads back. A whole field takes the text as it is.
                let mut written = if *replace {
                    crate::browse::markdown::Written::default()
                } else {
                    crate::browse::markdown::written(text)
                };
                if !table.is_empty() {
                    crate::browse::markdown::push_table(table, &mut written);
                }
                let inserted = self.page.script(PageId::Run, "paste", json!({
                        "target": action.target, "text": text, "table": table, "replace": replace, "find": find,
                        "html": written.html, "pieces": written.pieces, "tables": written.tables,
                    }))?;
                if inserted["ok"].as_bool() != Some(true) {
                    return Err(inserted["error"]
                        .as_str()
                        .unwrap_or("The insertion could not be verified.")
                        .to_owned());
                }
                return Ok("The browser verified the inserted content in the editor.".into());
            }
            Kind::Upload { x, y, resource, .. } => {
                return self.upload(action, resource, (*x, *y));
            }
            Kind::Key { keys } => {
                for chord in keys.split_whitespace() {
                    self.dropdown_key(chord)?;
                    self.input(Input::Key {
                        chord: chord.to_owned(),
                    })?;
                }
            }
            Kind::Scroll {
                x,
                y,
                dx,
                dy,
                to,
                node,
            } => {
                let node = node.as_ref().map(|target| target.id);
                if let Some(top) = to {
                    self.scroll(
                        state["viewport"]["scrollX"].as_f64().unwrap_or(0.),
                        *top,
                        true,
                        node,
                    )?;
                } else if let (None, Some(x), Some(y)) = (node, *x, *y) {
                    let (x, y) = self.in_viewport(x, y)?;
                    self.move_cursor(x, y, false);
                    self.input(Input::Wheel {
                        x,
                        y,
                        dx: *dx,
                        dy: *dy,
                    })?;
                } else {
                    self.scroll(*dx, *dy, false, node)?;
                }
                self.wait(Duration::from_millis(130))?;
            }
            Kind::Read => {
                let target = action
                    .target
                    .as_ref()
                    .ok_or_else(|| "No target was provided to read.".to_owned())?;
                let read = self.page.script(PageId::Run, "read", json!(target.id))?;
                let text = read
                    .as_str()
                    .or_else(|| read["text"].as_str())
                    .ok_or_else(|| "The text is no longer on the page.".to_owned())?;
                return Ok(match read["href"].as_str().and_then(web_address) {
                    Some(url) => format!("{text} — destination {url}"),
                    None => text.to_owned(),
                });
            }
            Kind::Choose { option, .. } => {
                // The dropdown the choice names takes the keyboard first, with no list (`dropdown.rs`).
                self.focus_chosen(action)?;
                let result = self.page.script(PageId::Run, "choose", json!(option))?;
                return result.as_str().map(str::to_owned).ok_or_else(|| "The focused native menu did not contain that option. For a custom menu, open it and click the option.".into());
            }
            _ => return Err("This action is unavailable in the current-tab Agent Panel.".into()),
        }
        Ok(String::new())
    }
}

/// Whether an action is one a page may answer by opening its file picker.
/// Why an action was not run in Read only mode.
const READ_ONLY: &str = "not run: the person set the agent to Read only, so it may read, scroll, open and search pages but not click, type, choose, drag or upload";

/// Why a script stopped in Read only mode: the requests it sent before were reads.
const READ_ONLY_SCRIPT: &str = "stopped: the person set the agent to Read only, so a script may read (GET and HEAD requests) but not send a request that can change something";

/// Whether an action could change a page or send something: Read only runs none of these. A
/// script runs, and is held at its first request that could change something (`Kind::Eval`).
pub(super) fn changes_page(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Click { .. }
            | Kind::DoubleClick { .. }
            | Kind::TripleClick { .. }
            | Kind::RightClick { .. }
            | Kind::Drag { .. }
            | Kind::Type { .. }
            | Kind::Paste { .. }
            | Kind::Key { .. }
            | Kind::Upload { .. }
            | Kind::Choose { .. }
    )
}

fn may_open_picker(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Click { .. }
            | Kind::DoubleClick { .. }
            | Kind::TripleClick { .. }
            | Kind::RightClick { .. }
            | Kind::Key { .. }
    )
}

fn browser_error(message: String) -> Error {
    Error::new(ErrorKind::Browser, message)
}
