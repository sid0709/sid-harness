//! The files of a chat in the hands of one of several parts of a task that are worked on at the same time. What a part
//! writes goes into a folder of its own, so that none writes over what another made; it is told of its own files and of
//! those that were there for all, and not of the others'. Whoever gave the parts out sees them all, by their full names.

use std::{collections::HashSet, sync::Arc};

use super::{WorkFile, Workspace, names};

/// The most letters of a part's title that name its folder.
const NAMED: usize = 60;

#[derive(Clone, Debug)]
pub(super) struct Part {
    /// The folder what it writes goes into, with a slash at its end.
    own: Arc<str>,
    /// Those of the parts worked on beside it.
    others: Arc<[String]>,
}

impl Part {
    pub(super) fn own(&self) -> &str {
        &self.own
    }

    pub(super) fn sees(&self, name: &str) -> bool {
        !self.others.iter().any(|other| name.starts_with(other.as_str()))
    }

    /// The name a file is written under: within its own folder, whatever folder it was asked for in.
    pub(super) fn within(&self, name: &str) -> String {
        if name.starts_with(&*self.own) { name.to_owned() } else { format!("{}{name}", self.own) }
    }

    /// The file a name means to the part: its own by that name first, then the one of that name for all, then whatever the name
    /// can only be among what it sees, its own before the others'. A name in full reaches any file of the chat.
    pub(super) fn meant<'a>(&self, files: &'a [WorkFile], name: &str) -> Option<&'a WorkFile> {
        let asked = names::safe(name.trim().trim_matches(['"', '\'', '`'])).ok()?;
        let named = |full: &str| files.iter().find(|file| names::same(&file.name, full));
        if let Some(file) = named(&self.within(&asked)).or_else(|| named(&asked)) {
            return Some(file);
        }
        let loosely = |seen: &dyn Fn(&str) -> bool| {
            let seen: Vec<WorkFile> = files.iter().filter(|file| seen(&file.name)).cloned().collect();
            let name = names::meant(&seen, &asked)?.name.clone();
            files.iter().find(|file| file.name == name)
        };
        loosely(&|name| name.starts_with(&*self.own)).or_else(|| loosely(&|name| self.sees(name)))
    }
}

impl Workspace {
    /// The name a file of this name is kept under: a part's in its own folder.
    pub(super) fn within(&self, name: &str) -> String {
        self.part.as_ref().map_or_else(|| name.to_owned(), |part| part.within(name))
    }

    /// Whether a file is one that whoever holds this may change: for a part, what stands in its own folder.
    pub(super) fn owns(&self, name: &str) -> bool {
        self.part.as_ref().is_none_or(|part| name.starts_with(part.own()))
    }

    /// The folder of a part, with a slash at its end; none for whoever is no part.
    pub(super) fn own_folder(&self) -> Option<&str> {
        self.part.as_ref().map(Part::own)
    }

    /// The files a program is to find, each by the name it stands under there. In the hands of a part its own stand there without
    /// their folder, by the names an earlier program of it gave them, and those for all beside them, but for one whose name the
    /// part has for one of its own. So nothing is there twice for a program that reads all there is.
    pub(super) fn lent<'a>(&self, files: &'a [WorkFile]) -> Vec<(&'a str, &'a WorkFile)> {
        let Some(part) = &self.part else { return files.iter().map(|file| (file.name.as_str(), file)).collect() };
        let mut lent: Vec<(&str, &WorkFile)> = files.iter().filter_map(|file| Some((file.name.strip_prefix(part.own())?, file))).collect();
        let own: HashSet<String> = lent.iter().map(|(name, _)| name.to_lowercase()).collect();
        let for_all = files.iter().filter(|file| !self.owns(&file.name) && part.sees(&file.name) && !own.contains(&file.name.to_lowercase()));
        lent.extend(for_all.map(|file| (file.name.as_str(), file)));
        lent
    }

    /// The files as each of the parts called `titles` is to see them.
    pub(crate) fn parts(&self, titles: &[&str]) -> Vec<Workspace> {
        let there = self.files();
        let mut folders: Vec<String> = Vec::new();
        for (at, title) in titles.iter().enumerate() {
            let named = folder(title).unwrap_or_else(|| format!("part {}", at + 1));
            // A part given out again goes on in the folder it had, as that is spelled there.
            let named = there.iter().find_map(|file| file.name.split_once('/').map(|(folder, _)| folder).filter(|folder| names::same(folder, &named))).map_or(named, str::to_owned);
            let free = |name: &str| !folders.iter().any(|taken| names::same(taken.trim_end_matches('/'), name));
            let name = if free(&named) { named } else { (2..).map(|number| format!("{named} ({number})")).find(|name| free(name)).expect("a number is always free") };
            folders.push(format!("{name}/"));
        }
        let part = |own: &String| Part { own: own.as_str().into(), others: folders.iter().filter(|folder| *folder != own).cloned().collect() };
        folders.iter().map(|own| Workspace { shelf: self.shelf.clone(), part: Some(part(own)) }).collect()
    }

    /// The names of the files a part has in its own folder; none for whoever is no part.
    pub(crate) fn of_the_part(&self) -> Vec<String> {
        let Some(part) = &self.part else { return Vec::new() };
        self.files().into_iter().map(|file| file.name).filter(|name| name.starts_with(part.own())).collect()
    }
}

/// The folder a title gives: one part of a path, short enough to be read in a list.
fn folder(title: &str) -> Option<String> {
    let short: String = title.replace(['/', '\\'], "-").chars().take(NAMED).collect();
    // A disk may drop a dot or a space at the end of a name.
    names::safe(short.trim_end_matches(['.', ' '])).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testing::Folder, work::Origin};

    fn names(files: &Workspace) -> Vec<String> {
        files.files().into_iter().map(|file| file.name).collect()
    }

    #[test]
    fn each_part_writes_into_a_folder_of_its_own_and_sees_what_was_there_for_all() {
        let folder = Folder::new("parts");
        let all = Workspace::open(folder.path());
        all.write("letter.md", b"Dear", Origin::Made, "").unwrap();
        let [north, south]: [Workspace; 2] = all.parts(&["North branch", "South branch"]).try_into().unwrap();
        for (part, said) in [(&north, b"north"), (&south, b"south")] {
            assert_eq!(part.find("letter").unwrap().name, "letter.md");
            // The one that was for all stays as it was: each has its own copy from now on.
            part.write("letter.md", said, Origin::Made, "").unwrap();
            part.add("sent.png", said, Origin::Picture, "").unwrap();
        }
        assert_eq!(std::fs::read(all.path("letter.md").unwrap()).unwrap(), b"Dear");
        assert_eq!(names(&north), ["letter.md", "North branch/letter.md", "North branch/sent.png"]);
        assert_eq!(names(&south), ["letter.md", "South branch/letter.md", "South branch/sent.png"]);
        assert_eq!(names(&all).len(), 5, "whoever gave them out sees them all");
        assert!(north.table().contains("North branch/sent.png") && !north.table().contains("South"));
        // Its own comes first; by its name in full, any file is reached.
        assert_eq!(std::fs::read(north.path("letter.md").unwrap()).unwrap(), b"north");
        assert_eq!(north.find("letter").unwrap().name, "North branch/letter.md");
        assert_eq!(north.find("South branch/letter.md").unwrap().name, "South branch/letter.md");
        assert_eq!(north.write("North branch/letter.md", b"again", Origin::Made, "").unwrap().name, "North branch/letter.md");
        assert_eq!(south.write("North branch/letter.md", b"other", Origin::Made, "").unwrap().name, "South branch/North branch/letter.md");
        assert_eq!(std::fs::read(all.path("North branch/letter.md").unwrap()).unwrap(), b"again");
        // What another part made is not what a name without its folder means.
        north.write("offer from the north.txt", b"9", Origin::Made, "").unwrap();
        assert!(south.find("offer from the north").is_none() && all.find("offer from the north").is_some());
        assert_eq!(north.of_the_part(), ["North branch/sent.png", "North branch/letter.md", "North branch/offer from the north.txt"]);
        assert!(all.of_the_part().is_empty());
    }

    #[test]
    fn a_folder_is_named_by_the_title_and_two_titles_alike_get_one_each() {
        let folder = Folder::new("parts-named");
        let all = Workspace::open(folder.path());
        let written = |titles: &[&str]| -> Vec<String> { all.parts(titles).iter().map(|part| part.write("a.txt", b"x", Origin::Made, "").unwrap().name).collect() };
        assert_eq!(written(&["R&D / Data: lead", "r&d / data: lead", "..", "Dr. A."]), ["R&D - Data- lead/a.txt", "r&d - data- lead (2)/a.txt", "part 3/a.txt", "Dr. A/a.txt"]);
        assert!(written(&[&"long ".repeat(40)])[0].len() < 80);
        // Given out again, a part goes on where it was.
        assert_eq!(written(&["dr. a"]), ["Dr. A/a.txt"]);
        assert_eq!(all.parts(&["dr. a"])[0].write("b.txt", b"x", Origin::Made, "").unwrap().name, "Dr. A/b.txt");
    }

    #[test]
    fn what_a_program_of_one_part_wrote_is_seen_by_it_alone() {
        let folder = Folder::new("parts-program");
        let all = Workspace::open(folder.path());
        let [one, two]: [Workspace; 2] = all.parts(&["One", "Two"]).try_into().unwrap();
        for part in ["One", "Two"] {
            std::fs::create_dir_all(folder.path().join(part)).unwrap();
            std::fs::write(folder.path().join(part).join("plot.csv"), b"a,b").unwrap();
        }
        assert_eq!(one.changes().iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["One/plot.csv"]);
        assert_eq!(two.changes().iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["Two/plot.csv"], "not taken by the other's look");
        assert!(one.changes().is_empty() && !one.is_empty());
        std::fs::remove_file(folder.path().join("One/plot.csv")).unwrap();
        two.changes();
        assert_eq!(names(&one), ["One/plot.csv"]);
        one.changes();
        assert!(one.is_empty() && !two.is_empty());
    }
}
