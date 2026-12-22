//! What the run knows of a `fill` that the reading of the answer does not (`model::entries`): which of its values name a file
//! it may attach.

use crate::model::RawAction;
use crate::session::Session;

impl Session {
    /// Says of each entry whose value is the name of a file of the run which file that is: one the person gave, by its id or its
    /// name, or one of the chat's. What the control is decides what becomes of it: a field takes the name as text.
    pub(super) fn name_files(&self, actions: &mut [RawAction]) {
        for entry in actions.iter_mut().flat_map(RawAction::fill_entries) {
            let Some(named) = entry.value.as_str().map(str::trim).filter(|named| !named.is_empty()) else { continue };
            let given = self.task.resources.iter().find(|file| file.id == named).or_else(|| self.task.resources.iter().find(|file| file.name == named));
            let of_the_chat = || self.files.as_ref().and_then(|files| files.find(named)).map(|file| file.name);
            entry.file = given.map(|file| file.id.clone()).or_else(of_the_chat).or(entry.file.take());
        }
    }
}
