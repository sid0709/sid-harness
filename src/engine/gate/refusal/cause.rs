//! A cause the model gives for a refusal that no sentence of the page states.
//!
//! What the model writes at one look it reads back at the next as what it knows. The recorded run guessed once that its code had
//! been wrong, and from then on every step built on it. So while a refusal stands, the check of what the model said it saw
//! (`ask::start_audit`) asks one thing more: which of its sentences gives a cause that the page's words do not. That one is told
//! back as a guess, once for each refusal, and stands beside the refusal at every look.

use std::collections::BTreeMap;

use unicode_segmentation::UnicodeSegmentation;

use super::{Refusal, Session, told};
use crate::ask::clip;
use crate::observe::Observation;
use crate::ports::{Question, Verdicts};

/// The key of the question, the start of the key of a sentence among its options, and the option of no sentence.
pub(crate) const ASK_CAUSE: &str = "cause";
const CLAIM_PREFIX: &str = "c";
const NO_CLAIM: &str = "none";
/// How sure the decision model must be that one of the sentences gives such a cause.
const CAUSE_AT: f64 = 0.7;
/// The most sentences put to it, the newest first, and the most characters of one.
const MAX_CLAIMS: usize = 24;
const MAX_CLAIM_CHARS: usize = 300;

/// What the decision model is asked while a refusal stands.
#[derive(Clone, Debug)]
pub(crate) struct CauseCheck {
    click: String,
    said: String,
    claims: Vec<String>,
}

impl CauseCheck {
    /// The check of what the model wrote at this look, in its message, its observation and its notes; none while the page stands by
    /// no refusal.
    pub(crate) fn of(refusal: Option<&Refusal>, message: &str, observation: &str, memo: &str) -> Option<Self> {
        let refusal = refusal?;
        let mut claims: Vec<String> = Vec::new();
        for claim in sentences(message).into_iter().chain(sentences(observation)).chain(sentences(memo).into_iter().rev()) {
            if claims.len() < MAX_CLAIMS && !claims.contains(&claim) {
                claims.push(claim);
            }
        }
        (!claims.is_empty()).then(|| CauseCheck { click: refusal.click.clone(), said: refusal.said.clone(), claims })
    }

    pub(crate) fn question(&self) -> Question {
        let mut options: BTreeMap<String, String> = self.claims.iter().enumerate().map(|(at, claim)| (claim_key(at), clip(claim, MAX_CLAIM_CHARS))).collect();
        options.insert(NO_CLAIM.to_string(), "None of them: each keeps to what the page says, calls its cause a guess, or gives no cause.".to_string());
        let said = if self.said.is_empty() { "The page gives no reason in words.".to_string() } else { format!("The page's own words about it: {:?}.", clip(&self.said, MAX_CLAIM_CHARS)) };
        Question::choice(
            format!(
                "The page refused {}. {said} Which of these sentences the helper wrote gives, as a fact, a cause for that refusal that no words of the page state (an answer or a code being wrong, an account that exists, a limit, a rule of the site)? A sentence that repeats the page's words, says that something may be so, or only says what to do next, is not one.",
                self.click
            ),
            options,
        )
    }

    /// The sentence that gives such a cause, when it is likely that one does.
    pub(crate) fn read(&self, verdicts: &Verdicts) -> Option<String> {
        let answer = verdicts.answers.get(ASK_CAUSE)?;
        let sure = |at: usize| answer.likely(&claim_key(at)).unwrap_or(0.0);
        let any: f64 = (0..self.claims.len()).map(sure).sum();
        let (_, claim) = self.claims.iter().enumerate().max_by(|a, b| sure(a.0).total_cmp(&sure(b.0)).then(b.0.cmp(&a.0)))?;
        (any >= CAUSE_AT).then(|| claim.clone())
    }
}

impl Session {
    /// Keeps a cause the model gave that the page does not state.
    pub(crate) fn note_guess(&mut self, claim: String) {
        if let Some(refusal) = self.refusal.as_mut() {
            refusal.guess = Some(claim);
        }
    }

    /// Tells the model that the cause it gave is a guess, once for each refusal, at a look of its own while the page stands by it.
    pub(super) fn tell_guess(&mut self, obs: &Observation) {
        if self.refusal_here(obs).is_none() {
            return;
        }
        if let Some(refusal) = self.refusal.as_mut()
            && let Some(guess) = refusal.guess.as_ref().filter(|_| !refusal.guess_told)
        {
            self.notes.push(told::a_guess(refusal, guess));
            refusal.guess_told = true;
        }
    }
}

fn claim_key(at: usize) -> String {
    format!("{CLAIM_PREFIX}{}", at + 1)
}

/// The sentences of a text, without the marks of a list.
fn sentences(text: &str) -> Vec<String> {
    text.lines()
        .flat_map(|line| line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '*' | '•')).split_sentence_bounds())
        .map(str::trim)
        .filter(|sentence| sentence.chars().filter(|c| c.is_alphabetic()).count() > 1)
        .map(str::to_string)
        .collect()
}
