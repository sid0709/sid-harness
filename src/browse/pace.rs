//! Whether the run may go on while it works its page: stopped by the person, or held while a scheduled run's owner is
//! asked. Every wait of a look, of an action and of a request to the platform's page goes by it. Moved from Sid's
//! desktop browser (`browser/cef_page.rs`, `browser.rs`) as it was.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// The run's stop, and what holds a scheduled run while its owner is asked.
#[derive(Clone, Debug, Default)]
pub struct Pace {
    cancelled: Arc<AtomicBool>,
    /// What holds a scheduled run's browser while its owner is asked.
    paused: Option<Arc<AtomicBool>>,
}

impl Pace {
    pub fn new(cancelled: Arc<AtomicBool>) -> Self {
        Self { cancelled, paused: None }
    }

    /// The pace, held too while `paused` is set.
    pub fn with_pause(mut self, paused: Option<Arc<AtomicBool>>) -> Self {
        self.paused = paused;
        self
    }

    /// Whether the run may go on: stopped, or held while a scheduled run's owner is asked. Gives how long it was held,
    /// which a wait for an answer adds to its deadline.
    pub fn wait_for_unpause(&self) -> Result<Duration, String> {
        let started = Instant::now();
        loop {
            if self.cancelled.load(Ordering::Acquire) {
                return Err("Stopped.".into());
            }
            if self.paused.as_ref().is_none_or(|paused| !paused.load(Ordering::Acquire)) {
                return Ok(started.elapsed());
            }
            thread::sleep(Duration::from_millis(40));
        }
    }

    /// Whether the run may go on, once any hold is over.
    pub fn check(&self) -> Result<(), String> {
        self.wait_for_unpause().map(|_| ())
    }

    /// Waits `duration`, and ends at once when the run is stopped.
    pub fn wait(&self, duration: Duration) -> Result<(), String> {
        let deadline = Instant::now() + duration;
        while Instant::now() < deadline {
            self.check()?;
            thread::sleep(deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(40)));
        }
        self.check()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    use super::Pace;

    #[test]
    fn a_stopped_run_ends_its_wait_at_once() {
        let started = Instant::now();
        assert_eq!(Pace::new(Arc::new(AtomicBool::new(true))).wait(Duration::from_secs(10)).unwrap_err(), "Stopped.");
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_held_run_goes_on_when_the_hold_is_over_and_says_how_long_it_was() {
        let paused = Arc::new(AtomicBool::new(true));
        let pace = Pace::default().with_pause(Some(paused.clone()));
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            paused.store(false, Ordering::Release);
        });
        let held = pace.wait_for_unpause().unwrap();
        release.join().unwrap();
        assert!(held >= Duration::from_millis(100), "{held:?}");
        assert!(pace.check().is_ok());
    }
}
