//! A run's watcher: a thread of the run's own that looks at the run's folder every `look`, and says
//! `stalled` when nothing in it moved for `stall` while the run did not wait for the person, with
//! the last step the run wrote (its pages' `diagnostics.jsonl`). It tells the person, writes a line
//! to the host's log, and says `running` again once something moves. What the run writes is what
//! moves; the file the watcher writes itself does not count.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError},
    thread,
    time::SystemTime,
};

use super::{FILE, Shared, State};
use crate::{
    mission::Told,
    words::{diagnostic, phrase, t},
};

/// The most of a `diagnostics.jsonl` read for its last step.
const TAIL: u64 = 4096;

pub(super) fn start(shared: Arc<Shared>) {
    let started = thread::Builder::new()
        .name("sid-run-watch".to_owned())
        .spawn(move || watch(&shared));
    if let Err(why) = started {
        diagnostic("agent", &format!("a run's watcher could not start: {why}"));
    }
}

fn watch(shared: &Shared) {
    loop {
        {
            let state = shared.state();
            let (state, _) = shared
                .wake
                .wait_timeout(state, shared.look)
                .unwrap_or_else(PoisonError::into_inner);
            if *state == State::Ended {
                return;
            }
        }
        if *shared.state() == State::Waiting {
            continue;
        }
        let moved = last_move(&shared.folder).unwrap_or(shared.began);
        let quiet = SystemTime::now().duration_since(moved).unwrap_or_default();
        let seconds = quiet.as_secs();
        if quiet >= shared.stall {
            let step = last_step(&shared.folder).unwrap_or_else(|| "none".to_owned());
            let said = format!(
                "Nothing of the run moved for {seconds} s; the last step it wrote was {step}."
            );
            if shared.change(
                |state| (*state == State::Running).then_some(State::Stalled),
                "stalled",
                &said,
            ) {
                stalled(shared, seconds, &step);
            }
        } else if shared.change(
            |state| (*state == State::Stalled).then_some(State::Running),
            "running",
            "",
        ) {
            diagnostic("agent", "a run that had stalled moves again");
        }
    }
}

/// Says that the run stalled: in the host's log, and to the person.
fn stalled(shared: &Shared, seconds: u64, step: &str) {
    diagnostic(
        "agent",
        &format!("a run has not moved for {seconds} s; its last step was {step}"),
    );
    if let Some(teller) = &shared.teller {
        teller.tell(Told::Note {
            text: phrase(
                "Nothing has happened in this task for {} minutes.",
                &[&(seconds / 60)],
            ),
            detail: t("A page or the model has stopped answering. You can stop the task and start it again, or keep waiting.").into(),
        });
    }
}

/// The newest time a file of the run's was written: in its folder and its pages' folders.
fn last_move(folder: &Path) -> Option<SystemTime> {
    files(folder)
        .into_iter()
        .filter_map(|file| fs::metadata(&file).ok()?.modified().ok())
        .max()
}

/// The files of the run, and of each of its pages, but the watcher's own.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(
                fs::read_dir(&path)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.is_file()),
            );
        } else if entry.file_name() != FILE && entry.file_name() != super::WRITING {
            files.push(path);
        }
    }
    files
}

/// The phase of the last line of the newest `diagnostics.jsonl` of the run's pages.
fn last_step(folder: &Path) -> Option<String> {
    let newest = files(folder)
        .into_iter()
        .filter(|file| {
            file.file_name()
                .is_some_and(|name| name == "diagnostics.jsonl")
        })
        .filter_map(|file| Some((fs::metadata(&file).ok()?.modified().ok()?, file)))
        .max_by_key(|(modified, _)| *modified)?
        .1;
    let text = tail(&newest)?;
    let line = text.lines().rev().find(|line| !line.trim().is_empty())?;
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    Some(value.get("phase")?.as_str()?.to_owned())
}

fn tail(file: &Path) -> Option<String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut opened = fs::File::open(file).ok()?;
    let length = opened.metadata().ok()?.len();
    opened
        .seek(SeekFrom::Start(length.saturating_sub(TAIL)))
        .ok()?;
    let mut bytes = Vec::new();
    opened.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
