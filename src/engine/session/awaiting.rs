//! What a run waits for when it waits for the person: an answer, or their own hand on the page.

use std::time::Instant;

use crate::change::Signature;
use crate::run::StopInfo;

/// A run that waits for the person: to answer a question for a detail of theirs, or, with `hand`, to do on the
/// page what only their own hand can (a check that they are a person, a code sent to them, a sign-in only they can
/// complete: `gate::hold_for_hand`). What the run ends with when nothing comes in time (the stop the model asked
/// for, its message, and what it found so far); for a hand, the page it waits on, its screen when the wait began
/// (`base`, taken at the first look of the wait) and at the look before (`last`), and how often the checker was
/// asked whether the hand is still needed.
#[derive(Clone, Debug, PartialEq)]
pub struct Awaiting {
    /// The question waited for; empty for a hand.
    pub question: String,
    pub stop: StopInfo,
    pub message: String,
    pub answer: Option<String>,
    pub hand: bool,
    pub url: String,
    pub base: Option<Signature>,
    pub last: Option<Signature>,
    pub asked: u32,
    pub asked_at: Option<Instant>,
}
