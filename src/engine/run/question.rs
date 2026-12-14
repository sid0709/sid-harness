//! A question for the person, as the harness asks it and the app shows it.

use serde::{Deserialize, Serialize};

use crate::task::Irreversible;

/// A question for the person. Most the run goes on without an answer to: the model chose the most
/// likely answer meanwhile. One for a detail of theirs that a form needs (`about`) is what the run
/// cannot make up: it goes on with the rest of the page, and waits for the answer before it leaves
/// it (`gate::hold_for_answer`). An answer, when one comes (`Agent::answer`), reaches the model as a
/// message, and it redoes what the answer changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    /// Given by the harness, as `q<n>`.
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// Set when the question asks leave for an action that cannot be taken back: a yes or no
    /// answer sets what the run may do (`Agent::allow`, `Agent::forbid`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allows: Option<Irreversible>,
    /// Set when the question asks leave to type one of the person's vault details, by its key:
    /// a yes or no answer sets whether the run may (`Session::allow_vault`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault: Option<String>,
    /// For a detail of the person's that a form needs: what their details call it ("Mobile phone
    /// number"), which the app keeps the answer under, so that later runs have it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// The answers the page offers for it, when it offers a list: the app shows them as buttons.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Kept private (an identity, government, account or licence number): the app keeps the answer
    /// as a private detail, and the model types it by its key and never reads it (`Agent::answer_private`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// This question approves a pending connected-tool call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tool: bool,
    /// Set when the question asks leave, for the whole task, for the calls of these connected tools (by ID) to be made without being
    /// asked about one by one (`Agent::offer_tool_grant`): a yes or no answer settles it for each of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<String>,
    /// The page a question for a detail was asked on, without its fragment: the click that would
    /// leave it waits for the answer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
}

impl Question {
    pub fn needs_decision(&self) -> bool {
        self.allows.is_some() || self.vault.is_some() || self.tool || !self.grants.is_empty()
    }

    /// A question for a detail of the person's that is still open.
    pub fn waits(&self) -> bool {
        !self.about.is_empty() && self.answer.is_none()
    }
}

/// Whether a question is put to be answered with yes or no: it starts with an auxiliary verb and
/// ends with a question mark.
pub fn is_yes_no(question: &str) -> bool {
    let text = question.trim();
    if !text.ends_with('?') {
        return false;
    }
    text.split(' ')
        .find(|word| !word.is_empty())
        .is_some_and(|first| {
            matches!(
                first.to_lowercase().as_str(),
                "do" | "does"
                    | "did"
                    | "are"
                    | "is"
                    | "am"
                    | "was"
                    | "were"
                    | "have"
                    | "has"
                    | "had"
                    | "will"
                    | "would"
                    | "can"
                    | "could"
                    | "should"
                    | "shall"
                    | "may"
                    | "might"
            )
        })
}
