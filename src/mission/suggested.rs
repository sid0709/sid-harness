//! The suggestions of the Memory Vault in a mission: how they stand in its snapshot, and what the person's word on them
//! comes to (the app's docs/agent-asks.md §6). The Memory Vault itself is the platform's (`MissionVault`, `Keeper`).

use super::{Change, Effects, MissionSnapshot, MissionVault, Refusal, Suggested};
use crate::memories::suggested::NotKept;

impl MissionSnapshot {
    /// A run left something to ask or to tell. One window stands at a time: what an earlier one still asked waits in the
    /// Memory Vault.
    pub(super) fn suggest(&mut self, new: &Suggested) {
        let shown = self.suggested.get_or_insert_default();
        if !new.memories.is_empty() {
            shown.memories.clone_from(&new.memories);
            shown.stop = new.stop;
        }
        shown.secret |= new.secret;
        shown.full |= new.full;
    }

    /// A suggestion was answered, or waits no more.
    pub(super) fn close_suggestion(&mut self, suggestion: &str, kept: bool, at_ms: u64) {
        let Some(shown) = &mut self.suggested else { return };
        let before = shown.memories.len();
        shown.memories.retain(|one| one.id != suggestion);
        if kept && shown.memories.len() < before {
            shown.kept_ms = Some(at_ms);
        }
        if shown.is_empty() {
            self.suggested = None;
        }
    }
}

/// The person's word on a suggestion that stands in the mission. One that waits no more leaves it, and nothing is said.
pub(super) fn remember(mission: &MissionSnapshot, suggestion: String, keep: bool, text: Option<&str>, vault: &mut dyn MissionVault) -> Effects {
    let stands = mission.suggested.as_ref().is_some_and(|shown| shown.memories.iter().any(|one| one.id == suggestion));
    if !stands {
        return Effects { refused: Some(Refusal::NotOpen), ..Effects::default() };
    }
    match vault.answer_suggestion(&suggestion, keep, text) {
        Ok(()) => Effects { changes: vec![Change::SuggestionClosed { suggestion, kept: keep }], ..Effects::default() },
        Err(NotKept::Gone) => Effects {
            changes: vec![Change::SuggestionClosed { suggestion, kept: false }],
            refused: Some(Refusal::NotOpen),
            ..Effects::default()
        },
        Err(why) => Effects { refused: Some(Refusal::Vault { note: why.note().to_owned() }), ..Effects::default() },
    }
}

/// The person wants no more suggestions: those that stand are turned down, and nothing new is kept from now on.
pub(super) fn stop_suggesting(mission: &MissionSnapshot, vault: &mut dyn MissionVault) -> Effects {
    let Some(shown) = &mission.suggested else {
        return Effects { refused: Some(Refusal::NotOpen), ..Effects::default() };
    };
    let shown: Vec<String> = shown.memories.iter().map(|one| one.id.clone()).collect();
    match vault.stop_suggesting(&shown) {
        Ok(()) => {
            let closed = shown.into_iter().map(|suggestion| Change::SuggestionClosed { suggestion, kept: false });
            Effects { changes: closed.collect(), ..Effects::default() }
        }
        Err(why) => Effects { refused: Some(Refusal::Vault { note: why.note().to_owned() }), ..Effects::default() },
    }
}
