//! The run's browser over the platform's page (`Page`): it looks at the page (`Look`) and works it as a person would,
//! at the run's pace (`Pace`), with what the run was handed of the person's vault (`RunVault`, `Secrets`). It is the
//! run's `Browser`, and the `RunBrowser` the question loop drives. A scheduled task's run is held to the platform's
//! gate (`Judge`). Moved from Sid's desktop browser (`sidebar/agent/browser.rs` and its folder) as it was
//! (docs/agent-core.md H3.4 in the app).

mod act;
mod downloads;
mod dropdown;
mod handed;
mod keep;
mod private_form;
mod research;
mod session;
#[cfg(test)]
mod tests;

use std::time::Duration;

use serde_json::{Value, json};

use super::{Input, Look, MouseButton, MouseEvent, Pace, Page, PageId};
use crate::{
    action::{Action, Kind},
    conduct::RunBrowser,
    forms::{After, Filling, FormFill, PageForm},
    handed::RunVault,
    mission::{Teller, Told},
    observe::ReadPage,
    ports::{Browser, Error, ErrorKind},
    secrets::Secrets,
    sites,
};

/// Why a step was not run on a platform with no real input (a phone's web view), when the page script's events could
/// not do it either (a drag, a file picker): the person does it (docs/agent-core.md §8 in the app, the third decision).
const NO_REAL_INPUT: &str = "not run: this step needs a person's hand on the page. Ask the person to do it on the page, then go on";

/// The gate a run that nobody watches (a scheduled task's) is held to, on the platform's policy: what it may do alone,
/// what is refused, and what waits for the owner's yes.
pub trait Judge: Send + Sync {
    /// Whether the run may carry out `action` on the page at `page` (the address of the last look), whose document the
    /// run saw as `document` (the engine's id of it, and its address). `Ok(None)`: it may. `Ok(Some(why))`: it may not,
    /// and the model is told why. `Err`: the run is over (stopped, or nobody answered).
    fn judge(&self, action: &Action, page: &str, document: Option<&(String, String)>) -> Result<Option<String>, String>;
}

/// What the run's page looked like at its last look: the visible page as the model saw it (a data URL) and its address.
/// The views show it as the preview of the run's tab (docs/full-agent-harness.md §11 W4). It comes from the look the run
/// makes anyway, so a preview costs the page nothing, and it is not kept with the mission.
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub picture: String,
    pub url: String,
}

/// Where the run's previews go: the platform's, from the run's thread.
pub type Previews = std::sync::Arc<dyn Fn(Preview) + Send + Sync>;

/// The run's browser on the platform's page.
pub struct Tab {
    page: Box<dyn Page>,
    pace: Pace,
    teller: Teller,
    /// What the run knows of its page from its last look.
    look: Look,
    tabs: bool,
    pages_read: Vec<ReadPage>,
    runtime: Option<crate::repl::Runtime>,
    research: Vec<Value>,
    research_write: std::sync::Mutex<Option<super::ResearchWrite>>,
    diagnostics: Option<super::Diagnostics>,
    view: &'static str,
    /// What the run was handed of the person's vault: the files it may upload.
    vault: RunVault,
    /// The files of the chat, which it may upload too, and where what a page gives is kept.
    files: Option<crate::work::Workspace>,
    /// What the platform does with files, for a script that has one made into another.
    shop: std::sync::Arc<dyn crate::work::Workshop>,
    /// The downloads that are told, or that the page had before the run (`downloads.rs`).
    downloads: std::sync::Mutex<downloads::Known>,
    /// The words of the private notes the run was handed, typed by key.
    secrets: Secrets,
    /// Where the page showed one of them at the last look.
    shown_private: Vec<crate::secrets::PageBox>,
    /// Whether the page's file pickers are held back.
    holding: bool,
    /// The run has filled in a form and left its last field: a key that comes next is for that field (`act/fill.rs`).
    filled: bool,
    /// The last form the person's private details were typed into (`private_form.rs`).
    sent: Option<private_form::Sent>,
    /// The person chose Read only: actions that would change a page are not run.
    read_only: bool,
    /// A scheduled task's run is held to a gate: what it may do alone, and what waits for the owner.
    judge: Option<Box<dyn Judge>>,
    /// Where each look's picture goes, as the tab's preview.
    previews: Option<Previews>,
    /// How many times the person had taken the tab when the run last looked: an action planned on what it saw then
    /// is not run once they took it again (`Hand`).
    taken_at_look: u64,
}

impl Tab {
    /// The run's browser on `page`, at `pace`, telling the person what it does by `teller`. The frames of other sites
    /// the platform reads on the page are joined to its map (`frames.rs`).
    pub fn new(page: Box<dyn Page>, pace: Pace, teller: Teller) -> Self {
        Self {
            page: Box::new(super::frames::Framed::new(page)),
            pace,
            teller,
            look: Look::new(),
            tabs: false,
            pages_read: Vec::new(),
            runtime: None,
            research: Vec::new(),
            research_write: Default::default(),
            diagnostics: None,
            view: "unspecified",
            vault: RunVault::default(),
            files: None,
            shop: std::sync::Arc::new(crate::work::Nothing),
            downloads: std::sync::Mutex::default(),
            secrets: Secrets::default(),
            shown_private: Vec::new(),
            holding: false,
            filled: false,
            sent: None,
            read_only: false,
            judge: None,
            previews: None,
            taken_at_look: 0,
        }
    }

    pub fn with_view(mut self, view: &'static str) -> Self {
        self.view = view;
        self
    }

    fn diagnostic(&self, data: Value) {
        if let Some(log) = &self.diagnostics { log(data); }
    }

    pub fn with_tabs(mut self, tabs: bool) -> Self {
        self.tabs = tabs;
        self
    }

    /// Runs only actions that read: no click, typing, key, choice, drag or upload.
    pub fn reading_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// The browser with what the run was handed of the vault.
    pub fn with_vault(mut self, vault: RunVault, secrets: Secrets) -> Self {
        self.vault = vault;
        self.secrets = secrets;
        self
    }

    /// The browser held to a gate.
    pub fn with_judge(mut self, judge: Option<Box<dyn Judge>>) -> Self {
        self.judge = judge;
        self
    }

    /// The browser that hands each look's picture to `previews`.
    pub fn with_previews(mut self, previews: Option<Previews>) -> Self {
        self.previews = previews;
        self
    }

    pub fn check(&self) -> Result<(), String> {
        self.pace.check()
    }

    pub fn wait(&self, duration: Duration) -> Result<(), String> {
        self.pace.wait(duration)
    }

    /// Opens `url` in the run's tab.
    pub fn open(&mut self, url: &str) -> Result<(), Error> {
        let action = Action::new("open", Kind::Navigate { url: url.to_owned() });
        match self.act(std::slice::from_ref(&action))?.first() {
            Some(result) if !result.ok => Err(Error::new(ErrorKind::Browser, result.error.clone())),
            _ => Ok(()),
        }
    }

    /// Whether the run's tab already shows `url`.
    pub fn shows(&self, url: &str) -> bool {
        self.page.frame(PageId::Run).is_ok_and(|frame| sites::same_page(&frame.url, url))
    }

    pub fn hide_cursor(&self) {
        self.look.hide_cursor(&*self.page);
    }

    fn move_cursor(&mut self, x: f64, y: f64, click: bool) {
        self.look.move_cursor(&*self.page, x, y, click);
    }

    fn measured(&self) -> Result<Value, String> {
        self.look.measured(&*self.page)
    }

    /// Input on the run's page, as a person gives it: real input where the platform has it, else the events the page
    /// script gives the page in its place (`page_input.js`, H4.4). What those cannot do is the person's
    /// (`NO_REAL_INPUT`).
    fn input(&self, input: Input) -> Result<(), String> {
        if self.page.real_input() {
            self.page.input(input)?;
            return Ok(());
        }
        let answer = self.page.script(PageId::Run, "input", script_input(&input))?;
        match answer.get("error").and_then(Value::as_str) {
            Some(why) => Err(format!("{NO_REAL_INPUT} ({why})")),
            None => Ok(()),
        }
    }

    /// Whether the run may carry out `action`, by the gate it is held to (`Judge`) when it has one. `Ok(None)`: it may.
    /// `Ok(Some(error))`: it may not, and the model is told `error`. `Err`: the run is over.
    fn judge(&self, action: &Action) -> Result<Option<String>, String> {
        let Some(judge) = &self.judge else {
            return Ok(None);
        };
        let page = self.look.observation().map(|(url, _)| url.clone()).unwrap_or_default();
        judge.judge(action, &page, self.look.document())
    }
}

/// An input as the page script's `input` operation takes it (`page_input.js`).
fn script_input(input: &Input) -> Value {
    match input {
        Input::Mouse { event, x, y, button, held, clicks, modifiers } => json!({
            "type": "mouse",
            "event": match event {
                MouseEvent::Moved => "moved",
                MouseEvent::Pressed => "pressed",
                MouseEvent::Released => "released",
            },
            "x": x, "y": y,
            "button": match button {
                MouseButton::None => "none",
                MouseButton::Left => "left",
                MouseButton::Middle => "middle",
                MouseButton::Right => "right",
            },
            "held": held, "clicks": clicks, "modifiers": modifiers,
        }),
        Input::Wheel { x, y, dx, dy } => json!({"type": "wheel", "x": x, "y": y, "dx": dx, "dy": dy}),
        Input::Key { chord } => json!({"type": "key", "chord": chord}),
        Input::Text(text) => json!({"type": "text", "text": text}),
    }
}

impl RunBrowser for Tab {
    fn take_research_write(&mut self) -> Option<super::ResearchWrite> {
        self.research_write.get_mut().ok()?.take()
    }

    fn set_diagnostics(&mut self, log: super::Diagnostics) {
        self.look.diagnostics = Some(log.clone());
        self.diagnostics = Some(log);
        self.diagnostic(json!({"phase":"browser.start","view":self.view,"readOnly":self.read_only,"tabs":self.tabs}));
    }

    fn stage_research(&mut self, batch: Value) -> bool {
        self.research.push(batch);
        true
    }

    fn work_with(&mut self, files: crate::work::Workspace) {
        self.files = Some(files);
        self.know_downloads();
    }

    fn work_in(&mut self, shop: std::sync::Arc<dyn crate::work::Workshop>) {
        self.shop = shop;
    }

    fn tell(&self, told: Told) {
        self.teller.tell(told);
    }

    fn tell_through(&mut self, teller: Teller) {
        self.teller = teller;
    }

    fn check(&self) -> Result<(), String> {
        Tab::check(self)
    }

    fn wait(&self, duration: Duration) -> Result<(), String> {
        Tab::wait(self, duration)
    }

    fn open(&mut self, url: &str) -> Result<(), Error> {
        Tab::open(self, url)
    }

    fn shows(&self, url: &str) -> bool {
        Tab::shows(self, url)
    }

    fn hide_cursor(&self) {
        Tab::hide_cursor(self);
    }

    fn release_pickers(&mut self) {
        Tab::release_pickers(self);
    }

    fn keep_secret(&self, key: &str, value: &str) {
        Tab::keep_secret(self, key, value);
    }

    fn forget_secret(&self, key: &str) {
        self.secrets.forget(key);
    }

    fn mind_passwords(&self) {
        // A page that is on its way to another has none to keep.
        let _ = self.page.script(PageId::Run, "mind_passwords", Value::Null);
    }

    fn forms(&mut self) -> Result<Vec<PageForm>, String> {
        Tab::forms(self)
    }

    fn fill_form(&mut self, fill: &FormFill) -> Result<Filling, String> {
        Tab::fill_form(self, fill)
    }

    fn after_form(&mut self, sent: &PageForm, limit: Duration) -> Result<After, String> {
        Tab::after_form(self, sent, limit)
    }

    fn focus_survey(&mut self, focus: Vec<f64>) {
        self.look.focus_survey(focus);
    }
}
