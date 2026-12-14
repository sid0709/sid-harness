//! What a run is handed of the person's vault: their notes as the harness reads them, the files the task may upload,
//! and the copy on disk each file stands for. The platform reads the vault and fills it (Sid's `memory-vault`); the
//! run's browser hands a page the copy an upload names. Moved from Sid's `memory-vault` (`agent/read.rs`) as it was.

use std::path::{Path, PathBuf};

use crate::{task::Resource, vault::Vault};

/// What a run is given of the person's vault.
#[derive(Clone, Debug, Default)]
pub struct RunVault {
    pub vault: Vault,
    /// The files the task may upload, in the order they are shown.
    pub resources: Vec<Resource>,
    /// The copy on disk each file stands for, by id.
    pub files: Vec<(String, PathBuf)>,
}

impl RunVault {
    /// The copy an upload hands the page: the file it names, else the default, else the only one
    /// there is. Never the first of several: that is not a choice.
    pub fn file_for(&self, id: &str) -> Option<&Path> {
        let id = match id {
            "" => match self.resources.iter().find(|resource| resource.default) {
                Some(resource) => &resource.id,
                None if self.files.len() == 1 => &self.files[0].0,
                None => return None,
            },
            named => named,
        };
        self.files
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, path)| path.as_path())
    }

    /// Where the person keeps the file an upload attached: what its result says.
    pub fn label_of(&self, path: &Path) -> Option<&str> {
        let id = &self.files.iter().find(|(_, known)| known == path)?.0;
        self.resources
            .iter()
            .find(|resource| &resource.id == id)
            .map(|resource| resource.description.as_str())
            .filter(|description| !description.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resource(id: &str, default: bool) -> Resource {
        Resource { id: id.into(), description: format!("Files/{id}.pdf"), default, ..Resource::default() }
    }

    #[test]
    fn an_upload_gets_the_file_it_names_else_the_default_else_the_only_one_and_never_the_first_of_several() {
        let mut run = RunVault {
            resources: vec![resource("a", false), resource("b", false)],
            files: vec![("a".into(), PathBuf::from("/v/a.pdf")), ("b".into(), PathBuf::from("/v/b.pdf"))],
            ..RunVault::default()
        };
        assert_eq!(run.file_for("b"), Some(Path::new("/v/b.pdf")));
        assert_eq!(run.file_for(""), None, "two files and no default: no choice is made");
        assert_eq!(run.file_for("c"), None);
        run.resources[1].default = true;
        assert_eq!(run.file_for(""), Some(Path::new("/v/b.pdf")));
        assert_eq!(run.label_of(Path::new("/v/a.pdf")), Some("Files/a.pdf"));
        run.files.truncate(1);
        run.resources.truncate(1);
        assert_eq!(run.file_for(""), Some(Path::new("/v/a.pdf")), "the only file there is");
        assert_eq!(run.label_of(Path::new("/v/b.pdf")), None);
    }
}
