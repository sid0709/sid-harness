//! A check of the person's sign-ins: the names of the cookies the profile holds for each app's addresses, then the
//! account calls of the apps it holds a login for, each call once, with no page and nothing changed.

use serde_json::Value;

use super::{Accounts, CookieNames, Found, addresses};
use crate::browse::{SessionFetch, SitePage};
use crate::repl::{FetchCall, FetchReply, SessionPort};
use crate::skillset::{App, Ctx, app};

/// What the platform answers for a check, with the profile's own storage and no page.
pub trait Port {
    /// The names and domains (never the values) of the cookies the profile would send to `address`, as
    /// `browse::Page::session_cookies` answers: `{"cookies": [{"name", "domain"}]}`.
    fn session_cookies(&mut self, address: &str) -> Result<Value, String>;
    /// One request with the profile's cookies and no page, as `browse::Page::session_fetch` answers:
    /// `{"status", "text", "cut"}`.
    fn session_fetch(&mut self, request: SessionFetch) -> Result<Value, String>;
}

/// Asks the platform what the page needs: every address's cookies' names, then the account calls.
pub fn check(port: &mut dyn Port) -> Found {
    let mut cookies = CookieNames::new();
    for address in addresses() {
        let names = port.session_cookies(address).map(|answer| names_of(&answer)).unwrap_or_default();
        cookies.insert(address.to_string(), names);
    }
    let accounts = accounts(&mut Fetching(port), &cookies);
    Found { cookies, accounts }
}

/// The cookies' names of an answer.
fn names_of(answer: &Value) -> Vec<String> {
    answer["cookies"].as_array().into_iter().flatten().filter_map(|cookie| cookie["name"].as_str().map(str::to_owned)).collect()
}

/// Whether the profile holds one of the cookies that show a login for the app.
pub(super) fn holds_login(app: &App, cookies: &CookieNames) -> bool {
    app.signed_in.iter().any(|(address, name)| cookies.get(*address).is_some_and(|names| names.iter().any(|held| held == name)))
}

/// Makes the account calls of the apps the profile holds a login for, each call once, read only.
pub(super) fn accounts(port: &mut dyn SessionPort, cookies: &CookieNames) -> Accounts {
    let mut named = Accounts::new();
    for (_, app) in app::apps().filter(|(_, app)| holds_login(app, cookies)) {
        let Some(account) = app.account else { continue };
        if named.contains_key(account.skill.name) {
            continue;
        }
        let mut ctx = Ctx::new(port, account.skill, false, true);
        named.insert(account.skill.name.to_string(), (account.run)(&mut ctx));
    }
    named
}

/// The platform's requests as a skill's function sends them: with no page of a site.
pub(super) struct Fetching<'a>(pub(super) &'a mut dyn Port);

impl SessionPort for Fetching<'_> {
    fn fetch(&mut self, call: &FetchCall) -> Result<FetchReply, String> {
        let request = SessionFetch { url: call.url.clone(), method: call.method.clone(), body: call.body.clone(), headers: call.headers.clone() };
        let answer = self.0.session_fetch(request)?;
        let status = answer["status"].as_u64().and_then(|status| u16::try_from(status).ok()).ok_or("The browser gave no status for the request.")?;
        Ok(FetchReply { status, text: answer["text"].as_str().unwrap_or_default().to_owned(), cut: answer["cut"].as_bool().unwrap_or(false) })
    }

    fn site_page(&mut self, _call: &SitePage) -> Result<Value, String> {
        Err("The page of Connected Apps opens no site out of sight.".into())
    }
}
