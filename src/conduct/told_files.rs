//! The files a run makes, saves and pictures, told to the person as they come (`Told::File`), wherever they came from: a
//! tool, a page's download, a picture of a page, a program.

use std::collections::HashMap;

use crate::{
    mission::{MadeFile, Told},
    work::{Origin, Workspace},
};

pub(super) struct ToldFiles {
    files: Workspace,
    /// The files that were told, or that were there before the run, and when each was last written.
    known: HashMap<String, u64>,
}

impl ToldFiles {
    pub(super) fn new(files: Workspace) -> Self {
        let known = files.files().into_iter().map(|file| (file.name.clone(), file.written())).collect();
        Self { files, known }
    }

    /// Tells each file that is new, or was written again, since the last time. The person's own are not told to them.
    pub(super) fn tell(&mut self, tell: impl Fn(Told)) {
        for file in self.files.files() {
            let told = self.known.insert(file.name.clone(), file.written());
            if told != Some(file.written()) && file.origin != Origin::Given {
                tell(Told::File(MadeFile::of(&file, &self.files)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::testing::Folder;

    #[test]
    fn a_file_is_told_when_it_is_made_and_when_it_is_made_anew_and_not_twice() {
        let folder = Folder::new("told-files");
        let files = Workspace::open(folder.path());
        files.write("before.txt", b"old", Origin::Made, "").unwrap();
        let mut told = ToldFiles::new(files.clone());
        let heard = RefCell::new(Vec::new());
        let tell = |say: Told| {
            let Told::File(file) = say else { panic!("a file") };
            heard.borrow_mut().push((file.name, file.bytes));
        };
        told.tell(tell);
        assert!(heard.borrow().is_empty(), "what was there before is known");
        files.write("plan.md", b"one", Origin::Made, "the plan").unwrap();
        files.write("brief.txt", b"mine", Origin::Given, "").unwrap();
        told.tell(tell);
        told.tell(tell);
        assert_eq!(heard.take(), [("plan.md".to_owned(), 3)], "told once, and the person's own not at all");
        std::thread::sleep(std::time::Duration::from_millis(5));
        files.write("plan.md", b"one and two", Origin::Made, "").unwrap();
        files.write("before.txt", b"newer", Origin::Made, "").unwrap();
        told.tell(tell);
        assert_eq!(heard.take(), [("plan.md".to_owned(), 11), ("before.txt".to_owned(), 5)]);
    }
}
