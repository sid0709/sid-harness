//! What the Memory Vault's writer did after a run, as a mission shows it.

use serde::{Deserialize, Serialize};

/// A change the Memory Vault's writer made, as a mission shows it: how, which memory, its kind and its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryLine {
    pub how: crate::memories::writer::How,
    pub id: String,
    pub kind: crate::memories::Kind,
    pub text: String,
    /// The person took it back.
    #[serde(default)]
    pub undone: bool,
}

impl MemoryLine {
    /// The changes of a run in the Memory Vault, as its mission shows them.
    pub fn of(outcome: &crate::memories::writer::Outcome) -> Vec<MemoryLine> {
        outcome
            .changes
            .iter()
            .map(|change| MemoryLine { how: change.how, id: change.id.clone(), kind: change.kind, text: change.text.clone(), undone: false })
            .collect()
    }

    /// Whether the person may take it back: a memory the writer added, not taken back yet.
    pub fn can_undo(&self) -> bool {
        self.how == crate::memories::writer::How::Added && !self.undone
    }
}
