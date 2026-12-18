//! Settings > Connected Apps (`docs/connected-apps.md` in the app): every app Sid's agent can use, whether Sid is
//! connected to it and for whom, and what the person's buttons do. An app here is a built-in skill that works with the
//! browser's own sign-in (`skillset::App`); Google's apps are listed together, since one Google sign-in connects them all.
//!
//! The platform answers two things through [`Port`], and decides nothing: the names of the cookies the profile holds for
//! an address (never a value), and requests with the profile's cookies and no page, which the account calls send.
//! [`check`] asks it; the view draws the [`Snapshot`] and sends an [`Intent`]; [`intend`] says what follows.
//!
//! The other apps are connected through their own MCP servers, from a catalog (`catalog.json`); the
//! platform keeps the servers and their sign-ins, and tells the page which it keeps ([`Server`]).

mod agenda;
pub mod catalog;
mod check;
mod intent;
mod snapshot;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub use agenda::{Calendars, agenda};
pub use check::{Port, check};
pub use intent::{Effect, Intent, intend};
pub use snapshot::snapshot;

/// The names of the cookies the profile holds, by the address they were asked for ([`addresses`]).
pub type CookieNames = HashMap<String, Vec<String>>;

/// What each account call named, by the skill that makes it; an error when the call failed.
pub type Accounts = HashMap<String, Result<Vec<String>, String>>;

/// What a check found: the cookies' names, and what the account calls named.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub cookies: CookieNames,
    pub accounts: Accounts,
}

/// The page, as the view draws it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// How many apps Sid is connected to.
    pub connected: usize,
    pub sections: Vec<Section>,
}

/// A server the platform keeps (MCP), as the page needs to know it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Server {
    /// The platform's own id for it, which the view's intents carry.
    pub record: String,
    /// Its address, when it is reached over HTTP.
    pub address: Option<String>,
    /// Whether runs may use it.
    pub enabled: bool,
}

/// A part of the page: Google's apps, the other sites the browser signs in to, or the apps of the
/// catalog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    /// `google`, `signed-in` or `apps`.
    pub id: String,
    pub title: String,
    /// Who is signed in, for a section whose apps share one login: Google's accounts.
    pub accounts: Vec<String>,
    /// The app whose sign-in signs in to every app of the section at once ([`Intent::SignIn`]): none when each app has
    /// its own.
    pub sign_in_with: Option<String>,
    pub apps: Vec<Row>,
}

/// One app of the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// The skill's name, or the catalog app's id, which the view's intents carry.
    pub id: String,
    /// `skill` for an app the browser's sign-in connects, `server` for one of the catalog.
    pub kind: String,
    /// The platform's id of the server that connects a catalog app, when it keeps one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    pub title: String,
    pub summary: String,
    /// What the page's chips sort it by: `google`, `chat`, `work`, `developer` or `design`.
    pub category: String,
    /// The page whose favicon is its icon.
    pub icon: String,
    pub state: State,
    /// Whether Sid's agent may use it: the skill is on.
    pub agent: bool,
}

/// Whether Sid holds a login for an app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum State {
    /// Nothing was found yet: the first check is under way.
    Checking,
    /// It does, for these accounts when a call could name them.
    Connected { accounts: Vec<String> },
    /// It does not: the person signs in at `sign_in`.
    SignedOut {
        #[serde(rename = "signIn")]
        sign_in: String,
    },
    /// A catalog app no server of the platform's connects: the person connects it.
    NotConnected,
}

/// The addresses whose cookies' names the page needs, each once.
pub fn addresses() -> Vec<&'static str> {
    let mut addresses: Vec<&'static str> = Vec::new();
    for (_, app) in crate::skillset::app::apps() {
        for (address, _) in app.signed_in {
            if !addresses.contains(address) {
                addresses.push(address);
            }
        }
    }
    addresses
}
