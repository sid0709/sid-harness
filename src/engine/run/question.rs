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
    /// The answers it offers, which the app shows as cards, beside a field for the person's own words. For a detail,
    /// the answers the page offers, when it offers a list; for a choice, the few the run thinks worth offering, one of
    /// them the one it recommends and goes on with meanwhile (`Choice::recommended`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Choice>,
    /// More than one of the answers may be picked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub several: bool,
    /// Why the run asks, or why it recommends the answer it does, in one short sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// Kept private (an identity, government, account or licence number): the app keeps the answer
    /// as a private detail, and the model types it by its key and never reads it (`Agent::answer_private`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// It asks for something no AI company should be given (`ask/secret.rs`): private whatever the person ticks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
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

/// One answer a question offers: a few words, a line on what it means, and whether the run recommends it. Written as a
/// plain string, as questions were before 2026-12-15 and as stored missions keep them, it is read as its label.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// The answer the run would give, and goes on with until the person answers. At most one is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recommended: bool,
}

impl Choice {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), ..Default::default() }
    }
}

impl<'de> Deserialize<'de> for Choice {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Label(String),
            Whole {
                #[serde(default)]
                label: String,
                #[serde(default)]
                detail: Option<String>,
                #[serde(default)]
                recommended: Option<bool>,
            },
        }
        Ok(match Written::deserialize(deserializer)? {
            Written::Label(label) => Choice::new(label),
            Written::Whole { label, detail, recommended } => {
                Choice { label, detail: detail.unwrap_or_default(), recommended: recommended == Some(true) }
            }
        })
    }
}

/// The most characters an answer's label keeps.
pub const MAX_CHOICE_LABEL: usize = 60;
/// The most characters the line about an answer keeps.
pub const MAX_CHOICE_DETAIL: usize = crate::TEXT_CHARS;
/// The most answers a choice offers: the run's own few, beside the person's own words.
pub const MAX_CHOICES: usize = 4;
/// The most characters `Question::why` keeps.
pub const MAX_WHY: usize = crate::TEXT_CHARS;

/// The answers a question offers, as the model wrote them, made fit to show: each label and line trimmed and clipped,
/// no label twice (in any case), at most `most` of them, and at most one recommended, the first. A question for a detail
/// of the person's recommends none: what only they know the run cannot pick (`Question::about`).
pub fn offered(written: Vec<Choice>, most: usize, detail: bool) -> Vec<Choice> {
    let mut seen = std::collections::HashSet::new();
    let mut recommended = detail;
    let mut choices = Vec::new();
    for choice in written {
        let label = crate::llm::model::clip_text(choice.label.trim(), MAX_CHOICE_LABEL);
        if label.is_empty() || !seen.insert(label.to_lowercase()) {
            continue;
        }
        let pick = choice.recommended && !recommended;
        recommended |= pick;
        choices.push(Choice {
            label,
            detail: crate::llm::model::clip_text(choice.detail.trim(), MAX_CHOICE_DETAIL),
            recommended: pick,
        });
        if choices.len() == most {
            break;
        }
    }
    choices
}

impl Question {
    /// The answer the run recommends, when it offers one.
    pub fn recommended(&self) -> Option<&Choice> {
        self.options.iter().find(|choice| choice.recommended)
    }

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
