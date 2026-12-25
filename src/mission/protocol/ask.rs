//! A run's question in a mission: which it is, what kind, how it stands, and how a view answers it.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::run::Question;

/// A question of a mission: question ids are given anew by each run, so the run (`leg`) is part of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskId {
    pub leg: u32,
    pub id: String,
}

/// A question the run asked, and what became of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub id: AskId,
    pub question: Question,
    pub kind: AskKind,
    pub state: AskState,
    /// The run waited for this answer, with nothing else left to do.
    pub waited: bool,
    /// When it was asked, in milliseconds since 1970; zero in a mission kept before it was told.
    #[serde(default)]
    pub asked_ms: u64,
}

/// What a question asks for, which says how it is answered in every view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AskKind {
    /// Words, or one of the page's options.
    Reply,
    /// Leave for an action that cannot be taken back, a vault detail or a grant: allowed or not.
    Permission,
    /// Leave for a call of a connected tool: allowed or not.
    ToolPermission,
    /// Something private with no name in the vault: the person enters it on the page.
    Private,
    /// A detail of the person's the vault keeps, by what it calls it.
    Detail { about: String, private: bool },
}

impl AskKind {
    /// The kind of a run's question.
    pub fn of(question: &Question) -> Self {
        if question.tool {
            Self::ToolPermission
        } else if question.needs_decision() {
            Self::Permission
        } else if !question.about.is_empty() {
            Self::Detail { about: question.about.clone(), private: question.private }
        } else if question.private {
            Self::Private
        } else {
            Self::Reply
        }
    }

    pub fn is_decision(&self) -> bool {
        matches!(self, Self::Permission | Self::ToolPermission)
    }

    pub fn is_detail(&self) -> bool {
        matches!(self, Self::Detail { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AskState {
    Open,
    /// Answered; `card` is what the question's card says of the answer.
    Answered { card: String },
    Skipped,
    /// Closed with no answer: its run ended, or a yes-or-no card took its place.
    Closed,
}

/// How a question is answered on its card. A detail's words are not printed, whether they are private or not.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AskAnswer {
    /// One of the question's options, or words for a plain question.
    Text { text: String },
    /// Allowed or not, for a question that needs a decision; `said` is the words of the button.
    Decision { allow: bool, said: String },
    /// A detail of the person's, which the vault keeps (privately or not) and the run is told.
    Detail { text: String, private: bool },
}

impl fmt::Debug for AskAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text { text } => f.debug_struct("Text").field("text", text).finish(),
            Self::Decision { allow, said } => f.debug_struct("Decision").field("allow", allow).field("said", said).finish(),
            Self::Detail { text: _, private } => {
                f.debug_struct("Detail").field("text", &format_args!("(private)")).field("private", private).finish()
            }
        }
    }
}
