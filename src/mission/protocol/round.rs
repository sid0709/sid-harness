//! Questions put to the person on one card, with answers to pick from, and what they picked.
//!
//! A run asks them before it has done anything, when the request can be read in two ways: it ends with them, and what the person
//! picks begins the next run, today or in a week. Or a run stopped for a choice only the person can make: it waits for them, and
//! what they pick is its next message. Either way the answer goes out in words the person could have typed, so that a view or a
//! program that knows nothing of this card can answer it with a message. An answer allows nothing: leave is asked for by itself.

use serde::{Deserialize, Serialize};

use super::{Ask, AskId, AskState, MissionSnapshot, RunState};
use crate::run::Question;

/// Questions asked at once, and how their card stands. A view draws them as one card, one after the other, under the run that asked;
/// each question is one of the mission's (`MissionSnapshot::asks`) as well, for a view that draws them one by one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Round {
    /// What names it: the id of its first question.
    pub id: AskId,
    /// Its questions, in the order they are asked.
    pub asks: Vec<AskId>,
    /// What was asked, in a few words of the person's language: the first line of the run that the answer begins.
    pub line: String,
    /// The run that asked stopped for the answer and waits for it. Else it ended with the questions.
    pub waits: bool,
    pub state: RoundState,
    /// What the person picked, one for each question in their order; none while they picked nothing.
    pub picks: Vec<Pick>,
    /// Why the card is open again, with the answers still picked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub again: Option<Again>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoundState {
    /// The person can answer it.
    #[default]
    Open,
    /// Answered: the run `leg` of the mission goes by the answer.
    Answered { leg: u32 },
    /// The person said something else, or the run went on without it.
    Closed,
}

/// Why an answered card is open once more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Again {
    /// The person wants to answer otherwise.
    Changed,
    /// The run that the answer was to begin could not start: no network, no credit.
    NotStarted,
}

/// What the person answers one question with: answers it offers, by their labels, their own words, or both when it takes several.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pick {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// Their own words ("Other").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub other: String,
}

/// What the person does with the card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoundAct {
    /// They answer it: one for each question, in their order.
    Answer { picks: Vec<Pick> },
    /// They leave it to Sid, who takes the answers it recommends. A choice that a run asked in passing (`Intent::Answer` answers it) can
    /// be left to Sid by its id too: the run goes on with the one it recommends already, and is told nothing.
    LetSidChoose,
    /// They want to answer it otherwise: the run it began stops, and the card opens again (`MissionSnapshot::can_change`).
    Change,
}

/// How far a run has come. Nothing says it while no card can come of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reached {
    /// It planned its first step: its model answers.
    Started,
    /// Its first action goes out, to a page or to a tool.
    Acted,
}

impl Pick {
    pub fn label(label: impl Into<String>) -> Self {
        Self { labels: vec![label.into()], other: String::new() }
    }

    pub fn words_of_their_own(words: impl Into<String>) -> Self {
        Self { labels: Vec::new(), other: words.into() }
    }

    pub fn is_empty(&self) -> bool {
        self.labels.is_empty() && self.other.trim().is_empty()
    }

    /// The answer in words: several with commas between, their own words last.
    pub fn words(&self) -> String {
        self.labels.iter().map(String::as_str).chain(Some(self.other.trim())).filter(|words| !words.is_empty()).collect::<Vec<_>>().join(", ")
    }

    /// As `question` takes it: the answers it offers, in its order, and one alone unless it takes several, when the person's own words
    /// come before an answer picked beside them.
    pub(in crate::mission) fn fit(&self, question: &Question) -> Self {
        let offered = question.options.iter().map(|choice| &choice.label);
        let mut fit = Pick { labels: offered.filter(|label| self.labels.contains(label)).cloned().collect(), other: self.other.trim().to_owned() };
        if !question.several {
            fit.labels.truncate(if fit.other.is_empty() { 1 } else { 0 });
        }
        fit
    }
}

/// The name of the question `at` of those a run asks on cards. The run numbers its own as `q1`; these stand beside them.
pub(in crate::mission) fn question_name(at: usize) -> String {
    format!("u{at}")
}

/// Whether a run is answered (`RunCommand::Answer`) what a card asked: words of the person's, which settle no leave it asked for.
pub(crate) fn on_a_card(question: &str) -> bool {
    question.strip_prefix('u').is_some_and(|at| !at.is_empty() && at.bytes().all(|digit| digit.is_ascii_digit()))
}

impl Round {
    pub fn is_open(&self) -> bool {
        self.state == RoundState::Open
    }

    /// Whether every question has its answer.
    pub(in crate::mission) fn is_picked(&self) -> bool {
        !self.picks.is_empty() && self.picks.len() == self.asks.len() && !self.picks.iter().any(Pick::is_empty)
    }
}

impl MissionSnapshot {
    /// The card the person can answer, when there is one.
    pub fn open_round(&self) -> Option<&Round> {
        self.rounds.iter().rev().find(|round| round.is_open())
    }

    /// The card that question `ask` is on; none for a question a run asked by itself.
    pub fn round_of(&self, ask: &AskId) -> Option<&Round> {
        self.rounds.iter().find(|round| round.asks.contains(ask))
    }

    /// The questions of `round`, in their order.
    pub fn questions_of<'a>(&'a self, round: &'a Round) -> impl Iterator<Item = &'a Ask> {
        round.asks.iter().filter_map(|id| self.asks.iter().find(|ask| ask.id == *id))
    }

    /// Whether the answer of `round` can still be changed: the run it began has done nothing yet. One that waits for the person has come
    /// to something: they tell it what they want instead.
    pub fn can_change(&self, round: &Round) -> bool {
        self.began_by(round) && self.run.is_running() && !self.run.is_waiting() && self.reached != Some(Reached::Acted)
    }

    /// Whether the last run was begun by the answer of `round`.
    pub(in crate::mission) fn began_by(&self, round: &Round) -> bool {
        round.state == RoundState::Answered { leg: self.leg } && round.id.leg != self.leg
    }

    /// Whether the run that asked `round` waits for the answer now.
    pub(in crate::mission) fn waits_for(&self, round: &Round) -> bool {
        round.waits && round.id.leg == self.leg && matches!(self.run, RunState::Handoff { .. })
    }
}

impl AskState {
    pub(in crate::mission) fn picked(pick: &Pick) -> Self {
        if pick.is_empty() { Self::Open } else { Self::Answered { card: pick.words() } }
    }
}
