//! A file the run made, saved or pictured, as every view shows it to the person.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::work::{WorkFile, Workspace};

/// One file of the chat, where the person finds it on this device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MadeFile {
    /// Its name among the chat's files.
    pub name: String,
    pub path: PathBuf,
    /// What a person calls a file of its kind.
    pub called: String,
    pub media: String,
    pub bytes: u64,
    /// One line on what it is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl MadeFile {
    pub fn of(file: &WorkFile, files: &Workspace) -> Self {
        Self {
            name: file.name.clone(),
            path: files.folder().join(&file.name),
            called: file.called.clone(),
            media: file.media.clone(),
            bytes: file.bytes,
            note: file.note.clone(),
        }
    }
}
