//! The names of a chat's files: what a name may be, when two are the same, and which file a name means. A name comes from
//! the person's disk, from a page and from the model, so none is taken as it is.

use std::{borrow::Cow, ffi::OsStr, io, path::Path};

use icu_normalizer::ComposingNormalizerBorrowed;

use super::{Origin, WorkFile, kind::extension};

/// The longest a part of a name may be, in bytes: what file systems take.
const LONGEST: usize = 200;

/// A name a file can have in the folder: a path within it, no part hidden or going up, no sign a file system refuses. The
/// letters are put together as they are typed: a disk may keep "é" or "한" as the parts it is made of, and the model
/// writes it whole.
pub(super) fn safe(name: &str) -> Result<String, String> {
    let name = whole_letters(name.trim());
    let mut parts: Vec<String> = Vec::new();
    for part in name.split(['/', '\\']) {
        let part: String = part.trim().chars().map(|sign| if sign.is_control() || "<>:\"|?*".contains(sign) { '-' } else { sign }).collect();
        match part.trim_start_matches('.').trim() {
            "" if part == ".." => return Err(format!("{name:?} goes out of the folder of the files: give a name within it.")),
            "" => {}
            shown => parts.push(shortened(shown)),
        }
    }
    if parts.is_empty() { Err("The file needs a name.".into()) } else { Ok(parts.join("/")) }
}

/// A part cut to what a file system takes, with its end (`.pdf`) kept.
fn shortened(part: &str) -> String {
    if part.len() <= LONGEST {
        return part.to_owned();
    }
    let end = extension(part);
    let end = if end.is_empty() || end.len() > 12 { String::new() } else { format!(".{end}") };
    let room = LONGEST - end.len();
    let cut = (0..=room).rev().find(|at| part.is_char_boundary(*at)).unwrap_or(0);
    format!("{}{end}", part[..cut].trim_end())
}

pub(super) fn whole_letters(name: &str) -> Cow<'_, str> {
    ComposingNormalizerBorrowed::new_nfc().normalize(name)
}

/// Whether two names are one file's: most disks take capitals and small letters for the same.
pub(super) fn same(one: &str, other: &str) -> bool {
    one == other || one.to_lowercase() == other.to_lowercase()
}

/// The name a new file gets: the one asked for, or it with a number when a file has it.
pub(super) fn free(files: &[WorkFile], name: &str) -> String {
    let taken = |name: &str| files.iter().any(|file| same(&file.name, name));
    if !taken(name) {
        return name.to_owned();
    }
    let (folder, last) = name.rsplit_once('/').map_or(("", name), |(folder, last)| (folder, last));
    let (stem, end) = last.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map_or((last, String::new()), |(stem, end)| (stem, format!(".{end}")));
    let slash = if folder.is_empty() { "" } else { "/" };
    (2..).map(|number| format!("{folder}{slash}{stem} ({number}){end}")).find(|name| !taken(name)).expect("a number is always free")
}

/// The name a file written now gets: that of the file made in this chat that it is written over, or a free one beside what the
/// person gave, a download or the picture of a page. Those are what was given and what was there: they stay as they came.
pub(super) fn to_write(files: &[WorkFile], name: &str) -> Result<String, String> {
    let name = safe(name)?;
    Ok(match files.iter().find(|file| same(&file.name, &name)) {
        Some(file) if file.origin != Origin::Made => free(files, &name),
        Some(file) => file.name.clone(),
        None => name,
    })
}

/// The file a name means: the one named so; else the only one with that last part, or with that name or last part without its end.
pub(super) fn meant<'a>(files: &'a [WorkFile], name: &str) -> Option<&'a WorkFile> {
    let name = safe(name.trim().trim_matches(['"', '\'', '`'])).ok()?;
    let only = |matches: &dyn Fn(&WorkFile) -> bool| {
        let mut found = files.iter().filter(|file| matches(file));
        found.next().filter(|_| found.next().is_none())
    };
    let last = |file: &WorkFile| file.name.rsplit('/').next().unwrap_or_default().to_owned();
    let without_end = |full: &str| full.rsplit_once('.').is_some_and(|(stem, _)| same(stem, &name));
    files
        .iter()
        .find(|file| file.name == name)
        .or_else(|| only(&|file| same(&file.name, &name)))
        .or_else(|| only(&|file| same(&last(file), &name)))
        .or_else(|| only(&|file| without_end(&file.name)))
        .or_else(|| only(&|file| without_end(&last(file))))
}

/// What stands in a folder and the folders within it.
#[derive(Debug, Default)]
pub(super) struct Found {
    pub(super) files: Vec<String>,
    /// What is no file of the chat: a name that begins with a dot, and a link, which is not followed, for it may lead out.
    pub(super) others: Vec<String>,
    /// The folders that could not be read, and why: what stands in them is not known.
    pub(super) closed: Vec<(String, io::Error)>,
}

impl Found {
    /// What stands under `folder`, what a program keeps for itself left out; an `Err` when the folder itself cannot be read.
    pub(super) fn under(folder: &Path) -> io::Result<Self> {
        Self::within(folder, "")
    }

    /// The same for one of the folders within it, whose name has a slash at its end; what is found has its name in full.
    pub(super) fn within(folder: &Path, within: &str) -> io::Result<Self> {
        let mut found = Self::default();
        found.look(&folder.join(within), within)?;
        Ok(found)
    }

    fn look(&mut self, folder: &Path, within: &str) -> io::Result<()> {
        let mut entries: Vec<_> = std::fs::read_dir(folder)?.collect::<io::Result<_>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            let shown = format!("{within}{}", name.to_string_lossy());
            match entry.file_type() {
                _ if name == "__pycache__" => {}
                Ok(kind) if kind.is_dir() && !hidden(&name) => {
                    if let Err(error) = self.look(&entry.path(), &format!("{shown}/")) {
                        self.closed.push((shown, error));
                    }
                }
                Ok(kind) if kind.is_file() && !hidden(&name) => self.files.push(shown),
                _ => self.others.push(shown),
            }
        }
        Ok(())
    }

    /// Whether a file that was not found may be there all the same, in a folder that could not be read.
    pub(super) fn may_hold(&self, name: &str) -> bool {
        self.closed.iter().any(|(folder, _)| name.strip_prefix(folder.as_str()).is_some_and(|rest| rest.starts_with('/')))
    }
}

/// Whether a name is none a file of the chat can have: it begins with a dot, or it is no text.
fn hidden(name: &OsStr) -> bool {
    name.to_str().is_none_or(|name| name.starts_with('.'))
}
