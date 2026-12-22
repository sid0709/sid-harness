//! Copies of files on their way into a chat's folder. A file may be as large as its disk, so none is ever held in memory
//! whole, and the chat's other files are not held up while one is copied or compared.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// How much of two files is compared at a time.
const COMPARED: usize = 256 * 1024;
/// How the name of a copy begins that has no place yet; the number of the process that makes it comes next.
const COMING: &str = ".coming-";

/// A copy that stands in the folder under a name no list shows, until it is put in its place. Dropped before that, it is gone.
pub(super) struct Coming(PathBuf);

impl Coming {
    /// A copy of the file at `from` in `folder`.
    pub(super) fn copied(from: &Path, folder: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(folder)?;
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let coming = Self(folder.join(format!("{COMING}{}-{number}", std::process::id())));
        fs::copy(from, &coming.0)?;
        Ok(coming)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }

    pub(super) fn put(self, to: &Path) -> io::Result<()> {
        fs::rename(&self.0, to)
    }
}

impl Drop for Coming {
    fn drop(&mut self) {
        // Nothing is there any more once the copy has its place.
        let _ = fs::remove_file(&self.0);
    }
}

/// Lets go of the copies that a process which is gone had begun: they may be large, and nobody will give them a place.
pub(super) fn sweep(folder: &Path) {
    let ours = format!("{COMING}{}-", std::process::id());
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(COMING) && !name.starts_with(&ours) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Whether two files hold the same: read side by side, and only as far as they are alike.
pub(super) fn alike(one: &Path, other: &Path) -> bool {
    let open = |path: &Path| {
        let file = File::open(path).ok()?;
        let size = file.metadata().ok()?.len();
        Some((file, size))
    };
    let (Some((mut one, size)), Some((mut other, other_size))) = (open(one), open(other)) else { return false };
    if size != other_size {
        return false;
    }
    let (mut left, mut right) = (vec![0; COMPARED], vec![0; COMPARED]);
    loop {
        match one.read(&mut left) {
            Ok(0) => return true,
            Ok(read) if other.read_exact(&mut right[..read]).is_ok() && left[..read] == right[..read] => {}
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_files_are_alike_when_every_byte_of_them_is() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = folder.path().join(name);
            fs::write(&path, bytes).unwrap();
            path
        };
        // Longer than what is compared at a time, and different in the very last byte.
        let long = vec![7u8; 2 * COMPARED + 5];
        let mut other = long.clone();
        *other.last_mut().unwrap() = 8;
        let (one, same, different) = (file("one", &long), file("same", &long), file("different", &other));
        assert!(alike(&one, &same) && !alike(&one, &different));
        assert!(!alike(&one, &file("short", &long[1..])));
        assert!(alike(&file("empty", b""), &file("empty too", b"")));
        assert!(!alike(&one, &folder.path().join("none")));
    }

    #[test]
    fn a_copy_that_gets_no_place_leaves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let (from, into) = (folder.path().join("a.txt"), folder.path().join("chat"));
        fs::write(&from, "words").unwrap();
        let held = Coming::copied(&from, &into).unwrap();
        assert_eq!(fs::read(held.path()).unwrap(), b"words");
        drop(held);
        assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
        assert!(Coming::copied(&folder.path().join("none"), &into).is_err());
        Coming::copied(&from, &into).unwrap().put(&into.join("a.txt")).unwrap();
        assert_eq!(fs::read_dir(&into).unwrap().count(), 1);
    }

    #[test]
    fn a_copy_begun_by_a_process_that_is_gone_goes_when_the_folder_is_opened() {
        let folder = tempfile::tempdir().unwrap();
        let from = folder.path().join("a.txt");
        fs::write(&from, "words").unwrap();
        let chat = folder.path().join("chat");
        let ours = Coming::copied(&from, &chat).unwrap();
        // No process has the number nought to give.
        let left = chat.join(format!("{COMING}0-3"));
        fs::write(&left, "half of a large").unwrap();
        super::super::Workspace::open(&chat);
        assert!(!left.exists());
        assert!(ours.path().exists(), "one that is being made here stays");
    }
}
