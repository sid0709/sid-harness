//! What a run does on the page with what it was handed of the person's vault: hands a file control the copy of a file
//! the vault keeps (`RunVault`), types the words of a private note by its key (`Secrets`), and holds the page's file
//! pickers back meanwhile. Moved from Sid's desktop browser (`browser/vault.rs`) as it was.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::Tab;
use crate::{
    action::{Action, Kind, Target},
    browse::{FileAsk, FileHandle, Input, PageId},
};

/// How long a click is given to open the page's file picker.
const PICKER_WAIT: Duration = Duration::from_secs(3);
/// How often the held picker is looked for meanwhile.
const PICKER_LOOK: Duration = Duration::from_millis(50);
/// How long a click is given before it is asked whether it opened a picker.
const PICKER_SETTLE: Duration = Duration::from_millis(110);
/// How long a page is given to take a file it was handed.
const ATTACHED_SETTLE: Duration = Duration::from_millis(300);

const NO_FILE: &str = "the task has no file to upload";
const DISABLED: &str = "the file control is disabled: the page does not take a file there yet";
const NO_PICKER: &str = "the click did not open a file picker";
const NO_CONTROL: &str = "the browser did not say which control asked for the file";

impl Tab {
    /// Keeps the words of a detail the person gave privately, to be typed by its key.
    pub fn keep_secret(&self, key: &str, value: &str) {
        self.secrets
            .set(BTreeMap::from([(key.to_owned(), value.to_owned())]));
    }

    /// Why an action that types a private detail cannot run, when the run was not handed it.
    pub(super) fn missing_detail(&self, action: &Action) -> Option<String> {
        match &action.kind {
            Kind::Type {
                vault: Some(key), ..
            } if self.secrets.get(key).is_none() => Some(format!(
                "the value of the vault detail {key:?} was not handed to the runner by the app, so it was not typed"
            )),
            _ => None,
        }
    }

    /// Types the words of the private detail `key` into the field that has the focus, which may
    /// be a password box.
    pub(super) fn type_detail(&self, key: &str, state: &Value) -> Result<(), String> {
        let value = self
            .secrets
            .get(key)
            .ok_or_else(|| "The private detail is not at hand.".to_owned())?;
        self.type_kept(value, state)
    }

    /// Types words of a private detail, or a part of them, into the field that has the focus.
    pub(super) fn type_kept(&self, value: String, state: &Value) -> Result<(), String> {
        takes_text(&value, true, state)?;
        // The page script is told before: what is typed may move the keyboard on to the next field.
        let _ = self.page.script(PageId::Run, "private", Value::Null);
        self.input(Input::Text(value))?;
        // The field shows the value from now on, maybe where the map cannot read it: it is painted over while the page
        // stays the same.
        if let Some(place) = focus_box(state) {
            self.secrets.typed_into(state["url"].as_str().unwrap_or(""), place);
        }
        Ok(())
    }

    /// Types `text` into the field that has the focus; a secret may go into a password box.
    pub(super) fn type_text(&self, text: &str, secret: bool, state: &Value) -> Result<(), String> {
        takes_text(text, secret, state)?;
        // A field that held a private detail is an ordinary one again with these words in it.
        if self.secrets.any_typed() {
            let _ = self.page.script(PageId::Run, "private", json!({"words": text}));
        }
        self.input(Input::Text(text.to_owned()))?;
        Ok(())
    }

    /// File pickers are held back while the run acts, so that none opens in front of the person.
    pub(super) fn hold_pickers(&mut self) {
        if self.look.ready() && self.page.files(FileAsk::Hold(true)).is_ok() {
            self.holding = true;
        }
    }

    /// Lets the page's file pickers open again, for the person.
    pub fn release_pickers(&mut self) {
        if std::mem::take(&mut self.holding) {
            let _ = self.page.files(FileAsk::Hold(false));
        }
    }

    /// Whether a click just made opened a file picker, which was held back.
    pub(super) fn opened_picker(&self) -> bool {
        self.holding
            && self.wait(PICKER_SETTLE).is_ok()
            && self.take_chooser().is_ok_and(|asked| !asked.is_null())
    }

    /// Where a file the run may hand a page is: one of the chat, or one the person's vault keeps.
    pub(super) fn path_of(&self, resource: &str) -> Option<PathBuf> {
        match resource.strip_prefix(crate::work::UPLOADED) {
            Some(name) => self.files.as_ref().and_then(|files| files.path(name)),
            None => self.vault.file_for(resource).map(Path::to_path_buf),
        }
    }

    /// Hands the page the file the upload names, and says which it was: straight to the file
    /// control the target is or holds, else through the picker a click on it opens.
    pub(super) fn upload(
        &mut self,
        action: &Action,
        resource: &str,
        at: (f64, f64),
    ) -> Result<String, String> {
        let path = self.path_of(resource).ok_or_else(|| NO_FILE.to_owned())?;
        let attached = format!("attached {}", self.label_of(&path));
        let file = path
            .to_str()
            .ok_or_else(|| "The file's path cannot be handed to the page.".to_owned())?
            .to_owned();
        // "seen" entries come from a picture and have no live DOM node.
        if let Some(target) = action
            .target
            .as_ref()
            .filter(|target| target.role != "seen")
            && self.set_file_control(target, &file)?
        {
            self.wait(ATTACHED_SETTLE)?;
            return Ok(attached);
        }
        self.hold_pickers();
        // A picker held for an earlier click is not this one's.
        self.take_chooser()?;
        let point = self.point(action, at)?;
        self.click(point, "left", 1, 0)?;
        let asked = self.wait_for_chooser()?;
        let node = asked["backendNodeId"]
            .as_i64()
            .ok_or_else(|| NO_CONTROL.to_owned())?;
        self.page.files(FileAsk::Set {
            control: FileHandle::Node(node),
            path: PathBuf::from(file),
        })?;
        self.wait(ATTACHED_SETTLE)?;
        Ok(attached)
    }

    /// Hands the file to the file control the node is or holds. False when it is none, or would
    /// not take it, and the node is to be clicked as a person would.
    fn set_file_control(&self, target: &Target, file: &str) -> Result<bool, String> {
        let found = self.page.files(FileAsk::Control {
            node: target.id,
            role: target.role.clone(),
            name: target.name.clone(),
        })?;
        let Some(control) = found.as_str() else {
            return Ok(false);
        };
        let disabled = self
            .page
            .files(FileAsk::Disabled(FileHandle::Object(control.to_owned())))?;
        if disabled.as_bool() == Some(true) {
            return Err(DISABLED.into());
        }
        Ok(self
            .page
            .files(FileAsk::Set {
                control: FileHandle::Object(control.to_owned()),
                path: PathBuf::from(file),
            })
            .is_ok())
    }

    fn take_chooser(&self) -> Result<Value, String> {
        Ok(self.page.files(FileAsk::TakeChooser)?)
    }

    fn wait_for_chooser(&self) -> Result<Value, String> {
        let deadline = Instant::now() + PICKER_WAIT;
        loop {
            let asked = self.take_chooser()?;
            if !asked.is_null() {
                return Ok(asked);
            }
            if Instant::now() >= deadline {
                return Err(NO_PICKER.into());
            }
            self.wait(PICKER_LOOK)?;
        }
    }

    /// Where the person keeps the file, else its name.
    fn label_of(&self, path: &Path) -> String {
        self.vault.label_of(path).map_or_else(
            || {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            },
            str::to_owned,
        )
    }
}

/// Why `text` cannot be typed where the keyboard is, as the page measured it.
fn takes_text(text: &str, secret: bool, state: &Value) -> Result<(), String> {
    let focused = state["editable"].as_bool() == Some(true)
        || secret && state["secretField"].as_bool() == Some(true);
    if !focused {
        return Err("No editable field has focus.".into());
    }
    if !secret && state["offscreenEditor"] == true && text.contains(['\t', '\n', '\r']) {
        return Err("The active editor is off screen. Use the site's table writing skill or paste a table and verify the saved cells.".into());
    }
    Ok(())
}

/// The focused control's box in page coordinates, from what the page measured (`page.js`: `focusBox` on the screen,
/// and the page's scroll).
fn focus_box(state: &Value) -> Option<crate::secrets::PageBox> {
    let found = &state["focusBox"];
    let number = |value: &Value| value.as_f64().filter(|n| n.is_finite());
    let (x, y, w, h) = (number(&found["x"])?, number(&found["y"])?, number(&found["w"])?, number(&found["h"])?);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let scroll = |key: &str| number(&state["viewport"][key]).unwrap_or(0.0);
    Some(crate::secrets::PageBox { x: x + scroll("scrollX"), y: y + scroll("scrollY"), w, h })
}
