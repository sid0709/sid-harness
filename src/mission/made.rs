//! A file of the chat as every view shows it to the person: one the run made, saved or pictured, or one they handed over.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::Change;
use crate::work::{Handed, Unfit, WorkFile, Workspace, own_words};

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

    /// Whether these words name the file, by its own name without the folder it is in.
    pub fn is_named_in(&self, words: &str) -> bool {
        let own = self.name.rsplit('/').next().unwrap_or_default();
        !own.is_empty() && words.contains(own)
    }

    /// What the person is about to hand over, as it is shown before it is a file of the chat: where it is now, when it is a file
    /// already. Read off the disk, which takes a while for a large archive.
    pub fn seen(handed: &Handed) -> Result<Self, Unfit> {
        let (kind, bytes) = handed.look()?;
        let path = match handed {
            Handed::File(path) => path.clone(),
            Handed::Bytes { .. } => PathBuf::new(),
        };
        Ok(Self { name: handed.name(), path, called: kind.called.into(), media: kind.media.into(), bytes, note: String::new() })
    }
}

impl Change {
    /// The files the chat took in for what the person says, `said`, as the change that comes right before it; none when there are
    /// none. A message of files alone is said by their names (`work::named`).
    pub fn given(files: &[WorkFile], of: &Workspace, said: &str) -> Option<Self> {
        let shown = || files.iter().map(|file| MadeFile::of(file, of)).collect();
        (!files.is_empty()).then(|| Self::Given { files: shown(), alone: own_words(said, files).is_empty() })
    }
}
