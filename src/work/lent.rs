//! The chat's files as a program gets them: copies, in a folder of its own. A program writes over, renames and deletes what it
//! finds, may be stopped in the middle, and may run beside another one. On copies none of that reaches what the chat keeps, and
//! what a program made is known to be its own. Once it has ended the chat takes over what it left, and only what was made in
//! this chat is changed by it: what the person handed over, a download and the picture of a page stay as they came, and a
//! program's version of one is put beside it. On a disk whose files share their blocks until one is changed, a copy costs no
//! room and next to no time.
//!
//! One of several parts of a task that are worked on at the same time has its own files lent to it and those for all, and what
//! its program leaves is its own: two parts that both write `out.pdf` have one each (`Workspace::lent`).

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::SystemTime,
};

use super::{Origin, WorkFile, Workspace, copy, kind, names};

/// The files of a chat lent to one program.
pub(super) struct Lent {
    folder: Own,
    /// The copies, each by the name the program finds it under.
    copies: HashMap<String, Copied>,
    /// The files that could not be copied, and why.
    pub(super) missing: Vec<String>,
}

/// A copy of one of the chat's files.
struct Copied {
    /// The name that one has in the chat.
    of: String,
    /// What the disk said of it and of the copy when it was copied.
    kept: Mark,
    copy: Mark,
}

/// What the chat took over from a program.
#[derive(Debug, Default)]
pub(super) struct Left {
    /// The files it made or changed, as the chat has them now, each with why it is not called as the program called it.
    pub(super) files: Vec<(WorkFile, String)>,
    /// The names of the files it took away, which the chat no longer has.
    pub(super) gone: Vec<String>,
    /// What came out otherwise than the program did it, a sentence each.
    pub(super) notes: Vec<String>,
}

impl Lent {
    pub(super) fn of(workspace: &Workspace) -> Result<Self, String> {
        let mut lent = Self { folder: Own::new()?, copies: HashMap::new(), missing: Vec::new() };
        // The files are held meanwhile, so that none is copied while the chat is writing it.
        for (name, file) in workspace.lent(&workspace.held()) {
            match copied(&workspace.folder().join(&file.name), &lent.folder().join(name)) {
                Ok((kept, copy)) => drop(lent.copies.insert(name.to_owned(), Copied { of: file.name.clone(), kept, copy })),
                Err(error) => lent.missing.push(format!("{} ({error})", file.name)),
            }
        }
        Ok(lent)
    }

    /// The folder the program runs in.
    pub(super) fn folder(&self) -> &Path {
        &self.folder.0
    }

    /// Takes over what the program left in its folder, which goes.
    pub(super) fn back(self, workspace: &Workspace) -> Left {
        let mut left = Left::default();
        let found = match names::Found::under(self.folder()) {
            Ok(found) => found,
            Err(error) => {
                left.notes.push(format!("Nothing it did to the files is kept, for its folder could not be read any more: {error}."));
                return left;
            }
        };
        let mut files = workspace.held();
        // What it took away goes first: a new file may need its name, or a folder where it stood.
        self.take_away(workspace, &mut files, &found, &mut left);
        let mut taken: HashSet<String> = files.iter().map(|file| file.name.to_lowercase()).collect();
        let mut lost = Vec::new();
        for name in &found.files {
            match self.take_over(workspace, &mut files, &mut taken, name) {
                Ok(Some(file)) => left.files.push(file),
                Ok(None) => {}
                Err(why) => lost.push(format!("{name} ({why})")),
            }
        }
        lost.extend(found.closed.iter().map(|(folder, error)| format!("what is in {folder} ({error})")));
        left.note("These could not be kept", &lost);
        left.note("Not kept, being links or having names the chat does not take", &found.others);
        if !left.files.is_empty() || !left.gone.is_empty() {
            workspace.keep(&files);
        }
        left
    }

    fn take_away(&self, workspace: &Workspace, files: &mut Vec<WorkFile>, found: &names::Found, left: &mut Left) {
        let there: HashSet<&String> = found.files.iter().collect();
        let missed = self.copies.iter().filter(|(name, _)| !there.contains(name) && !found.may_hold(name));
        let mut missed: Vec<&Copied> = missed.map(|(_, copied)| copied).collect();
        missed.sort_by_key(|copied| &copied.of);
        let (mut for_all, mut as_they_came, mut changed, mut held) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for Copied { of: name, kept, .. } in missed {
            let Some(at) = files.iter().position(|file| file.name == *name) else { continue };
            let path = workspace.folder().join(name);
            if !workspace.owns(name) {
                for_all.push(name.clone());
            } else if files[at].origin != Origin::Made {
                as_they_came.push(name.clone());
            } else if mark(&path).ok() != Some(*kept) {
                changed.push(name.clone());
            } else if let Err(error) = fs::remove_file(&path) {
                held.push(format!("{name} ({error})"));
            } else {
                files.remove(at);
                left.gone.push(name.clone());
                // The folders it leaves empty go with it.
                for folder in path.ancestors().skip(1).take_while(|folder| *folder != workspace.folder()) {
                    let _ = fs::remove_dir(folder);
                }
            }
        }
        left.note("Still there, for the others need them too", &for_all);
        left.note("Still there, for what was not made in this chat stays as it came", &as_they_came);
        left.note("Still there, for something else changed them meanwhile", &changed);
        left.note("These could not be taken away", &held);
    }

    /// Moves the file to the chat, when it is new or no longer as it was lent.
    fn take_over(&self, workspace: &Workspace, files: &mut Vec<WorkFile>, taken: &mut HashSet<String>, name: &str) -> Result<Option<(WorkFile, String)>, String> {
        let from = self.folder().join(name);
        let lent = self.copies.get(name);
        if lent.is_some_and(|lent| mark(&from).is_ok_and(|now| now == lent.copy)) {
            return Ok(None);
        }
        let old = lent.and_then(|lent| files.iter().position(|file| file.name == lent.of));
        let there = |file: &WorkFile| workspace.folder().join(&file.name);
        if old.is_some_and(|at| copy::alike(&from, &there(&files[at]))) {
            return Ok(None);
        }
        let free = |name: &str| if taken.contains(&name.to_lowercase()) { names::free(files, name) } else { name.to_owned() };
        let beside = |old: &str, why: &str| (free(&workspace.within(old)), format!("from {old}"), format!("in place of {old}, which {why}"));
        let (to, note, said) = match old.map(|at| &files[at]) {
            Some(file) if !workspace.owns(&file.name) => beside(&file.name, "stays as it is for the others"),
            Some(file) if file.origin != Origin::Made => beside(&file.name, "stays as it came"),
            Some(file) if mark(&there(file)).ok() != lent.map(|lent| lent.kept) => beside(&file.name, "something else changed meanwhile"),
            Some(file) => (file.name.clone(), file.note.clone(), String::new()),
            None => {
                let to = free(&workspace.named(name)?);
                let said = if to == workspace.within(&names::whole_letters(name)) { String::new() } else { format!("written as {name:?}") };
                (to, String::new(), said)
            }
        };
        let place = workspace.folder().join(&to);
        workspace.make_folder(&place)?;
        // The two folders may be on different disks.
        fs::rename(&from, &place).or_else(|_| fs::copy(&from, &place).map(drop)).map_err(|error| error.to_string())?;
        let file = workspace.as_it_is(&to, kind::of(&place)?, Origin::Made, &note)?;
        if let Some(at) = old.filter(|at| files[*at].name == to) {
            files.remove(at);
        }
        taken.insert(to.to_lowercase());
        files.push(file.clone());
        Ok(Some((file, said)))
    }
}

impl Left {
    fn note(&mut self, what: &str, names: &[String]) {
        if !names.is_empty() {
            self.notes.push(format!("{what}: {}.", few(names)));
        }
    }
}

/// The first of these names, and how many more there are.
pub(super) fn few(names: &[String]) -> String {
    const FEW: usize = 20;
    let more = names.len().saturating_sub(FEW);
    let more = if more == 0 { String::new() } else { format!(" and {more} more") };
    format!("{}{more}", names[..names.len().min(FEW)].join(", "))
}

/// Copies a file, and says what the disk says of both.
fn copied(from: &Path, to: &Path) -> io::Result<(Mark, Mark)> {
    let before = mark(from)?;
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    copy::copy(from, to)?;
    Ok((before, mark(to)?))
}

/// What the disk says of a file, which is another after every change to it: a program can give a file any time of writing, and
/// not the time at which it did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mark {
    bytes: u64,
    written: SystemTime,
    #[cfg(unix)]
    changed: (u64, i64, i64),
}

fn mark(path: &Path) -> io::Result<Mark> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let about = fs::symlink_metadata(path)?;
    Ok(Mark {
        bytes: about.len(),
        written: about.modified()?,
        #[cfg(unix)]
        changed: (about.ino(), about.ctime(), about.ctime_nsec()),
    })
}

/// A new folder among the computer's temporary ones, which nobody else reads and which goes with this.
struct Own(PathBuf);

impl Own {
    fn new() -> Result<Self, String> {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        loop {
            let path = std::env::temp_dir().join(format!("sid-program-{}-{}", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed)));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                // Left by an app that ended in the middle and had the same number.
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(format!("no folder could be made to run it in: {error}")),
            }
        }
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("Sid: the folder a program ran in could not be removed: {error}");
        }
    }
}

#[cfg(test)]
mod tests;
