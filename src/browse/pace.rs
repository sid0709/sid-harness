//! Whether the run may go on while it works its page: stopped by the person, held while a scheduled run's owner is
//! asked, or held while the person has taken its tab over (`Hand`). Every wait of a look, of an action and of a
//! request to the platform's page goes by it. Moved from Sid's desktop browser (`browser/cef_page.rs`, `browser.rs`)
//! as it was; the hand is the app's docs/full-agent-harness.md §11 W4b.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// The person's hand on the run's tab. While they hold it the run waits; and the times they took it are counted, so
/// that the run looks at the page again before it acts on what it saw before (`Tab`).
#[derive(Clone, Debug, Default)]
pub struct Hand {
    held: Arc<AtomicBool>,
    taken: Arc<AtomicU64>,
}

impl Hand {
    /// The person takes the tab: the run waits at its next step until it is given back.
    pub fn take(&self) {
        self.taken.fetch_add(1, Ordering::AcqRel);
        self.held.store(true, Ordering::Release);
    }

    pub fn give_back(&self) {
        self.held.store(false, Ordering::Release);
    }

    pub fn is_held(&self) -> bool {
        self.held.load(Ordering::Acquire)
    }

    /// How many times the person took the tab.
    pub fn taken(&self) -> u64 {
        self.taken.load(Ordering::Acquire)
    }
}

/// The run's stop, and what holds a scheduled run while its owner is asked.
#[derive(Clone, Debug, Default)]
pub struct Pace {
    cancelled: Arc<AtomicBool>,
    /// What holds a scheduled run's browser while its owner is asked.
    paused: Option<Arc<AtomicBool>>,
    /// The person's hand on the run's tab.
    hand: Option<Hand>,
}

impl Pace {
    pub fn new(cancelled: Arc<AtomicBool>) -> Self {
        Self { cancelled, paused: None, hand: None }
    }

    /// The pace, held too while `paused` is set.
    pub fn with_pause(mut self, paused: Option<Arc<AtomicBool>>) -> Self {
        self.paused = paused;
        self
    }

    /// The pace, held too while the person has the tab.
    pub fn with_hand(mut self, hand: Option<Hand>) -> Self {
        self.hand = hand;
        self
    }

    /// How many times the person took the run's tab.
    pub fn taken(&self) -> u64 {
        self.hand.as_ref().map_or(0, Hand::taken)
    }

    /// Whether the run may go on: stopped, or held while a scheduled run's owner is asked or the person has the tab.
    /// Gives how long it was held, which a wait for an answer adds to its deadline.
    pub fn wait_for_unpause(&self) -> Result<Duration, String> {
        let started = Instant::now();
        loop {
            if self.cancelled.load(Ordering::Acquire) {
                return Err("Stopped.".into());
            }
            let paused = self.paused.as_ref().is_some_and(|paused| paused.load(Ordering::Acquire));
            if !paused && !self.hand.as_ref().is_some_and(Hand::is_held) {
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

    use super::{Hand, Pace};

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

    #[test]
    fn the_person_s_hand_holds_the_run_until_given_back_each_take_is_counted_and_a_stop_ends_it() {
        let hand = Hand::default();
        let pace = Pace::default().with_hand(Some(hand.clone()));
        assert_eq!(pace.taken(), 0);
        hand.take();
        assert!(hand.is_held());
        let giving = {
            let hand = hand.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(150));
                hand.give_back();
            })
        };
        let held = pace.wait_for_unpause().unwrap();
        giving.join().unwrap();
        assert!(held >= Duration::from_millis(100), "{held:?}");
        assert_eq!(pace.taken(), 1, "giving back is no take");
        // A stop wins over the person's hand.
        let cancelled = Arc::new(AtomicBool::new(false));
        let pace = Pace::new(cancelled.clone()).with_hand(Some(hand.clone()));
        hand.take();
        cancelled.store(true, Ordering::Release);
        let started = Instant::now();
        assert_eq!(pace.check().unwrap_err(), "Stopped.");
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(pace.taken(), 2);
    }
}
