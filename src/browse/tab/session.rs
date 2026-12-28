//! The profile's login for a session script (`repl`). Each request of a script goes out through the platform's engine
//! with the storage of the run's tab, so no cookie value ever reaches the agent: it is told only whether a login
//! exists, by the names of the cookies. Moved from Sid's desktop browser (`browser/profile.rs`) as it was.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::{Tab, downloads::Came};
use crate::{
    browse::{SessionFetch, SitePage},
    repl::{FetchCall, FetchReply, SessionPort},
};

/// The run's tab as a script's way out: its requests with the profile's session, and the pages of a site the
/// platform keeps out of sight for the skills.
pub(super) struct Signed<'a>(pub(super) &'a Tab);

impl SessionPort for Signed<'_> {
    fn fetch_all(&mut self, calls: &[FetchCall]) -> Vec<Result<FetchReply, String>> {
        let tab = self.0;
        std::thread::scope(|scope| {
            let work: Vec<_> = calls.iter().map(|call| {
                std::thread::Builder::new().spawn_scoped(scope, move || {
                    tab.check()?;
                    tab.session_fetch(call)
                })
            }).collect();
            work.into_iter().map(|worker| match worker {
                Ok(worker) => worker.join().unwrap_or_else(|_| Err("Request worker stopped.".into())),
                Err(error) => Err(error.to_string()),
            }).collect()
        })
    }

    fn fetch(&mut self, call: &FetchCall) -> Result<FetchReply, String> {
        self.0.session_fetch(call)
    }

    fn native(&mut self, call: &crate::browse::SkillRequest) -> Result<Value, String> {
        use crate::browse::SkillRequest;
        match call {
            SkillRequest::Research(event) => {
                *self.0.research_write.lock().map_err(|_| "Research state unavailable")? = Some(event.clone());
                Ok(Value::Null)
            }
            SkillRequest::Diagnostic(data) => {
                self.0.diagnostic(data.clone());
                Ok(Value::Null)
            }
            SkillRequest::Files(arguments) => {
                let workspace = self.0.files.as_ref().ok_or(NO_FILES)?;
                crate::work::tool::Files { workspace, shop: &*self.0.shop, eyes: None }.done(arguments).map(Value::String)
            }
            SkillRequest::File { name, most } => self.0.lend_file(name, *most),
            SkillRequest::Keep { name, bytes, note } => {
                let files = self.0.files.as_ref().ok_or(NO_FILES)?;
                let kept = files.add(name, bytes, crate::work::Origin::Saved, note)?;
                Ok(json!({"name": kept.name, "line": kept.line()}))
            }
            SkillRequest::Download { url } => match self.0.fetch_file(url)? {
                Came::Kept(kept) => Ok(json!({"name": kept.name, "line": kept.line(), "bytes": kept.bytes})),
                Came::Coming(still) => Err(still),
            },
        }
    }

    fn site_page(&mut self, call: &SitePage) -> Result<Value, String> {
        self.0.page.site_page(call.clone()).map_err(String::from)
    }
}

const NO_FILES: &str = "this run has no folder of files";

impl Tab {
    /// A file of the chat as a skill hands it to its site: only one the run may upload to a page as well, and never one of the
    /// vault, whose leave is asked at the upload itself.
    fn lend_file(&self, name: &str, most: u64) -> Result<Value, String> {
        let files = self.files.as_ref().ok_or(NO_FILES)?;
        let named = name.trim();
        let named = named.strip_prefix(crate::work::UPLOADED).unwrap_or(named);
        let Some(file) = files.find(named) else {
            if self.vault.file_for(named).is_some() && !named.is_empty() {
                return Err(format!("{named:?} is a file of the person's vault, not one of this chat: attach it with an upload in a tab, where they are asked for it."));
            }
            let there: Vec<String> = files.files().into_iter().map(|file| file.name).collect();
            let there = if there.is_empty() { "This chat has no files yet: the files tool makes one, a download saves one.".into() } else { format!("The files: {}.", there.join(", ")) };
            return Err(format!("There is no one file {named:?} in this chat. {there}"));
        };
        if file.bytes > most {
            return Err(format!("{} is too large for this: {}, and {} is the most.", file.name, crate::work::size(file.bytes), crate::work::size(most)));
        }
        let bytes = std::fs::read(files.folder().join(&file.name)).map_err(|error| format!("{} could not be read: {error}", file.name))?;
        let shown = file.name.rsplit('/').next().unwrap_or(&file.name);
        Ok(json!({"name": shown, "media": file.media, "bytes": bytes.len(), "data": STANDARD.encode(bytes)}))
    }

    /// Whether the run's tab holds a login for `origin`, by the names of the cookies its storage
    /// would send there.
    pub(super) fn signed_in(&self, origin: &str) -> Result<(), String> {
        let listed = self.page.session_cookies(&format!("{origin}/"))?;
        if listed["cookies"]
            .as_array()
            .is_some_and(|cookies| !cookies.is_empty())
        {
            Ok(())
        } else {
            Err(format!(
                "The profile has no login for {origin}: it keeps no cookie of that site. A site may keep its login on another of its addresses: try one a skill names, the address of a page of the site the person has open, or one the site's own pages call, before you tell the person to sign in to it in Sid."
            ))
        }
    }

    /// Sends one request of a script through the platform's engine, and waits for the answer.
    pub(super) fn session_fetch(&self, call: &FetchCall) -> Result<FetchReply, String> {
        let request = SessionFetch {
            url: call.url.clone(),
            method: call.method.clone(),
            body: call.body.clone(),
            headers: call.headers.clone(),
        };
        let answer = self.page.session_fetch(request)?;
        let status = answer["status"]
            .as_u64()
            .and_then(|status| u16::try_from(status).ok())
            .ok_or("The browser gave no status for the request.")?;
        Ok(FetchReply {
            status,
            text: answer["text"].as_str().unwrap_or_default().to_owned(),
            cut: answer["cut"].as_bool().unwrap_or(false),
        })
    }
}
