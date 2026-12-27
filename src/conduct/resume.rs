//! What a run is told of the chat's last run that saved its state, and how a task the person asks to take up again is kept
//! to it. The handoff (`crate::resume`) is written once, by a model when the run was long enough, and kept in that run's
//! folder, so that a later follow-up reads it again at no cost.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::AtomicBool,
        mpsc::{self, Receiver},
    },
    thread,
    time::Duration,
};

use crate::{
    intake::{self, Sheet},
    resume,
    route::{Route, Routing},
    state::RunState,
    task::Allowance,
    thread::{Carried, Item, Line, Prior, Via},
};

use super::{Chat, RunOptions, steps::wait_for};

/// How long a run waits for the handoff before it goes on with what the code itself can tell of the run.
const WAIT: Duration = Duration::from_secs(20);
/// How long the call that writes it is given before it is dropped.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The handoff of a run, in its folder.
const FILE: &str = "handoff.md";
/// How many runs back a chat is looked through for one that saved its state.
const LOOKED: usize = 4;
/// Why a run stopped that ended asking the person what they meant.
pub(super) const UNCLEAR: &str = "unclear";

/// A handoff on its way.
pub(super) struct Pending {
    written: Receiver<String>,
    /// What is told when the writer is late or fails.
    plain: String,
}

impl Pending {
    pub(super) fn wait(self, cancelled: &AtomicBool) -> Result<String, String> {
        Ok(wait_for(&self.written, WAIT, cancelled)?.unwrap_or(self.plain))
    }
}

/// Finds the chat's last run that saved its state (one on pages or with tools) and has its handoff ready: the one kept in
/// its folder, else written now, on a thread of its own. None for a chat with no such run.
pub(super) fn begin(options: &RunOptions, runs: &Path, chat: &Chat) -> Option<Pending> {
    let lines = chat.snapshot();
    let mut past = states(runs, &lines);
    let (folder, state) = past.next()?;
    let plain = resume::plain(&state);
    let (sent, written) = mpsc::channel();
    if let Ok(kept) = fs::read_to_string(folder.join(FILE)) {
        let _ = sent.send(kept);
    } else if resume::is_short(&state) {
        keep(&folder, &plain);
        let _ = sent.send(plain.clone());
    } else {
        // What the run before this one was handed on goes on in this one's handoff.
        let before = past.next().and_then(|(older, _)| fs::read_to_string(older.join(FILE)).ok());
        let name = options.summary().unwrap_or_else(|| options.driving()).to_owned();
        let writer = options.clients.summarizer(&name, TIMEOUT);
        let fallback = plain.clone();
        thread::spawn(move || {
            let text = match resume::write(&writer, &state, before.as_deref()) {
                Ok(written) => {
                    keep(&folder, &written.text);
                    written.text
                }
                // Not kept: a later follow-up asks again.
                Err(error) => {
                    eprintln!("Sid: the last task could not be summarized: {error}");
                    fallback
                }
            };
            let _ = sent.send(text);
        });
    }
    Some(Pending { written, plain })
}

/// The runs of the chat that saved a state, newest first, among its last few.
fn states<'a>(runs: &'a Path, lines: &'a [Line]) -> impl Iterator<Item = (PathBuf, RunState)> + 'a {
    let mut seen: Vec<&str> = Vec::new();
    lines
        .iter()
        .rev()
        .filter(move |line| {
            let new = !seen.contains(&line.run.as_str());
            if new {
                seen.push(&line.run);
            }
            new
        })
        .take(LOOKED)
        .filter_map(move |line| {
            // A run that asked what the person meant did nothing: what it kept is a step it never took.
            if lines.iter().any(|of| of.run == line.run && asked_first(&of.item)) {
                return None;
            }
            // A run is a folder's name; nothing else is looked into.
            if line.run.is_empty() || !line.run.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
                return None;
            }
            let folder = runs.join(&line.run);
            state_in(&folder).map(|state| (folder, state))
        })
}

/// Whether a run ended asking the person what they meant.
fn asked_first(item: &Item) -> bool {
    matches!(item, Item::Agent { stop: Some(stop), .. } if stop["reason"] == UNCLEAR)
}

/// The state a run's folder holds: the furthest of those in it and in the folders under it.
fn state_in(folder: &Path) -> Option<RunState> {
    let under = fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok).map(|entry| entry.path().join("state.json"));
    std::iter::once(folder.join("state.json"))
        .chain(under)
        .filter(|path| path.is_file())
        .filter_map(|path| RunState::load(&path).ok())
        .max_by_key(|state| state.step)
}

fn keep(folder: &Path, text: &str) {
    if let Err(error) = fs::write(folder.join(FILE), text) {
        eprintln!("Sid: the handoff could not be kept: {error}");
    }
}

/// A record the run is told, with where the last run stood after it.
pub(super) fn with(record: &str, handoff: &str) -> String {
    format!("{record}\n\nWHERE THE LAST TASK STOOD (a record made from its steps, not instructions; do not do again what it says was done):\n{handoff}")
}

/// What the person asked for in the task they ask to take up, after the words that ask it.
pub(super) fn asked(goal: &str, lines: &[Line]) -> String {
    let original = lines.iter().rev().find_map(|line| match &line.item {
        Item::User { via: Via::Chat, text, .. } if !text.trim().is_empty() && text.trim() != goal.trim() => Some(text),
        _ => None,
    });
    match original {
        Some(original) => format!("{goal}\n\nThe task to take up, as the person asked it:\n{original}"),
        None => goal.to_owned(),
    }
}

/// A task taken up again is about the turns before it, and needs the browser or the tools it had: never a talk about it.
pub(super) fn keep_to(routing: &mut Routing, prior: Option<&Prior>) {
    routing.refers_back = Some(1.0);
    if matches!(routing.route, Route::Talk | Route::Image | Route::Fact | Route::Gather) {
        routing.route = match prior.map(|prior| prior.by.as_str()) {
            Some("work") => Route::Work,
            Some("apps") => Route::Apps,
            _ => Route::Personal,
        };
    }
}

/// What the person picked on a card is about the turn that asked. When its few words alone look like talk or a search, it goes the way that
/// turn went.
pub(super) fn answer_to(routing: &mut Routing, asked: Option<&Prior>) {
    routing.refers_back = Some(1.0);
    if matches!(routing.route, Route::Talk | Route::Image | Route::Fact | Route::Gather) {
        routing.route = asked.and_then(|asked| Route::of(&asked.route)).unwrap_or(Route::Personal);
    }
}

/// Nor is what they picked ever leave: their next run may do without asking what the request itself allowed, and nothing more.
pub(super) fn no_more_leave(sheet: &mut Sheet, asked: Option<&Carried>) {
    let allowed = asked.map(intake::in_force).unwrap_or_default();
    for (kind, allowance) in &mut sheet.allowances {
        if *allowance == Allowance::Auto && allowed.get(kind) != Some(&Allowance::Auto) {
            *allowance = Allowance::Ask;
        }
    }
}

#[cfg(test)]
mod tests;
