//! The thread as it stood when its last run ended needing the person: what the run that their answer begins is told.
//!
//! The person may have answered before: a run begun with another answer that they changed, or one that could not start. It did nothing,
//! and told of it the next run would read two answers to one question.

use super::{Item, Line, Page, Thread};

impl Thread {
    /// The thread up to the turn that asked, with the summaries written since. As it is when none asked.
    pub fn as_it_asked(&self) -> Thread {
        let Some(at) = self.asked_at() else { return self.clone() };
        let since = self.lines[at + 1..].iter().filter(|line| matches!(line.item, Item::Summary { .. }));
        Thread { lines: self.lines[..=at].iter().chain(since).cloned().collect(), ..self.clone() }
    }

    /// The page in view of the turn that asked, which the answer is about as the request was.
    pub fn asked_on(&self) -> Option<&Page> {
        match &self.lines[self.asked_at()?].item {
            Item::Agent { page, .. } if !page.is_empty() => Some(page),
            _ => None,
        }
    }

    fn asked_at(&self) -> Option<usize> {
        self.lines.iter().rposition(|line: &Line| matches!(&line.item, Item::Agent { status, .. } if status == "need_person"))
    }
}
