//! The run's browser over the platform's page (`Page`): it looks at the page (`Look`) and works it as a person would,
//! at the run's pace (`Pace`), with what the run was handed of the person's vault (`RunVault`, `Secrets`). It is the
//! run's `Browser`, and the `RunBrowser` the question loop drives. A scheduled task's run is held to the platform's
//! gate (`Judge`). Moved from Sid's desktop browser (`sidebar/agent/browser.rs` and its folder) as it was
//! (docs/agent-core.md H3.4 in the app).

mod act;
mod handed;
mod research;
mod session;
#[cfg(test)]
mod tests;

use std::time::Duration;

use serde_json::Value;

use super::{Input, Look, Pace, Page, PageId};
use crate::{
    action::{Action, Kind},
    conduct::RunBrowser,
    handed::RunVault,
    mission::{Teller, Told},
    observe::ReadPage,
    ports::{Browser, Error, ErrorKind},
    secrets::Secrets,
    sites,
};

/// Why a step that needs real input was not run on a platform that has none (a phone's web view): the person does it
/// (docs/agent-core.md §8 in the app, the third decision).
const NO_REAL_INPUT: &str = "not run: this browser cannot click, type or press keys on the page as a person does. Ask the person to do this step on the page, then go on";

/// The gate a run that nobody watches (a scheduled task's) is held to, on the platform's policy: what it may do alone,
/// what is refused, and what waits for the owner's yes.
pub trait Judge: Send + Sync {
    /// Whether the run may carry out `action` on the page at `page` (the address of the last look), whose document the
    /// run saw as `document` (the engine's id of it, and its address). `Ok(None)`: it may. `Ok(Some(why))`: it may not,
    /// and the model is told why. `Err`: the run is over (stopped, or nobody answered).
    fn judge(&self, action: &Action, page: &str, document: Option<&(String, String)>) -> Result<Option<String>, String>;
}

/// The run's browser on the platform's page.
pub struct Tab {
    page: Box<dyn Page>,
    pace: Pace,
    teller: Teller,
    /// What the run knows of its page from its last look.
    look: Look,
    tabs: bool,
    pages_read: Vec<ReadPage>,
    /// What the run was handed of the person's vault: the files it may upload.
    vault: RunVault,
    /// The words of the private notes the run was handed, typed by key.
    secrets: Secrets,
    /// Whether the page's file pickers are held back.
    holding: bool,
    /// The person chose Read only: actions that would change a page are not run.
    read_only: bool,
    /// A scheduled task's run is held to a gate: what it may do alone, and what waits for the owner.
    judge: Option<Box<dyn Judge>>,
}

impl Tab {
    /// The run's browser on `page`, at `pace`, telling the person what it does by `teller`.
    pub fn new(page: Box<dyn Page>, pace: Pace, teller: Teller) -> Self {
        Self {
            page,
            pace,
            teller,
            look: Look::new(),
            tabs: false,
            pages_read: Vec::new(),
            vault: RunVault::default(),
            secrets: Secrets::default(),
            holding: false,
            read_only: false,
            judge: None,
        }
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

    /// Real input on the run's page, as a person gives it. On a platform that has none, the step is the person's
    /// (`NO_REAL_INPUT`).
    fn input(&self, input: Input) -> Result<(), String> {
        if !self.page.real_input() {
            return Err(NO_REAL_INPUT.into());
        }
        self.page.input(input)?;
        Ok(())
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

impl RunBrowser for Tab {
    fn tell(&self, told: Told) {
        self.teller.tell(told);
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

    fn focus_survey(&mut self, focus: Vec<f64>) {
        self.look.focus_survey(focus);
    }
}
