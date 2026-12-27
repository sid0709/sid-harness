//! The forms of a page that a person can fill in, as the browser has them: where each is, where it sends, the fields it has and the button
//! it is sent with. No value is in any of these types: of what a field holds only the length is told. The run's secure form is made of them
//! (`engine/run/private_form.rs`), and the browser fills them in (`browse/tab/private_form.rs`).

use serde::{Deserialize, Serialize};

/// A form of the page, or fields that stand together without one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageForm {
    /// What it is told apart by while its document lives.
    pub id: u64,
    /// The address of the document it is in: the page's own, or its frame's.
    pub url: String,
    /// The address of the page, when the form is in a frame; empty else.
    pub page: String,
    /// Where it sends, when it names an address; empty when it sends to its own document or by a script.
    pub sends_to: String,
    pub fields: Vec<FormField>,
    /// The button that Enter would press, by HTML's rule for a form's default button; none when it has none that can be pressed.
    pub button: Option<FormButton>,
}

/// A field of a form that can be seen and typed in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FormField {
    /// Its number on the page's map, while its document lives (`PageNode::id`).
    pub id: u64,
    pub kind: FieldKind,
    /// The part of a payment card it takes, when it is one of those and takes the whole of it.
    pub card: Option<CardPart>,
    /// The page's own name for it, as plain text of one line.
    pub name: String,
    /// The page does not take the form without it.
    pub required: bool,
    /// How many characters it holds.
    pub holds: usize,
    /// The page shows dots and not what is typed.
    pub masked: bool,
    /// How many boxes in a row take it, one character each: a code's six, say. One for an ordinary field.
    pub boxes: u32,
}

/// What HTML says a field is for, by its type and its `autocomplete`, and by where it stands to a password box. No word of the page counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    /// A user name, or the mail address that stands for one.
    Username,
    Password,
    NewPassword,
    /// A code that is good once.
    Code,
    /// A part of a payment card: its number, name, date or code.
    Card,
    /// Anything else: the page has a name for it, HTML has none.
    #[default]
    Other,
}

impl FieldKind {
    /// Whether HTML marks it as something no model is to read.
    pub fn is_private(self) -> bool {
        matches!(self, Self::Password | Self::NewPassword | Self::Code | Self::Card)
    }
}

/// The part of a payment card that a field takes, by HTML's name for it. A part of the holder's name has none here: a card has the whole one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CardPart {
    /// The name on the card, which is no secret.
    Holder,
    Number,
    /// The month and the year in one field.
    Expiry,
    Month,
    Year,
    /// The last two digits of the year: the field has room for no more.
    ShortYear,
    /// The security code.
    Code,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FormButton {
    pub id: u64,
    /// The words on it, as plain text of one line; empty for one with a picture alone.
    pub name: String,
}

/// What is typed into a form of the page in one step: into which field the value of which key (`Secrets`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormFill {
    /// The form as it was shown to the person. The browser finds it again and types nothing when it is another one now.
    pub form: PageForm,
    /// A field's id, and the key of what goes into it.
    pub values: Vec<(u64, String)>,
    /// The form's button is pressed right after, with no look at the page between.
    pub press: bool,
}

/// How far filling a form came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filling {
    /// Every field holds what was typed, and the button was pressed.
    Pressed,
    /// Every field holds what was typed; nothing was pressed.
    Filled,
    /// The page or its form is not the one that was shown: nothing was typed.
    Changed,
    /// This field did not take what was typed in full: nothing was pressed, and what was typed into private fields was taken out again.
    NotTaken { field: u64 },
}

/// What the page shows once its form was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum After {
    /// The form is gone, and no other one that asks for something private stands there.
    Gone,
    /// The same form again. Its private fields were emptied before anything looked at it.
    Again { form: PageForm },
    /// Another form, with a private field.
    Next { form: PageForm },
}
