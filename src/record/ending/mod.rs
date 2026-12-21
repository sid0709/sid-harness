//! How a run went and ended, kept in its folder beside `task.md` as `ending.json`, so that a look at
//! the runs (`packaging/agent_runs.py`) tells a run that answered from one the person stopped, one
//! that failed, one that crashed, and one that was cut off.
//!
//! The file says `running` from the run's start, and `waiting`, with what for, while the run waits
//! for the person: a page it cannot read, a question, a check to solve (`waiting`). A watcher of the
//! run's own says `stalled` when nothing of the run moved for five minutes while it did not wait: a
//! page or a model that does not answer (`watch.rs`); it tells the person, and says `running` again
//! once the run moves. At its end the file says how it ended. A run whose file still says
//! `running`, `waiting` or `stalled` afterwards was cut off: Sid quit or crashed while it went on.

mod watch;

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use serde_json::json;

use crate::mission::Teller;

/// The name of the file in the run's folder.
pub const FILE: &str = "ending.json";
/// Where the file is written before it takes the file's place, so that no one reads half of it.
const WRITING: &str = "ending.json.writing";
/// The most of what the run said that the file keeps.
const SAID: usize = 300;
/// How long nothing of a run that does not wait may move before it is said to have stalled.
const STALL: Duration = Duration::from_secs(5 * 60);
/// How often the watcher looks at the run's folder.
const LOOK: Duration = Duration::from_secs(15);

/// Where a run stands.
#[derive(Clone, Debug, PartialEq)]
enum State {
    Running,
    Waiting,
    /// Nothing of the run moved for `stall` while it did not wait.
    Stalled,
    Ended,
}

/// What the run's thread and its watcher share.
struct Shared {
    path: PathBuf,
    folder: PathBuf,
    started: Instant,
    /// When the run began, for a run that has written nothing yet.
    began: SystemTime,
    state: Mutex<State>,
    wake: Condvar,
    teller: Option<Teller>,
    stall: Duration,
    look: Duration,
}

thread_local! {
    /// The runs this thread carries out, the innermost last: `waiting` speaks for it.
    static RUNS: RefCell<Vec<Arc<Shared>>> = const { RefCell::new(Vec::new()) };
}

/// The run's file, from its start to its end.
pub struct Ending {
    shared: Arc<Shared>,
    written: bool,
}

impl Ending {
    /// Says in the run's folder that the run is going on, and starts its watcher. `teller` is told
    /// when the run stalls.
    pub fn begin(folder: &Path) -> Self {
        Self::watched(folder, None)
    }

    /// [`Ending::begin`] for a run whose person is told when it stalls.
    pub fn begin_telling(folder: &Path, teller: Teller) -> Self {
        Self::watched(folder, Some(teller))
    }

    fn watched(folder: &Path, teller: Option<Teller>) -> Self {
        Self::with_times(folder, teller, STALL, LOOK)
    }

    fn with_times(folder: &Path, teller: Option<Teller>, stall: Duration, look: Duration) -> Self {
        let shared = Arc::new(Shared {
            path: folder.join(FILE),
            folder: folder.to_owned(),
            started: Instant::now(),
            began: SystemTime::now(),
            state: Mutex::new(State::Running),
            wake: Condvar::new(),
            teller,
            stall,
            look,
        });
        shared.write("running", "");
        RUNS.with_borrow_mut(|runs| runs.push(shared.clone()));
        watch::start(shared.clone());
        Self {
            shared,
            written: false,
        }
    }

    /// Says how the run ended: `stopped` when it was told to stop (the person's Stop, or its
    /// window closed) and so ended unanswered.
    pub fn end(mut self, result: &Result<String, String>, stopped: bool) {
        let (cause, said) = match result {
            Ok(answer) => ("answered", answer.as_str()),
            Err(why) if stopped => ("stopped", why.as_str()),
            Err(why) => ("failed", why.as_str()),
        };
        self.finish(cause, said);
        self.written = true;
    }

    fn finish(&self, cause: &str, said: &str) {
        self.shared.change(|_| Some(State::Ended), cause, said);
        RUNS.with_borrow_mut(|runs| runs.retain(|run| !Arc::ptr_eq(run, &self.shared)));
    }
}

impl Drop for Ending {
    /// A run that ends with no word about it is one that panicked: its thread unwinds through here
    /// (`mission::guarded` then ends it for the host).
    fn drop(&mut self) {
        if !self.written {
            let cause = if std::thread::panicking() {
                "crashed"
            } else {
                "ended"
            };
            self.finish(cause, "");
        }
    }
}

impl Shared {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Moves the run to the state `to` gives for the one it is in, if any, and writes the file with
    /// it: both under the lock, so the file always says the state the run is in. Answers whether
    /// the run moved.
    fn change(&self, to: impl FnOnce(&State) -> Option<State>, cause: &str, said: &str) -> bool {
        let mut state = self.state();
        let Some(next) = to(&state) else {
            return false;
        };
        *state = next;
        self.write(cause, said);
        drop(state);
        self.wake.notify_all();
        true
    }

    fn seconds(&self) -> f64 {
        (self.started.elapsed().as_secs_f64() * 10.).round() / 10.
    }

    fn write(&self, cause: &str, said: &str) {
        let said: String = said.chars().take(SAID).collect();
        let document = json!({ "cause": cause, "seconds": self.seconds(), "said": said });
        let writing = self.folder.join(WRITING);
        let written = fs::write(&writing, document.to_string())
            .and_then(|()| fs::rename(&writing, &self.path));
        if let Err(why) = written {
            eprintln!("Sid: how the run went could not be kept: {why}");
        }
    }
}

/// While it lives, the run on this thread waits for the person; `why` is what they are told or
/// asked. Kept in the file, and no stall is counted meanwhile. Dropped, the run goes on.
#[must_use = "the run waits while this lives"]
pub(crate) struct Waiting(Option<Arc<Shared>>);

pub(crate) fn waiting(why: &str) -> Waiting {
    let run = RUNS.with_borrow(|runs| runs.last().cloned());
    if let Some(run) = &run {
        let waits = run.change(
            |state| (*state != State::Ended).then_some(State::Waiting),
            "waiting",
            why,
        );
        if waits {
            crate::words::diagnostic(
                "agent",
                &format!(
                    "a run waits for the person ({})",
                    crate::conduct::diagnostics::reason(why)
                ),
            );
        }
    }
    Waiting(run)
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let Some(run) = &self.0 else {
            return;
        };
        run.change(
            |state| (*state == State::Waiting).then_some(State::Running),
            "running",
            "",
        );
    }
}

#[cfg(test)]
mod tests;
