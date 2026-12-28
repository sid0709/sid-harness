//! The files of the chat in a skill's hands: one it gives to its site (a mail's attachment, a file for a drive), and one the site
//! gave, kept among them. They are named as the `files` tool names them, and only the chat's own are at hand, as for an upload.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::Ctx;
use crate::browse::SkillRequest;

/// A file of the chat, as a page script takes it (`for_page`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChatFile {
    pub(super) name: String,
    pub(super) media: String,
    pub(super) bytes: u64,
    /// What is in it, in base64: a page takes text alone.
    pub(super) data: String,
}

impl ChatFile {
    pub(super) fn for_page(&self) -> Value {
        json!({"name": self.name, "type": self.media, "data": self.data})
    }
}

impl Ctx<'_> {
    /// The file of the chat a name means, when it has no more than `most` bytes.
    pub(super) fn file(&mut self, name: &str, most: u64) -> Result<ChatFile, String> {
        let file = self.native(SkillRequest::File { name: name.to_owned(), most })?;
        let word = |field: &str| file[field].as_str().map(str::to_owned);
        match (word("name"), word("data")) {
            (Some(name), Some(data)) => Ok(ChatFile { name, media: word("media").unwrap_or_default(), bytes: file["bytes"].as_u64().unwrap_or_default(), data }),
            _ => Err("The files of the chat are not at hand here: attach the file with an upload in a tab.".into()),
        }
    }

    /// Keeps what the site gave, in base64, among the files of the chat, and says the name it got there.
    pub(super) fn keep_file(&mut self, name: &str, data: &str, note: &str) -> Result<String, String> {
        let bytes = STANDARD.decode(data).map_err(|error| format!("what the site gave of {name} is not a file: {error}"))?;
        let kept = self.native(SkillRequest::Keep { name: name.to_owned(), bytes, note: note.to_owned() })?;
        kept["name"].as_str().map(str::to_owned).ok_or_else(|| "The files of the chat are not at hand here: nothing was kept.".into())
    }

    /// The file at an address of the skill's sites, downloaded by the browser into the files of the chat: the name it got there, and its
    /// size.
    pub(super) fn download(&mut self, url: &str) -> Result<(String, u64), String> {
        self.check_site(url)?;
        let kept = self.native(SkillRequest::Download { url: url.to_owned() })?;
        let name = kept["name"].as_str().ok_or("The files of the chat are not at hand here: give the address to a download action.")?;
        Ok((name.to_owned(), kept["bytes"].as_u64().unwrap_or_default()))
    }

    /// The files an option of a call names, one or a list, with no more than `most` bytes in all.
    pub(super) fn files(&mut self, given: Option<&Value>, most: u64) -> Result<Vec<ChatFile>, String> {
        let names: Vec<&str> = match given {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::String(name)) => vec![name],
            Some(Value::Array(names)) => names.iter().map(|name| name.as_str().or_else(|| name["name"].as_str())).collect::<Option<_>>().ok_or(HOW)?,
            Some(_) => return Err(HOW.into()),
        };
        let mut files: Vec<ChatFile> = Vec::new();
        for name in names {
            let left = most - files.iter().map(|file| file.bytes).sum::<u64>();
            files.push(self.file(name, left)?);
        }
        Ok(files)
    }
}

const HOW: &str = "files are the names of files of this chat, as the files tool lists them: files: [\"report.pdf\"]";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skillset::gmail::SKILL;
    use crate::skillset::testing::FakeSite;

    #[test]
    fn files_are_named_one_or_several_and_counted_together() {
        let mut site = FakeSite::new().file("notes.txt", "text/plain", b"abc").file("plan.pdf", "application/pdf", b"defgh");
        let mut ctx = Ctx::new(&mut site, &SKILL, true, false);
        assert_eq!(ctx.files(None, 9).unwrap(), []);
        let one = ctx.files(Some(&json!("notes.txt")), 9).unwrap();
        assert_eq!(one[0].for_page(), json!({"name": "notes.txt", "type": "text/plain", "data": "YWJj"}));
        assert_eq!(ctx.files(Some(&json!(["notes.txt", {"name": "plan.pdf"}])), 8).unwrap().len(), 2);
        assert!(ctx.files(Some(&json!(["notes.txt", "plan.pdf"])), 7).unwrap_err().contains("too large"));
        assert!(ctx.files(Some(&json!("gone.txt")), 7).unwrap_err().contains("gone.txt"));
        assert!(ctx.files(Some(&json!(7)), 7).unwrap_err().contains("report.pdf"));
        assert_eq!(ctx.keep_file("answer.txt", "YWJj", "from a mail").unwrap(), "answer.txt");
        assert_eq!(site.kept(), [("answer.txt".to_owned(), b"abc".to_vec())]);
        let mut ctx = Ctx::new(&mut site, &SKILL, true, false);
        assert_eq!(ctx.download("https://mail.google.com/mail/x/plan.pdf").unwrap(), ("plan.pdf".to_owned(), 5));
        assert!(ctx.download("https://files.example/plan.pdf").unwrap_err().contains("not one of the gmail skill's sites"));
    }

    /// A platform that has no files to give says nothing: the call says how else a file is attached.
    #[test]
    fn a_run_with_no_files_at_hand_says_so() {
        struct Bare;
        impl crate::repl::SessionPort for Bare {
            fn fetch(&mut self, _call: &crate::repl::FetchCall) -> Result<crate::repl::FetchReply, String> {
                Err("none".into())
            }
            fn site_page(&mut self, _call: &crate::browse::SitePage) -> Result<Value, String> {
                Err("none".into())
            }
        }
        let mut port = Bare;
        assert!(Ctx::new(&mut port, &SKILL, true, false).file("a.txt", 9).unwrap_err().contains("upload in a tab"));
    }
}
