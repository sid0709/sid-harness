//! What the run knows of a `fill` that the reading of the answer does not (`model::entries`): which of its values name a file
//! it may attach, and what is kept of the answer when some of them are secret.

use crate::history::kept;
use crate::model::{self, RawAction};
use crate::page::PageMap;
use crate::session::Session;
use crate::trace::ModelCall;

/// Takes the words the fills of an answer type as secret out of the answer as it is kept, in the history and in the trace.
pub(super) fn hide_secrets(actions: &mut [RawAction], page: Option<&PageMap>, content: &mut String, calls: &mut [ModelCall]) {
    let secrets = model::secrets(actions, page);
    if secrets.is_empty() {
        return;
    }
    for text in calls.iter_mut().map(|call| &mut call.content).chain([content]) {
        *text = kept::without_secrets(text, &secrets);
    }
}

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
