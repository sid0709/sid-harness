//! What a run asks of the platform it runs in (docs/agent-core.md §3.8 in the app): the page the person has open, a
//! browser to work in, the platform's tools, and its lines to the person. How a request reaches a page stays the
//! platform's: Sid's desktop answers on Chromium (CEF), a phone on its web view.

use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool, mpsc::Receiver},
    time::Duration,
};

use crate::{
    chat::Chat,
    forms::{After, Filling, FormFill, PageForm},
    mission::{PieceId, RunCommand, Teller, Told},
    ports::{Browser, Error, ToolPort},
    task::Resource,
    tools::Tool,
    work::{Workshop, Workspace},
};

use super::options::RunOptions;

/// What a run is begun with.
pub struct Job {
    pub goal: String,
    pub chat: Chat,
    pub options: RunOptions,
    /// The platform's tools, which the run calls; `catalog` is what they offer, the platform's own (the clock, the
    /// page's site, the person's browser data) included.
    pub tools: Box<dyn RunTools>,
    pub catalog: Vec<Tool>,
    /// The folder the folders of the runs are in.
    pub runs: PathBuf,
    /// Where what the person allowed on a site is kept, when the platform keeps it.
    pub grants: Option<PathBuf>,
    /// The files of the person's vault the run was handed, which a conversation may read.
    pub files: Vec<Resource>,
}

/// The run's lines to and from the platform: what it tells the person, what the person tells it, what stops it, and
/// the platform it asks.
pub struct Lines {
    pub teller: Teller,
    pub commands: Receiver<RunCommand>,
    pub cancelled: Arc<AtomicBool>,
    pub host: Box<dyn RunHost>,
    /// What the platform runs on each model call's own thread (`watch::Watch::on_call`).
    pub on_call: Option<fn(Arc<AtomicBool>)>,
}

/// What a run asks of the platform it runs in.
pub trait RunHost: Send {
    /// The run's tab as the platform shows it to the person: its address and title.
    fn page_in_view(&self) -> Option<(String, String)>;
    /// The browser the run works in: on the run's tab, with tabs of its own when `tabs`, and only reading when
    /// `read_only`.
    fn browser(&self, tabs: bool, read_only: bool) -> Box<dyn RunBrowser>;
    /// Whether `address` is on one of a scheduled task's `sites`, by the rule its browser is held to.
    fn on_sites(&self, sites: &[String], address: &str) -> bool;
    /// The cards the platform has beside those that every one has, as the person set them.
    fn cards(&self) -> Cards {
        Cards::default()
    }
    /// What the platform does with files that the harness cannot do alone (`work::Workshop`).
    fn workshop(&self) -> Option<Arc<dyn Workshop>> {
        None
    }
    /// How many independent pieces of a task this device carries at the same time, each in a tab of its own (`beside`): as
    /// many as its memory has room for. None where the platform has no such tabs.
    fn carries(&self) -> usize {
        0
    }
    /// The platform for one piece of the task, which a thread of its own works on while others go on: its browser works in a
    /// new tab out of the person's sight, and is stopped with the run. `piece` is how the mission counts it (`mission::Crew`),
    /// so that the person can open its tab from there; `title` is what to call it. None when no more tabs can be opened.
    fn beside(&self, _piece: PieceId, _title: &str) -> Option<Beside> {
        None
    }
    /// Said to the platform of a piece when the piece is over: its tab is closed, or left open for the person, who has
    /// something to do there (`keep`).
    fn over(&self, _keep: bool) {}
}

/// The cards a platform has beside those that every one has, and so what its runs ask the person through them. All are off by themselves: a
/// platform that says nothing of them has runs that ask as they always did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cards {
    /// Answers to pick for a request that can be read in two ways, before anything is done.
    pub unclear: bool,
    /// The secure form: private details go from the platform's own form into the page's, and no model has a part in it.
    pub secure_form: bool,
}

/// What the platform gives a piece of the task that is worked on beside others (`RunHost::beside`).
pub struct Beside {
    pub host: Box<dyn RunHost>,
    /// The run's own tools, for this piece: one that asks something of the page in view asks the piece's page.
    pub tools: Box<dyn RunTools>,
}

/// The browser a run works in: the step port (`ports::Browser`), and what the question loop does around a step.
pub trait RunBrowser: Browser {
    fn take_research_write(&mut self) -> Option<crate::browse::ResearchWrite> { None }

    /// Deliver progress as it happens, even if the browser never returns from a call.
    fn set_diagnostics(&mut self, _log: crate::browse::Diagnostics) {}

    /// Deliver a batch to the task-local JS workspace without asking the model to transcribe it.
    fn stage_research(&mut self, _batch: serde_json::Value) -> bool { false }

    /// Hands over the files of the chat: the ones a page may be given, and where what a page gives is kept.
    fn work_with(&mut self, _files: Workspace) {}
    /// Hands over what the platform does with files, for a script that has a file made into another.
    fn work_in(&mut self, _shop: Arc<dyn Workshop>) {}

    /// Tells the person what the run does, as the run's other parts tell it.
    fn tell(&self, told: Told);
    /// Has `tell` go through `teller` from now on: a piece of a task tells what it does as a piece.
    fn tell_through(&mut self, _teller: Teller) {}
    /// Whether the run may go on: an error once it was stopped, or once its tab is gone.
    fn check(&self) -> Result<(), String>;
    /// Waits for `duration`, and hears a stop meanwhile.
    fn wait(&self, duration: Duration) -> Result<(), String>;
    /// Opens `url` in the run's tab.
    fn open(&mut self, url: &str) -> Result<(), Error>;
    /// Whether the run's tab shows `url` already.
    fn shows(&self, url: &str) -> bool;
    /// Puts away the cursor the person sees the agent by.
    fn hide_cursor(&self);
    /// Gives back the pickers (of files, of colours) the run held open.
    fn release_pickers(&mut self);
    /// Keeps a detail the person gave privately as `key`: only the browser types its words.
    fn keep_secret(&self, key: &str, value: &str);
    /// Lets go of the detail kept as `key`, and wipes it.
    fn forget_secret(&self, _key: &str) {}
    /// Has the page keep in mind which of its boxes are password boxes, for the look after the person's own hand: one whose letters they had
    /// it show is one all the same (`page_private.js`). Nothing is read, and nothing comes back.
    fn mind_passwords(&self) {}
    /// The forms of the page with a field that a person types in, in the page and in its frames. No value is read.
    fn forms(&mut self) -> Result<Vec<PageForm>, String> {
        Ok(Vec::new())
    }
    /// Types the values of `fill` into the page's form by the browser's own keys, and presses its button when it is told to, in one step: no
    /// look at the page and no picture of it is taken between. Everything is checked again before the first key.
    fn fill_form(&mut self, _fill: &FormFill) -> Result<Filling, String> {
        Ok(Filling::Changed)
    }
    /// Waits, `limit` at most, for what the page shows once the form `sent` was sent. When it is the same form again, its private fields are
    /// emptied before anything looks at them.
    fn after_form(&mut self, _sent: &PageForm, _limit: Duration) -> Result<After, String> {
        Ok(After::Gone)
    }
    /// Where the next survey of the page looks first.
    fn focus_survey(&mut self, focus: Vec<f64>);
}

/// The platform's tools for a run: it calls them (`ToolPort`), and knows which are a connected app's.
pub trait RunTools: ToolPort + Send {
    /// Whether `tools` hold a tool of a connected app or of a server the person added, not only the platform's own.
    fn connected(&self, tools: &[Tool]) -> bool;
}
