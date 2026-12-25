//! What a run waits for when it waits for the person: an answer, or their own hand on the page.

use std::time::Instant;

use crate::change::Signature;
use crate::run::{StopInfo, Typing};
use crate::task::StopReason;

/// A run that waits for the person: to answer a question for a detail of theirs, or, with `hand`, to do on the
/// page what only their own hand can (a check that they are a person, a code sent to them, a sign-in only they can
/// complete: `gate::hold_for_hand`). What the run ends with when nothing comes in time (the stop the model asked
/// for, its message, and what it found so far); for a hand, the page it waits on, its screen when the wait began
/// (`base`, taken at the first look of the wait) and at the look before (`last`), and how often the checker was
/// asked whether the hand is still needed. Where they type something private meanwhile (`by_hand`) nothing is asked and no
/// screen is kept: `typing` is what that wait goes by.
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
    pub typing: Typing,
    /// They type there what a private question of the run asked for.
    pub private: bool,
}

impl Awaiting {
    /// A wait for the answer to `question`, which ends the run with `stop` when none comes.
    pub(crate) fn answer(question: String, stop: StopInfo, message: String, answer: Option<String>) -> Self {
        Self { question, stop, message, answer, hand: false, url: String::new(), base: None, last: None, asked: 0, asked_at: None, typing: Typing::default(), private: false }
    }

    /// A wait for the person's own hand, for what `stop` names, on the page at `url`.
    pub(crate) fn hand(stop: StopInfo, message: String, answer: Option<String>, url: String, typing: Typing) -> Self {
        Self { hand: true, url, typing, ..Self::answer(String::new(), stop, message, answer) }
    }

    /// Whether the person types something private on the page meanwhile: their sign-in, a code sent to them, or what a private question asked
    /// for (`run/by_hand.rs`).
    pub(crate) fn by_hand(&self) -> bool {
        self.hand && (self.private || matches!(self.stop.reason, StopReason::Credentials | StopReason::VerificationCode))
    }
}
