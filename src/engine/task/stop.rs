//! Why a run ends without being done, and what it may never do on its own: the stop reasons, the
//! irreversible actions and the person's allowance for them.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Why a run ends without being done. The model names the first twelve; the harness itself the
/// rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// A human check on the page.
    Captcha,
    /// A code sent to a phone or an inbox the run cannot read.
    VerificationCode,
    /// A link in an email the person must open.
    VerificationLink,
    /// An identity number, a document, or a legal signature.
    Identity,
    /// Money.
    Payment,
    /// A sign-in the run has no credentials for.
    Credentials,
    /// The site refused the sign-in, the new account, and the password reset.
    AccountRejected,
    /// The page shows the task cannot be done here (closed, offline only, the wrong page).
    Unavailable,
    /// A choice only the person can make.
    Decision,
    /// A required field the person's details do not answer, and nothing can reasonably infer.
    MissingDetail,
    /// The page would not take what was asked of it.
    PageProblem,
    Other,
    /// The screen did not change for too many steps in a row.
    NoChange,
    /// The run reached its step limit.
    StepLimit,
    /// The time given for the task was used up (`Config::budget`).
    TimeLimit,
    /// The run spent what it may on its model calls (`Config::cost_limit`).
    CostLimit,
    /// The run used the tokens it may (`Config::token_limit`).
    TokenLimit,
    /// The same action failed too many steps in a row.
    RepeatedFailure,
    /// The run kept changing the same control and it would not settle (`progress.rs`).
    NoProgress,
    /// The model said done, but the screen never confirmed it.
    NotConfirmed,
    /// An action the person reserved for themselves was all that was left: the run ends ready
    /// for them to do it.
    Reserved,
}

impl StopReason {
    /// The reasons a person alone can deal with: the floor of any persistence policy.
    pub fn unavoidable() -> BTreeSet<StopReason> {
        [
            StopReason::Captcha,
            StopReason::VerificationCode,
            StopReason::VerificationLink,
            StopReason::Identity,
            StopReason::Payment,
            StopReason::Credentials,
            StopReason::AccountRejected,
            StopReason::Unavailable,
            StopReason::MissingDetail,
        ]
        .into_iter()
        .collect()
    }

    /// Whether the harness, not the model, names this reason: these end the run whatever the
    /// policy says, because the harness has already judged the run cannot go on.
    pub fn is_harness_own(self) -> bool {
        matches!(
            self,
            StopReason::NoChange | StopReason::RepeatedFailure | StopReason::NoProgress | StopReason::NotConfirmed | StopReason::Reserved
        ) || self.is_limit()
    }

    /// Whether the run ended for having used up what it was given, and not for what it met on the way.
    pub fn is_limit(self) -> bool {
        matches!(self, StopReason::StepLimit | StopReason::TimeLimit | StopReason::CostLimit | StopReason::TokenLimit)
    }
}

/// An action that commits something beyond the page and cannot be taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Irreversible {
    /// Sends or submits to someone: an application, a message, an order.
    Send,
    Pay,
    /// Publishes where others see it.
    Post,
    Delete,
    CreateAccount,
    /// Agrees, certifies, consents or signs in the person's name: a box that says "I certify that
    /// all of this is true", terms accepted, an electronic signature.
    Attest,
}

impl Irreversible {
    /// The action as a verb phrase: "send or submit", "pay", ...
    pub fn verb(self) -> &'static str {
        match self {
            Irreversible::Send => "send or submit",
            Irreversible::Pay => "pay",
            Irreversible::Post => "post",
            Irreversible::Delete => "delete",
            Irreversible::CreateAccount => "create an account",
            Irreversible::Attest => "agree, certify or sign",
        }
    }

    /// Whether a yes to this kind is kept for the next run (`grants.rs`). Money and deletion are
    /// not: each one is its own decision, with its own amount or its own thing.
    pub fn remembered(self) -> bool {
        !matches!(self, Irreversible::Pay | Irreversible::Delete)
    }
}

/// What the run may do on its own for one kind of irreversible action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Allowance {
    /// Do it without asking.
    Auto,
    /// Ask the person first; go on with the rest of the task while waiting.
    #[default]
    Ask,
    /// Never do it; when nothing else is left, end the run as ready for the person to do it.
    Never,
}
