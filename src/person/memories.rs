//! The person's Memory Vault (the app's docs/diary-memory-keys.md §5): what lasts between their orders, kept as
//! memories of three kinds: how the agent is to work for them (`instruction`), what they like or choose
//! (`preference`), and what holds of them that a later task needs (`fact`). Each is one sentence that stands alone. A
//! model finds them after each run, in the person's own words only (`writer`), and they are suggested to the person or
//! kept at once, as the person chose (`keeping`); the person sees, edits, pins and deletes them in Settings, and what
//! they wrote or edited is pinned, which the model never changes. A memory is never a secret: a text that looks like one
//! is refused here, whoever writes it.
//!
//! The Memory Vault is one file in the profile's folder (`memories.json`), changed under the lock beside it (`kept`).

mod keeping;
mod prompt;
pub mod suggested;
#[cfg(test)]
mod tests;
pub mod writer;

pub use keeping::Keeping;
pub use prompt::{PROMPT_CHARS, block, reference};

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::clip_text;

/// The Memory Vault's file in the profile's folder.
pub const FILE: &str = "memories.json";
/// The most memories kept.
pub const MAX_MEMORIES: usize = 500;
/// The most characters of a memory the model writes.
pub const AI_CHARS: usize = 300;
/// The most characters of one the person writes, or that came from their earlier vault: a note of many lines stays
/// whole.
pub const OWN_CHARS: usize = 4_000;
/// The most characters of the person's words a memory keeps as its source.
const SOURCE_CHARS: usize = 200;

/// What a memory is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// How the agent is to work for the person: "Ask before any purchase over 100,000 won."
    Instruction,
    /// What they like or choose: "Aisle seats on flights."
    Preference,
    /// What holds of them that a later task needs: "Lives in Mapo-gu, Seoul."
    #[default]
    Fact,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Instruction, Kind::Preference, Kind::Fact];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Instruction => "instruction",
            Kind::Preference => "preference",
            Kind::Fact => "fact",
        }
    }

    pub fn parse(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name.trim().to_ascii_lowercase())
    }
}

/// Who wrote a memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The model, from the person's words after a run.
    #[default]
    Ai,
    /// The person, in Settings.
    Person,
    /// Brought from the person's earlier vault: a note they wrote, or an answer they gave.
    Moved,
}

/// Where a memory came from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub by: By,
    /// The day it was kept, or last changed by the model: `2026-12-17`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub day: String,
    /// The person's words it was made from, cut short; or the path of the note it was brought from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub words: String,
}

/// One memory.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// `m-` and eight hex digits; what the model names it by.
    pub id: String,
    pub kind: Kind,
    pub text: String,
    /// The one site it is about, as a registrable domain; empty when it holds everywhere.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub site: String,
    #[serde(default)]
    pub source: Source,
    /// The person wrote or edited it: the model does not change or remove it.
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub created_ms: u64,
    #[serde(default)]
    pub updated_ms: u64,
    /// How many runs named it as used, and when the last did.
    #[serde(default)]
    pub used: u32,
    #[serde(default)]
    pub last_used_ms: u64,
}

/// The Memory Vault as its file holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memories {
    /// Whether the model keeps memories by itself after each run: all that a platform which cannot suggest knows, and an
    /// older Sid. On in a file nobody chose in (`keeping`).
    #[serde(default = "on")]
    pub automatic: bool,
    /// What the person chose in Settings > Memory Vault; none in a file from before there was a choice.
    #[serde(default, deserialize_with = "keeping::known", skip_serializing_if = "Option::is_none")]
    keeping: Option<Keeping>,
    #[serde(default)]
    pub memories: Vec<Memory>,
    /// What waits for the person's yes.
    #[serde(default, deserialize_with = "suggested::readable", skip_serializing_if = "Vec::is_empty")]
    suggested: Vec<suggested::Suggestion>,
    /// The hash of each sentence they turned down (`suggested::declined`), the last one last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    declined: Vec<String>,
    /// How many times in a row the person turned down what was suggested.
    #[serde(default, skip_serializing_if = "is_zero")]
    turned_down: u32,
}

fn on() -> bool {
    true
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

impl Default for Memories {
    fn default() -> Self {
        Memories {
            automatic: true,
            keeping: None,
            memories: Vec::new(),
            suggested: Vec::new(),
            declined: Vec::new(),
            turned_down: 0,
        }
    }
}

/// Why a memory was not kept or changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It says nothing.
    Empty,
    /// It holds what looks like a card, account or identity number, or a key: that belongs in the Key Vault.
    Secret,
    /// The Memory Vault already holds it, under this id.
    Same(String),
    /// The Memory Vault holds `MAX_MEMORIES`.
    Full,
    /// There is no memory of that id.
    Unknown,
    /// The person wrote or edited it, and only they change it.
    Pinned,
}

impl Memories {
    pub fn get(&self, id: &str) -> Option<&Memory> {
        self.memories.iter().find(|memory| memory.id == id.trim())
    }

    /// Keeps a new memory: its id, or why it was not kept.
    pub fn add(&mut self, kind: Kind, text: &str, site: &str, source: Source, now_ms: u64) -> Result<String, Refusal> {
        let text = checked(text, source.by)?;
        if let Some(same) = self.same(&text, None) {
            return Err(Refusal::Same(same));
        }
        if self.memories.len() >= MAX_MEMORIES {
            return Err(Refusal::Full);
        }
        let id = new_id("m-", |id| self.get(id).is_some());
        let pinned = source.by != By::Ai;
        let source = Source { words: clip_text(source.words.trim(), SOURCE_CHARS), ..source };
        self.memories.push(Memory {
            id: id.clone(),
            kind,
            text,
            site: site_name(site),
            source,
            pinned,
            created_ms: now_ms,
            updated_ms: now_ms,
            used: 0,
            last_used_ms: 0,
        });
        Ok(id)
    }

    /// Changes the words of a memory, and its kind when one is given. A change the person makes pins it; the model
    /// changes no pinned memory.
    pub fn update(&mut self, id: &str, kind: Option<Kind>, text: &str, by: By, day: &str, now_ms: u64) -> Result<(), Refusal> {
        let text = checked(text, by)?;
        if let Some(same) = self.same(&text, Some(id)) {
            return Err(Refusal::Same(same));
        }
        let memory = self.memories.iter_mut().find(|memory| memory.id == id.trim()).ok_or(Refusal::Unknown)?;
        if memory.pinned && by == By::Ai {
            return Err(Refusal::Pinned);
        }
        memory.text = text;
        memory.kind = kind.unwrap_or(memory.kind);
        memory.updated_ms = now_ms;
        match by {
            By::Ai => memory.source.day = day.to_string(),
            By::Person | By::Moved => memory.pinned = true,
        }
        Ok(())
    }

    /// Takes a memory out: the person may take any, the model only one that is not pinned.
    pub fn remove(&mut self, id: &str, by: By) -> Result<Memory, Refusal> {
        let at = self.memories.iter().position(|memory| memory.id == id.trim()).ok_or(Refusal::Unknown)?;
        if self.memories[at].pinned && by == By::Ai {
            return Err(Refusal::Pinned);
        }
        Ok(self.memories.remove(at))
    }

    /// Pins a memory, or lets the model change it again.
    pub fn pin(&mut self, id: &str, pinned: bool) -> Result<(), Refusal> {
        let memory = self.memories.iter_mut().find(|memory| memory.id == id.trim()).ok_or(Refusal::Unknown)?;
        memory.pinned = pinned;
        Ok(())
    }

    /// Counts a run's use of the memories it named, once each.
    pub fn used(&mut self, ids: &[String], now_ms: u64) {
        for memory in self.memories.iter_mut().filter(|memory| ids.iter().any(|id| id.trim() == memory.id)) {
            memory.used = memory.used.saturating_add(1);
            memory.last_used_ms = now_ms;
        }
    }

    /// The id of a memory that says the same as `text`, other than `except`.
    fn same(&self, text: &str, except: Option<&str>) -> Option<String> {
        let wanted = normalized(text);
        self.memories
            .iter()
            .filter(|memory| except.is_none_or(|id| memory.id != id.trim()))
            .find(|memory| normalized(&memory.text) == wanted)
            .map(|memory| memory.id.clone())
    }
}

/// An id that is not `taken`: `kind` and eight hex digits.
fn new_id(kind: &str, taken: impl Fn(&str) -> bool) -> String {
    for next in 1u32.. {
        let mut bytes = [0u8; 4];
        if getrandom::fill(&mut bytes).is_err() {
            bytes = next.to_be_bytes();
        }
        let id = format!("{kind}{}", bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>());
        if !taken(&id) {
            return id;
        }
    }
    unreachable!("there are more ids than memories")
}

/// The words of a memory as kept, or why they are not: trimmed, clipped to what its writer may write, and never what
/// looks like a secret.
fn checked(text: &str, by: By) -> Result<String, Refusal> {
    let text = match by {
        // The model's memory is one line.
        By::Ai => clip_text(&text.split_whitespace().collect::<Vec<_>>().join(" "), AI_CHARS),
        By::Person | By::Moved => clip_text(text.trim(), OWN_CHARS),
    };
    if text.trim().is_empty() {
        return Err(Refusal::Empty);
    }
    if crate::learn::redact(&text) != text {
        return Err(Refusal::Secret);
    }
    Ok(text)
}

/// Words as two memories are compared: lowercase, one space between words, no closing stop.
fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase().trim_end_matches(['.', '!', '。']).to_string()
}

/// The site a memory is about, as a registrable domain: from an address or a host; empty for none.
pub fn site_name(site: &str) -> String {
    let site = site.trim();
    if site.is_empty() {
        return String::new();
    }
    if site.contains("://") { crate::recipes::site_of(site) } else { crate::recipes::site_of(&format!("https://{site}")) }
}

/// The Memory Vault's file in `folder`.
pub fn path(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

/// The Memory Vault kept in `folder`. A missing file is an empty one, and so is one that cannot be read, which says
/// so.
pub fn load(folder: &Path) -> Memories {
    let file = path(folder);
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Memories::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|why| {
        eprintln!("The Memory Vault {} could not be read, and is taken as empty: {why}", file.display());
        Memories::default()
    })
}

/// Changes the Memory Vault in `folder` under the lock beside its file, and writes it whole when `change` changed it.
pub fn change<T>(folder: &Path, change: impl FnOnce(&mut Memories) -> T) -> Result<T, String> {
    let file = path(folder);
    let _held = crate::kept::lock(&file).ok();
    let mut memories = load(folder);
    let before = memories.clone();
    let result = change(&mut memories);
    if memories != before {
        std::fs::create_dir_all(folder).map_err(|e| format!("make {}: {e}", folder.display()))?;
        let text = serde_json::to_string_pretty(&memories).map_err(|e| format!("encode the Memory Vault: {e}"))?;
        let temporary = crate::kept::temporary(&file);
        std::fs::write(&temporary, text).map_err(|e| format!("write {}: {e}", temporary.display()))?;
        std::fs::rename(&temporary, &file).map_err(|e| format!("replace {}: {e}", file.display()))?;
    }
    Ok(result)
}
