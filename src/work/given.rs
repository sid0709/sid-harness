//! What the person hands over, on its way into a chat: a look at it while it is still theirs alone, and the copies the chat
//! gets of it, of all of it or of nothing. A message is sent with every file it names or not at all.

use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{FileKind, LIST, Origin, WorkFile, Workspace, kind, names};

/// Something the person hands over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handed {
    /// A file of theirs, which stays where it is: the chat gets a copy.
    File(PathBuf),
    /// Something that is no file yet, such as a picture they copied, under the name it is to have.
    Bytes { name: String, bytes: Arc<[u8]> },
}

/// Why something cannot be handed over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// It is not where it was.
    Gone,
    /// It is a folder.
    Folder,
    /// It cannot be read.
    Unreadable,
    /// It can be read, and no copy of it could be kept: the disk is full, or the chat's folder cannot be written.
    Unkept,
}

impl Unfit {
    fn of(error: &io::Error) -> Self {
        if error.kind() == io::ErrorKind::NotFound { Self::Gone } else { Self::Unreadable }
    }
}

/// A file the chat took in, and whether it is one the chat had before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub file: WorkFile,
    new: bool,
}

impl Handed {
    /// What it is called.
    pub fn name(&self) -> String {
        match self {
            Self::File(path) => path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),
            Self::Bytes { name, .. } => name.clone(),
        }
    }

    /// What it is and how large, or why it cannot be handed over. A large archive takes a while to tell.
    pub fn look(&self) -> Result<(FileKind, u64), Unfit> {
        match self {
            Self::File(path) => {
                let bytes = fit(path)?;
                kind::of_file(path, &self.name()).map(|kind| (kind, bytes)).map_err(|error| Unfit::of(&error))
            }
            Self::Bytes { name, bytes } => Ok((kind::of_bytes(bytes, name), bytes.len() as u64)),
        }
    }

    fn fit(&self) -> Result<(), Unfit> {
        match self {
            Self::File(path) => fit(path).map(drop),
            Self::Bytes { .. } => Ok(()),
        }
    }
}

/// How large the file at `path` is, when it is one and can be read.
fn fit(path: &Path) -> Result<u64, Unfit> {
    let about = fs::metadata(path).map_err(|error| Unfit::of(&error))?;
    if about.is_dir() {
        return Err(Unfit::Folder);
    }
    if !about.is_file() {
        return Err(Unfit::Unreadable);
    }
    File::open(path).map(|_| about.len()).map_err(|error| Unfit::of(&error))
}

impl Workspace {
    /// Takes in a copy of each: all of them or, when one cannot be taken, none, with which one it is and why. What the chat
    /// has already, by name and by what is in it, is the file it has.
    pub fn take(&self, what: &[Handed]) -> Result<Vec<Taken>, (usize, Unfit)> {
        // A folder among large files is told before any of them is copied.
        for (at, handed) in what.iter().enumerate() {
            handed.fit().map_err(|why| (at, why))?;
        }
        let mut taken: Vec<Taken> = Vec::with_capacity(what.len());
        for (at, handed) in what.iter().enumerate() {
            let had = self.files();
            let got = match handed {
                Handed::File(from) => self.copy(from, &handed.name(), Origin::Given, ""),
                Handed::Bytes { name, bytes } => self.put_in(name, bytes),
            };
            match got {
                Ok(file) if taken.iter().any(|known| known.file.name == file.name) => {}
                Ok(file) => taken.push(Taken { new: !had.iter().any(|known| known.name == file.name), file }),
                Err(_) => {
                    self.put_back(&taken);
                    return Err((at, handed.fit().err().unwrap_or(Unfit::Unkept)));
                }
            }
        }
        Ok(taken)
    }

    /// Lets go of what was taken in and never said: the copies made for it are gone, and the files the chat had stay.
    pub fn put_back(&self, taken: &[Taken]) {
        for one in taken.iter().filter(|one| one.new) {
            self.remove(&one.file.name);
        }
    }

    fn put_in(&self, name: &str, bytes: &[u8]) -> Result<WorkFile, String> {
        let wanted = names::safe(name)?;
        let namesake = self.held().iter().find(|file| names::same(&file.name, &wanted) && file.bytes == bytes.len() as u64).cloned();
        match namesake {
            Some(same) if fs::read(self.folder().join(&same.name)).is_ok_and(|there| there == bytes) => Ok(same),
            _ => self.add(name, bytes, Origin::Given, ""),
        }
    }

    /// Takes a file off the disk and off the list. The folder of a chat that has no file left is gone, as before its first.
    fn remove(&self, name: &str) {
        let mut files = self.held();
        let Some(at) = files.iter().position(|file| file.name == name) else { return };
        files.remove(at);
        let _ = fs::remove_file(self.folder().join(name));
        if files.is_empty() {
            let _ = fs::remove_file(self.folder().join(LIST));
            let _ = fs::remove_dir(self.folder());
        } else {
            self.keep(&files);
        }
    }
}

/// The files by their names alone, as a message that is nothing but files is said.
pub fn named(files: &[WorkFile]) -> String {
    files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>().join(", ")
}

/// The person's own words in what they said with these files: none when it is the names of the files, which stand for a message
/// of files alone wherever a message needs words. What the app adds to a request comes after an empty line, and stays.
pub(crate) fn own_words<'a>(said: &'a str, files: &[WorkFile]) -> &'a str {
    match said.strip_prefix(&named(files)) {
        Some(rest) if !files.is_empty() && (rest.is_empty() || rest.starts_with("\n\n")) => rest.trim_start(),
        _ => said,
    }
}

#[cfg(test)]
mod tests;
