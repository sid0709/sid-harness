//! The secure form of a run: what it asks the person for, where it goes, and how it stands. A view draws it as a form of its own, outside
//! the page and outside the chat. No value is in what is drawn, recorded or kept: what the person types goes to the run in a `FormReply`,
//! which cannot be printed or saved.

use serde::{Deserialize, Serialize};

use super::AskId;
use crate::{
    forms::{CardPart, FieldKind},
    sealed::Sealed,
};

/// Which form of which run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FormId {
    pub leg: u32,
    pub number: u32,
}

/// What the person is asked to fill in for the page, or for a question of the run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SecureForm {
    pub id: FormId,
    /// The questions for a detail that it answers; none when the run handed the page over.
    pub asks: Vec<AskId>,
    /// The address of the document that what is typed goes to, as the browser has it: the page's, or its frame's.
    pub goes_to: String,
    /// The address of the page, when the form is in a frame of another site; empty else.
    pub inside: String,
    /// The address the page's form sends to, when that is another site than the one it is on; empty else.
    pub sends_to: String,
    pub fields: Vec<SecureField>,
    /// Filling it in also presses the page's button, whose words are `button`.
    pub sends: bool,
    pub button: String,
    pub state: FormState,
    /// How often the page showed the same form again after it was sent.
    pub again: u32,
    /// The number of the form that was sent right before this one, when this is the next step of the same thing (a name on one page, its
    /// password on the next): what was typed there belongs with what is typed here. Zero else.
    pub follows: u32,
    /// It stands in the place of one whose page changed before anything was typed into it. The person is told so, and types it anew.
    pub after_change: bool,
}

impl SecureForm {
    /// The same form on the mission's leg `leg`: a run counts its forms and questions, and does not know which run of the mission it is.
    pub fn on_leg(&self, leg: u32) -> Self {
        let mut form = self.clone();
        form.id.leg = leg;
        form.asks.iter_mut().for_each(|ask| ask.leg = leg);
        form
    }

    /// What it asks for, in the names of its fields.
    pub fn wants(&self) -> String {
        let names = self.fields.iter().map(|field| field.name.as_str()).filter(|name| !name.is_empty());
        names.collect::<Vec<_>>().join(", ")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SecureField {
    /// What a reply calls it.
    pub id: String,
    pub kind: FieldKind,
    /// The part of a payment card it takes, by HTML's name for it: a view can give it that part of a card the person has saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card: Option<CardPart>,
    /// The page's name for it, or the question's, as plain text of at most 40 characters.
    pub name: String,
    /// Its words stay private from every model, and it shows dots.
    pub private: bool,
    /// The page's own field shows what is typed into it, though it is private.
    pub shown: bool,
    /// The page does not take the form without it.
    pub required: bool,
    /// How many boxes in a row take it on the page, one character each; one for an ordinary field.
    pub boxes: u32,
}

/// How a form stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormState {
    /// The person can fill it in.
    #[default]
    Open,
    /// The browser types it into the page.
    Filling,
    /// It was sent, and the page is watched for what comes next.
    Sent,
    /// The page did not take what was typed in full. Nothing was sent.
    NotTaken,
    /// The page is not the one it was made for any more. Nothing was typed.
    Changed,
    /// The person fills the page in by hand, and no model looks on.
    ByHand,
    /// What was typed is given, and the run goes on with it: it stands in the page, or the run types it by its key where the page asks for
    /// it. The page has not taken it yet.
    Filled,
    /// It is over: what was typed was used and the form is gone from the page. Only now may a view keep it for the person.
    Done,
}

impl FormState {
    /// Whether the person can fill it in now.
    pub fn takes_words(self) -> bool {
        matches!(self, Self::Open | Self::NotTaken)
    }

    /// Whether the run still waits for the person with it: they can leave it, or do it on the page.
    pub fn is_open(self) -> bool {
        matches!(self, Self::Open | Self::NotTaken | Self::Changed | Self::ByHand)
    }

    /// Whether what it asked for is given: by the form, or by their hand on the page.
    pub fn is_given(self) -> bool {
        matches!(self, Self::ByHand | Self::Filled | Self::Done)
    }
}

/// What the person does with a form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormReply {
    /// What goes into its fields, by their ids.
    Fill { values: Vec<(String, Sealed)> },
    /// They do not give it.
    Skip,
    /// They fill the page in themselves.
    ByHand,
}
