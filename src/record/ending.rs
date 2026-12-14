//! How a run ended, kept in its folder beside `task.md` as `ending.json`, so that a look at the
//! runs (`packaging/agent_runs.py`) tells a run that answered from one the person stopped, one that
//! failed, one that crashed, and one that was cut off. The file says `running` from the run's start;
//! a run whose file still says so was cut off: Sid quit or crashed while it went on.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use serde_json::json;

/// The name of the file in the run's folder.
pub const FILE: &str = "ending.json";
/// The most of what the run said at its end that the file keeps.
const SAID: usize = 300;

/// The run's file, from its start to its end.
pub struct Ending {
    path: PathBuf,
    started: Instant,
    written: bool,
}

impl Ending {
    /// Says in the run's folder that the run is going on.
    pub fn begin(folder: &Path) -> Self {
        let ending = Self {
            path: folder.join(FILE),
            started: Instant::now(),
            written: false,
        };
        ending.write("running", "");
        ending
    }

    /// Says how the run ended: `stopped` when it was told to stop (the person's Stop, or its
    /// window closed) and so ended unanswered.
    pub fn end(mut self, result: &Result<String, String>, stopped: bool) {
        let (cause, said) = match result {
            Ok(answer) => ("answered", answer.as_str()),
            Err(why) if stopped => ("stopped", why.as_str()),
            Err(why) => ("failed", why.as_str()),
        };
        self.write(cause, said);
        self.written = true;
    }

    fn write(&self, cause: &str, said: &str) {
        let said: String = said.chars().take(SAID).collect();
        let document = json!({
            "cause": cause,
            "seconds": (self.started.elapsed().as_secs_f64() * 10.).round() / 10.,
            "said": said,
        });
        if let Err(why) = fs::write(&self.path, document.to_string()) {
            eprintln!("Sid: how the run ended could not be kept: {why}");
        }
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
            self.write(cause, "");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;

    fn cause(folder: &Path) -> String {
        let text = fs::read_to_string(folder.join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value["cause"].as_str().unwrap().to_owned()
    }

    #[test]
    fn a_run_is_running_until_it_says_how_it_ended() {
        let temp = tempfile::tempdir().unwrap();
        let ending = Ending::begin(temp.path());
        assert_eq!(cause(temp.path()), "running");
        ending.end(&Ok("Done.".into()), false);
        assert_eq!(cause(temp.path()), "answered");
    }

    #[test]
    fn a_stop_a_failure_and_a_panic_are_told_apart() {
        let temp = tempfile::tempdir().unwrap();
        Ending::begin(temp.path()).end(&Err("Stopped.".into()), true);
        assert_eq!(cause(temp.path()), "stopped");
        Ending::begin(temp.path()).end(&Err("The page did not load.".into()), false);
        assert_eq!(cause(temp.path()), "failed");
        let folder = temp.path().to_owned();
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _ending = Ending::begin(&folder);
            panic!("a bug in a step");
        }));
        assert_eq!(cause(temp.path()), "crashed");
    }
}
