//! What a look tells once, held while no model reads it. The browser hands over the pages it read out of sight and what it has to say (a
//! file that came) with the next look, and keeps none of it: a look that a check, a wait for the page or a tool's call answered took
//! them with it, and the model had the same pages read again.

use super::*;
use crate::observe::ReadPage;

#[derive(Debug, Default)]
pub(crate) struct Unread {
    pages: Vec<ReadPage>,
    notes: Vec<String>,
}

impl Unread {
    /// Holds what this look tells once: the step it is answered with asks no model.
    pub(crate) fn hold(&mut self, obs: &mut Observation) {
        self.pages.append(&mut obs.pages_read);
        let said: Vec<String> = obs.said().filter(|note| !self.notes.contains(note)).cloned().collect();
        self.notes.extend(said);
    }

    /// Gives this look what the looks before it held, ahead of its own.
    pub(super) fn give(&mut self, obs: &mut Observation) {
        self.pages.append(&mut obs.pages_read);
        obs.pages_read = std::mem::take(&mut self.pages);
        let mut notes = std::mem::take(&mut self.notes);
        notes.retain(|note| !obs.notes.contains(note));
        notes.append(&mut obs.notes);
        obs.notes = notes;
    }
}
