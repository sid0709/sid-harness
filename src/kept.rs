//! The files runs keep for each other: what they learned of a site, how to work a kind of control,
//! the plans that carried a page on, what the person allowed, how often a saved answer was used.
//! Runs in several tabs, and benchmark runs, keep them at the same time, so each change is read,
//! merged and written while holding a lock beside the file, through a temporary file no other
//! process uses: one run never writes over what another has just kept.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

/// The lock on a kept file, held until it is dropped.
pub struct Lock(#[allow(dead_code)] File);

/// Waits for the lock beside `path` (`<name>.lock`, made if there is none) and holds it. A caller that
/// cannot get it goes on without (`.ok()`): the change is then kept as it always was.
pub fn lock(path: &Path) -> Result<Lock, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("make {}: {e}", parent.display()))?;
    }
    let beside = beside(path, ".lock");
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(&beside).map_err(|e| format!("open {}: {e}", beside.display()))?;
    file.lock().map_err(|e| format!("lock {}: {e}", beside.display()))?;
    Ok(Lock(file))
}

/// A temporary file beside `path` that only this process writes: its id is in the name.
pub fn temporary(path: &Path) -> PathBuf {
    beside(path, &format!(".{}.tmp", std::process::id()))
}

/// `path` with `suffix` added to the file's name (`grants.json` to `grants.json.lock`).
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_and_the_temporary_file_sit_beside_the_kept_file() {
        let path = Path::new("/data/app/grants.json");
        assert_eq!(beside(path, ".lock"), Path::new("/data/app/grants.json.lock"));
        assert_eq!(temporary(path), Path::new(&format!("/data/app/grants.json.{}.tmp", std::process::id())));
    }

    #[test]
    fn a_second_holder_waits_for_the_first() {
        let folder = std::env::temp_dir().join(format!("sid-kept-{}", std::process::id()));
        let path = folder.join("notes.json");
        let first = lock(&path).unwrap();
        let waiting = std::thread::spawn({
            let path = path.clone();
            move || lock(&path).map(|_| ()).is_ok()
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!waiting.is_finished(), "the second holder got the lock while the first held it");
        drop(first);
        assert!(waiting.join().unwrap());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
