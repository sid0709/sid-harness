//! What the person did not want kept: remembered only so far that the same sentence is not suggested again. Its keyed hash
//! stands in the Memory Vault's file, never the sentence, since what they did not want kept is not kept in another form.
//!
//! The key is a file of its own beside the Memory Vault (`memories.key`), made when the person first turns something
//! down. So the Memory Vault's file, copied or sent elsewhere, does not even tell whoever guesses a sentence that they
//! guessed right. Without its key the hashes say nothing, and what was turned down may be suggested once more.

use std::path::Path;

use ring::hmac;

use super::Op;
use crate::memories::normalized;

/// The key's file in the profile's folder.
const FILE: &str = "memories.key";
const KEY_BYTES: usize = 32;
/// How much of a hash is kept: enough that no two sentences of a person share it.
const HASH_BYTES: usize = 16;

/// The key that the hashes of one profile are made with.
pub(super) struct Key(hmac::Key);

impl Key {
    /// The key kept in `folder`; none when nothing was ever turned down there, or it cannot be read.
    pub(super) fn kept(folder: &Path) -> Option<Key> {
        let bytes = bytes_of(std::fs::read_to_string(folder.join(FILE)).ok()?.trim())?;
        Some(Key(hmac::Key::new(hmac::HMAC_SHA256, &bytes)))
    }

    /// The key kept in `folder`, made when there is none. The caller holds the Memory Vault's lock.
    pub(super) fn made(folder: &Path) -> Result<Key, String> {
        if let Some(key) = Key::kept(folder) {
            return Ok(key);
        }
        let mut bytes = [0u8; KEY_BYTES];
        getrandom::fill(&mut bytes).map_err(|e| format!("make the key: {e}"))?;
        let file = folder.join(FILE);
        let temporary = crate::kept::temporary(&file);
        std::fs::create_dir_all(folder).map_err(|e| format!("make {}: {e}", folder.display()))?;
        std::fs::write(&temporary, hex(&bytes)).map_err(|e| format!("write {}: {e}", temporary.display()))?;
        std::fs::rename(&temporary, &file).map_err(|e| format!("replace {}: {e}", file.display()))?;
        Ok(Key(hmac::Key::new(hmac::HMAC_SHA256, &bytes)))
    }

    /// What is kept of a sentence that was turned down. To keep a sentence and to forget it are two questions: a no to one
    /// is none to the other.
    pub(super) fn hash(&self, op: Op, text: &str) -> String {
        let asked = if op == Op::Remove { "forget" } else { "keep" };
        let tag = hmac::sign(&self.0, format!("{asked}\n{}", normalized(text)).as_bytes());
        hex(&tag.as_ref()[..HASH_BYTES])
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn bytes_of(hex: &str) -> Option<[u8; KEY_BYTES]> {
    let mut bytes = [0u8; KEY_BYTES];
    if hex.len() != 2 * KEY_BYTES || !hex.is_ascii() {
        return None;
    }
    for (at, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_has_one_hash_under_one_key_however_it_is_spaced_or_ended() {
        let folder = tempfile::tempdir().unwrap();
        assert!(Key::kept(folder.path()).is_none(), "no key before something is turned down");
        let key = Key::made(folder.path()).unwrap();
        let hash = key.hash(Op::Add, "Likes tea.");
        assert_eq!(hash.len(), 2 * HASH_BYTES);
        assert_eq!(key.hash(Op::Update, "likes  TEA"), hash);
        assert_ne!(key.hash(Op::Add, "Likes coffee."), hash);
        assert_ne!(key.hash(Op::Remove, "Likes tea."), hash, "to forget it is another question");
        assert_eq!(Key::made(folder.path()).unwrap().hash(Op::Add, "Likes tea."), hash, "the key made once is used again");
        let other = tempfile::tempdir().unwrap();
        assert_ne!(Key::made(other.path()).unwrap().hash(Op::Add, "Likes tea."), hash, "another profile, another key");
    }

    #[test]
    fn a_key_that_cannot_be_read_is_made_anew() {
        let folder = tempfile::tempdir().unwrap();
        for broken in ["", "00", "é", &"g".repeat(2 * KEY_BYTES)] {
            std::fs::write(folder.path().join(FILE), broken).unwrap();
            assert!(Key::kept(folder.path()).is_none(), "{broken:?}");
        }
        let hash = Key::made(folder.path()).unwrap().hash(Op::Add, "Likes tea.");
        assert_eq!(Key::kept(folder.path()).unwrap().hash(Op::Add, "Likes tea."), hash);
    }
}
