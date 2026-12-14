//! A bug in a run's thread ends that run, not the browser and not its chat. The panic is caught,
//! a line about it goes to the diagnostics log, and the window hears `Finished` with a plain
//! account, as it does for any other end. A thread that died without a word left the window to
//! find its channel closed, which it could only call a lost connection.

use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::words::{diagnostic, t};

/// The most of a panic's words the diagnostics log keeps: they are Sid's own, but may quote an
/// error that names a page.
const SAID: usize = 160;

/// Does a run's work, and turns a panic in it into the run's end.
pub fn guarded(work: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| {
        let said = panic
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let said: String = said.chars().take(SAID).collect();
        diagnostic(
            "agent",
            &format!("a run's thread panicked, and the run was ended: {said}"),
        );
        Err(t("Sid hit a bug and stopped this task.").into())
    })
}

#[cfg(test)]
mod tests {
    use super::guarded;

    #[test]
    fn a_panic_in_a_run_ends_that_run_with_an_account() {
        let ended = guarded(|| panic!("a bug in a step"));
        assert_eq!(ended, Err("Sid hit a bug and stopped this task.".into()));
        let ended = guarded(|| panic!("{} bugs", 2));
        assert_eq!(ended, Err("Sid hit a bug and stopped this task.".into()));
    }

    #[test]
    fn a_run_that_does_not_panic_ends_as_it_ends() {
        assert_eq!(guarded(|| Ok("Done.".into())), Ok("Done.".into()));
        assert_eq!(guarded(|| Err("Stopped.".into())), Err("Stopped.".into()));
    }
}
