//! The person's Key Vault (the app's docs/diary-memory-keys.md §6): sensitive values kept by key, like a store of
//! keys and values, each entry the person makes being a tool of its own that types it, or sends it, where it is
//! allowed, without the model ever reading it. A card holds several parts (its number, expiry, code and holder), as a
//! hash does; a token, a number or a text holds one.
//!
//! The harness keeps the entries without their values in `keys.json` in the profile's folder; the values are the
//! platform's to keep, in the system's credential store, behind `KeyValues`. A run's browser asks the port for a
//! value at the moment it types it, and the value is in no prompt, history, trace or log.

mod entry;
pub mod request;
#[cfg(test)]
mod tests;
mod tool;

pub use entry::{KeyAsk, KeyEntry, KeyKind, NewKey};
pub use tool::{KeyUse, TOOL_PREFIX, parse_reference, reference, tools, use_of};

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// The Key Vault's file in the profile's folder.
pub const FILE: &str = "keys.json";
/// The most entries kept.
pub const MAX_KEYS: usize = 200;

/// Where the values of the Key Vault are kept: the system's credential store, one item a part. Only the person (in
/// Settings) and the run's browser (at the moment it types) ask for a value.
pub trait KeyValues: Send + Sync {
    /// The value of one part of an entry; none when there is none, or the person did not let it be read.
    fn value(&self, name: &str, part: &str) -> Option<Zeroizing<String>>;
    /// Keeps a value: whether it was kept.
    fn set(&self, name: &str, part: &str, value: &str) -> bool;
    fn delete(&self, name: &str, part: &str);
}

/// The Key Vault as its file holds it: the entries, with no value.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    #[serde(default)]
    pub entries: Vec<KeyEntry>,
}

impl Keys {
    pub fn get(&self, name: &str) -> Option<&KeyEntry> {
        self.entries.iter().find(|entry| entry.name == name.trim())
    }
}

/// The Key Vault's file in `folder`.
pub fn path(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

/// The Key Vault kept in `folder`; a missing or unreadable file is an empty one, which says so.
pub fn load(folder: &Path) -> Keys {
    let file = path(folder);
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Keys::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|why| {
        eprintln!("The Key Vault {} could not be read, and is taken as empty: {why}", file.display());
        Keys::default()
    })
}

/// Changes the Key Vault's file in `folder` under the lock beside it, and writes it whole when `change` changed it.
fn change<T>(folder: &Path, change: impl FnOnce(&mut Keys) -> T) -> Result<T, String> {
    let file = path(folder);
    let _held = crate::kept::lock(&file).ok();
    let mut keys = load(folder);
    let before = keys.clone();
    let result = change(&mut keys);
    if keys != before {
        std::fs::create_dir_all(folder).map_err(|e| format!("make {}: {e}", folder.display()))?;
        let text = serde_json::to_string_pretty(&keys).map_err(|e| format!("encode the Key Vault: {e}"))?;
        let temporary = crate::kept::temporary(&file);
        std::fs::write(&temporary, text).map_err(|e| format!("write {}: {e}", temporary.display()))?;
        std::fs::rename(&temporary, &file).map_err(|e| format!("replace {}: {e}", file.display()))?;
    }
    Ok(result)
}

/// Keeps a new entry in the Key Vault in `folder`, its values through `values`: the entry as kept, or why it was not.
/// A value the store would not keep takes the entry's other values back out with it.
pub fn create(folder: &Path, values: &dyn KeyValues, key: NewKey, given: &[(String, Zeroizing<String>)], now_ms: u64) -> Result<KeyEntry, String> {
    let keys = load(folder);
    if keys.entries.len() >= MAX_KEYS {
        return Err(format!("The Key Vault holds {MAX_KEYS} keys. Delete one first."));
    }
    let taken: Vec<&str> = keys.entries.iter().map(|entry| entry.name.as_str()).collect();
    let entry = key.entry(&taken, now_ms)?;
    entry.check_values(given)?;
    let mut kept: Vec<&str> = Vec::new();
    for part in &entry.parts {
        let value = given.iter().find(|(name, _)| name == part).map(|(_, value)| value.as_str()).unwrap_or("");
        if !values.set(&entry.name, part, value.trim()) {
            for done in kept {
                values.delete(&entry.name, done);
            }
            return Err("The system's credential store would not keep the value.".into());
        }
        kept.push(part);
    }
    change(folder, |keys| keys.entries.push(entry.clone()))?;
    Ok(entry)
}

/// Takes an entry out of the Key Vault in `folder`, with its values.
pub fn delete(folder: &Path, values: &dyn KeyValues, name: &str) -> Result<(), String> {
    let gone = change(folder, |keys| {
        let at = keys.entries.iter().position(|entry| entry.name == name.trim())?;
        Some(keys.entries.remove(at))
    })?;
    if let Some(entry) = gone {
        for part in &entry.parts {
            values.delete(&entry.name, part);
        }
    }
    Ok(())
}

/// Changes where an entry may be used and when it is asked about.
pub fn set_use(folder: &Path, name: &str, sites: &[String], ask: KeyAsk, http: bool) -> Result<(), String> {
    let sites = entry::clean_sites(sites)?;
    let found = change(folder, |keys| {
        let entry = keys.entries.iter_mut().find(|entry| entry.name == name.trim())?;
        entry.sites = sites;
        entry.ask = ask;
        entry.http = http && entry.kind == KeyKind::Token;
        Some(())
    })?;
    found.ok_or_else(|| format!("There is no key named {name:?}."))
}

/// Counts a use of an entry.
pub fn used(folder: &Path, name: &str, now_ms: u64) -> Result<(), String> {
    change(folder, |keys| {
        if let Some(entry) = keys.entries.iter_mut().find(|entry| entry.name == name.trim()) {
            entry.uses = entry.uses.saturating_add(1);
            entry.last_used_ms = Some(now_ms);
        }
    })
}
