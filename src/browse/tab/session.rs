//! The profile's login for a session script (`repl`). Each request of a script goes out through the platform's engine
//! with the storage of the run's tab, so no cookie value ever reaches the agent: it is told only whether a login
//! exists, by the names of the cookies. Moved from Sid's desktop browser (`browser/profile.rs`) as it was.

use super::Tab;
use crate::{
    browse::SessionFetch,
    repl::{FetchCall, FetchReply},
};

impl Tab {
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
