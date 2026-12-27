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
pub(crate) use choice::made_of;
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
    /// How many fields it has had. Each has a number of its own, which none gets again once it is gone: what was typed belongs to it.
    numbered: u32,
}

/// A field of the form.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Slot {
    pub field: SecureField,
    /// The field of the page it goes into (`FormField::id`).
    pub on_page: Option<u64>,
    /// The question of the run it answers. None for what is asked for with it: of a page that was handed over, or the rest of a card.
    pub question: Option<String>,
}

impl Made {
    fn of(page: Option<PageForm>) -> Self {
        Self { page, ..Self::default() }
    }

    /// One more field, for the field `on_page` of the page and the run's `question`, where there are such.
    fn add(&mut self, field: SecureField, on_page: Option<u64>, question: Option<String>) {
        self.numbered += 1;
        self.slots.push(Slot { field: SecureField { id: self.numbered.to_string(), ..field }, on_page, question });
    }

    /// The questions it answers.
    pub fn questions(&self) -> Vec<String> {
        self.slots.iter().filter_map(|slot| slot.question.clone()).collect()
    }

    /// Asks no more for what answers none of the `open` questions. The rest of a card stays as long as one of them is about it.
    pub fn keep_open(&mut self, open: &[String]) {
        self.slots.retain(|slot| slot.question.as_ref().is_none_or(|question| open.contains(question)));
        if !self.slots.iter().any(|slot| slot.question.is_some() && slot.field.kind == FieldKind::Card) {
            self.keep_asked();
        }
    }

    /// Asks only for what the run asked for.
    pub fn keep_asked(&mut self) {
        self.slots.retain(|slot| slot.question.is_some());
    }
}
