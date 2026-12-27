//! What a view sends a mission, and what its run is told of it.

use serde::{Deserialize, Serialize};

use super::{AskAnswer, AskId, FormId, FormReply, OfferId, RoundAct};
use crate::sealed::Sealed;

/// What a view sends a mission when the person does something. A view never decides what an answer means:
/// it says where the person's words came from, and `intend` decides the rest the same way for every view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Intent {
    /// What the person typed in the composer, not in a question's own field.
    Type { text: String },
    /// An answer given on a question's own card or field.
    Answer { ask: AskId, answer: AskAnswer },
    /// The person will not answer this question for a detail.
    Skip { ask: AskId },
    /// The person would rather answer this question for a detail in the run's secure form, where no model reads it.
    Privately { ask: AskId },
    /// The Yes or No of a question the run stopped on.
    Fact { question: String, yes: bool },
    /// Keep an offered answer in the vault, or not.
    Keep { offer: OfferId, keep: bool },
    /// The person is done on the page: the run goes on.
    Continue,
    Stop,
    /// The person takes the run's tab over while the run works: the run waits until it is given back.
    TakeOver,
    /// The person gives the tab back.
    GiveBack,
    /// What the person does with a card of several questions, named by its first (`Round::id`).
    Round { round: AskId, act: RoundAct },
    /// The person takes back a memory the writer just kept.
    Forget { memory: String },
    /// The person's yes (`keep`) or no to a suggestion, with the words they wrote in its place if they changed it.
    Remember {
        suggestion: String,
        keep: bool,
        #[serde(default)]
        text: Option<String>,
    },
    /// The person wants no more suggestions.
    StopSuggesting,
}

/// What the run is told. It can carry private words, so it cannot be saved (`Sealed`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunCommand {
    /// Words from the person, which the run goes on with.
    Message { text: String },
    Answer { id: String, text: String, allow: Option<bool> },
    /// The person will not answer a question for a detail.
    Skip { id: String },
    /// A question for a detail is to be answered in the run's secure form: no model reads its answer.
    Privately { id: String },
    /// A detail given privately: the vault keeps it as `key`, named `label`, and only the browser types `value`.
    Private { id: String, key: String, label: String, value: Sealed },
    /// What the person did with the run's secure form.
    Form { id: FormId, reply: FormReply },
    /// The person is done on the page.
    Continue,
}
