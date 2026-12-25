//! What the harness keeps of the person for one profile as their missions go (the app's docs/diary-memory-keys.md §3):
//! the orders of their intents in the diary, a memory they take back, the Memory Vault's writer after each run, and the
//! diary's summaries. A platform makes a keeper for a profile's folder (with its model clients, for what a model writes)
//! and tells it what happened; the keeper decides what is kept, by which model and when, and does the slow part on a
//! thread of its own. A window that keeps nothing (a guest's, a private one) makes none.

mod suggest;
#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    thread,
};

use time::OffsetDateTime;

use super::{Change, Effects, MemoryLine, MissionSnapshot};
use crate::{
    conduct::options::{Clients, Models},
    diary::{self, NewOrder, View},
    memories::{self, By, Memory, writer},
    ports::Model,
    secrets::Secrets,
    tools::clock::local_now,
};

/// The keeper of one profile's diary and Memory Vault.
#[derive(Clone)]
pub struct Keeper {
    folder: PathBuf,
    /// The language the person is answered in, by name; empty for the one they write in.
    language: String,
    /// The clients of the person's provider and the models they chose, for what a model writes; none when there is no
    /// provider, and then only what needs no model is kept.
    models: Option<(Arc<dyn Clients>, Models)>,
}

/// How the diary's summaries of one profile stand: being written, the day its past days were last looked at, and
/// whether today was asked for while a summary was being written.
#[derive(Default)]
struct Summaries {
    running: bool,
    looked: String,
    again: bool,
}

/// The summaries of every profile of the process, by folder: one at a time for a profile, whichever window asks.
fn summaries() -> std::sync::MutexGuard<'static, HashMap<PathBuf, Summaries>> {
    static SUMMARIES: OnceLock<Mutex<HashMap<PathBuf, Summaries>>> = OnceLock::new();
    SUMMARIES.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the diary in `folder` waits to be looked at today: a platform then makes a keeper with its models and asks
/// it to summarize. Nothing is read.
pub fn wants_summaries(folder: &Path) -> bool {
    let today = diary::day_of(local_now());
    summaries().get(folder).is_none_or(|state| !state.running && state.looked != today)
}

/// Takes the profile's turn to summarize: when no summary is being written and, unless `with_today`, its past days
/// were not looked at today. A turn asked for while one goes on is kept for when it ends, if it asks for today.
fn begin(folder: &Path, today: &str, with_today: bool) -> bool {
    let mut held = summaries();
    let state = held.entry(folder.to_path_buf()).or_default();
    if state.running {
        state.again |= with_today;
        return false;
    }
    if !with_today && state.looked == today {
        return false;
    }
    state.running = true;
    state.looked = today.to_string();
    true
}

/// Ends the profile's turn, or keeps it for today when today was asked for meanwhile: whether it goes on.
fn end(folder: &Path) -> bool {
    let mut held = summaries();
    let Some(state) = held.get_mut(folder) else { return false };
    if std::mem::take(&mut state.again) {
        return true;
    }
    state.running = false;
    false
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().name(name.into()).spawn(work) {
        eprintln!("The keeper could not start its work ({name}): {error}");
    }
}

impl Keeper {
    /// The keeper of the diary and the Memory Vault kept in `folder`, answering in `language`.
    pub fn new(folder: impl Into<PathBuf>, language: impl Into<String>) -> Self {
        Keeper { folder: folder.into(), language: language.into(), models: None }
    }

    /// The same keeper, with the clients and the models a model writes with.
    pub fn with_models(mut self, clients: Arc<dyn Clients>, models: Models) -> Self {
        self.models = Some((clients, models));
        self
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The model that keeps the diary and the Memory Vault: the summary model the person chose, else the driving one.
    fn model(&self) -> Option<Box<dyn Model + Send + Sync>> {
        let (clients, models) = self.models.as_ref()?;
        Some(clients.client(models.summary.as_deref().unwrap_or(&models.driving)))
    }

    /// The memories a run is handed with its vault.
    pub fn memories(&self) -> Vec<Memory> {
        memories::load(&self.folder).memories
    }

    /// What an intent of the person's came to (`intend`), kept on a thread of its own: their order in the diary, given
    /// in `view` in `mission`, and a memory they took back out of the Memory Vault.
    pub fn intended(&self, effects: &Effects, mission: &str, view: View) {
        if effects.order.is_none() && effects.forget.is_none() {
            return;
        }
        let (keeper, effects, mission, at) = (self.clone(), effects.clone(), mission.to_string(), local_now());
        spawn("sid-keeper", move || {
            if let Err(error) = keeper.keep_intent(&effects, &mission, view, at) {
                eprintln!("The person's diary or Memory Vault could not be kept: {error}");
            }
        });
    }

    /// `intended`, now.
    pub fn keep_intent(&self, effects: &Effects, mission: &str, view: View, at: OffsetDateTime) -> Result<(), String> {
        if let Some(order) = &effects.order {
            diary::record(&self.folder, NewOrder { text: order, view, mission, at }, &Secrets::default())?;
        }
        if let Some(memory) = &effects.forget {
            memories::change(&self.folder, |kept| kept.remove(memory, By::Person).ok())?;
        }
        Ok(())
    }

    /// A run of a mission ended, with `snapshot` as it then stood: the Memory Vault's writer keeps what lasts of what the
    /// person said in that run, on a thread of its own, and `done` is handed the change to record in the mission when
    /// something changed. Nothing when the person said nothing, or there is no model. A platform that can ask the person
    /// first calls `suggest_after_run` in its place.
    pub fn run_ended(&self, snapshot: &MissionSnapshot, done: impl FnOnce(Change) + Send + 'static) {
        let said = writer::words_of_run(snapshot);
        if !said.iter().any(|said| said.person) || self.models.is_none() {
            return;
        }
        let keeper = self.clone();
        spawn("sid-memory", move || match keeper.remember(&said) {
            Ok(Some(change)) => done(change),
            Ok(None) => {}
            Err(error) => eprintln!("The Memory Vault was not kept after the run: {error}"),
        });
    }

    /// The writer's pass over what was said in a run, now: the change to record in its mission, if any. Nothing when
    /// the person keeps the Memory Vault by hand.
    pub fn remember(&self, said: &[writer::Said]) -> Result<Option<Change>, String> {
        if !memories::load(&self.folder).automatic {
            return Ok(None);
        }
        let model = self.model().ok_or("there is no model to keep the Memory Vault with")?;
        let now = local_now();
        let outcome = writer::remember(&self.folder, model.as_ref(), said, &diary::day_of(now), diary::millis(now))?;
        Ok((!outcome.changes.is_empty()).then(|| Change::Remembered { memories: MemoryLine::of(&outcome) }))
    }

    /// The diary's summaries that are due, written on a thread of their own: the past days once a day, and today as
    /// well when `with_today` (the person opened the diary); one at a time for a profile, and today once more after
    /// the summary going on when it was asked meanwhile. `done` is handed the days written, each time some were.
    pub fn summarize(&self, with_today: bool, done: impl Fn(Vec<String>) + Send + 'static) {
        if !begin(&self.folder, &diary::day_of(local_now()), with_today) {
            return;
        }
        let keeper = self.clone();
        spawn("sid-diary", move || {
            let mut with_today = with_today;
            loop {
                let now = local_now();
                match keeper.summarize_now(&diary::day_of(now), with_today, now) {
                    Ok(days) if !days.is_empty() => done(days),
                    Ok(_) => {}
                    Err(error) => eprintln!("The diary's summary was not written: {error}"),
                }
                if !end(&keeper.folder) {
                    break;
                }
                with_today = true;
            }
        });
    }

    /// The diary's summaries due on `today`, written now: the days written. No model is asked when none is due.
    pub fn summarize_now(&self, today: &str, with_today: bool, now: OffsetDateTime) -> Result<Vec<String>, String> {
        if diary::load(&self.folder).due(today, with_today).is_empty() {
            return Ok(Vec::new());
        }
        let model = self.model().ok_or("there is no model to summarize the diary with")?;
        diary::summarize_due(&self.folder, model.as_ref(), &self.language, today, with_today, diary::millis(now))
    }
}
