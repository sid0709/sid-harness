//! The secure form of a run: which form of the page the person is asked to fill in, and what of it, when the run hands the page over for
//! something they have to type, or asks them for a detail no model may read. What they type goes from the platform's own form into the
//! page's by the browser, and no model has a part in it. Here is what is asked (`choice`), what code checks (`checks`), whether the page's
//! button may be pressed with it (`press`), and what the run hears of its end (`ends`): the sentences it always heard when the person
//! worked on the page or answered in private. The run's loop shows the form and has the browser fill it in
//! (`conduct/execution/secure_form.rs`).

mod checks;
mod choice;
mod ends;
mod press;
#[cfg(test)]
mod tests;

pub(crate) use checks::{FORMS_A_SITE, grew, other_site, safe, site, still_there};
pub(crate) use press::Press;

use super::*;
use crate::forms::{FieldKind, PageForm};
use crate::mission::SecureField;

/// A form for the person: what each of its fields is, and where what they type goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Made {
    /// The form of the page it fills in. None when no field of the page is known for it: what they type is then the run's to type, by its key.
    pub page: Option<PageForm>,
    pub slots: Vec<Slot>,
}

/// A field of the form.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Slot {
    pub field: SecureField,
    /// The field of the page it goes into (`FormField::id`).
    pub on_page: Option<u64>,
    /// The question of the run it answers.
    pub question: Option<String>,
}

impl Made {
    /// The questions it answers.
    pub fn questions(&self) -> Vec<String> {
        self.slots.iter().filter_map(|slot| slot.question.clone()).collect()
    }

    /// Whether the run handed the page over, and asked nothing.
    pub fn for_hand(&self) -> bool {
        self.slots.iter().all(|slot| slot.question.is_none())
    }
}
