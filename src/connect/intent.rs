//! What the person's buttons on the page do: sign in to an app's site in a tab, connect a catalog
//! app through its server, let the agent use an app or not, or take a server away.

use serde::{Deserialize, Serialize};

use super::catalog;
use crate::skillset::{self, app};

/// What the view sends when the person presses a button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Intent {
    /// Sign in to the site of an app, or of a section ([`super::Section::sign_in_with`]).
    SignIn { app: String },
    /// Let Sid's agent use an app of the browser's sign-ins, or not.
    Agent { app: String, on: bool },
    /// Connect an app of the catalog through its server.
    Connect { app: String },
    /// Let runs use a server the platform keeps, or not.
    Server { record: String, on: bool },
    /// Take a server away, and its sign-in with it.
    Remove { record: String },
}

/// What the platform does next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Effect {
    /// Opens `address` in a new tab, in front, and checks again once the tab's address no longer starts with
    /// `away_from` (the person signed in and the site moved on), or once the tab closes.
    SignIn {
        address: String,
        #[serde(rename = "awayFrom")]
        away_from: String,
    },
    /// Turns the skill on or off where the platform keeps the person's choice of skills, and draws the page again.
    SetSkill { skill: String, on: bool },
    /// Adds the server at `server` under `title`, signing in to it the way it asks (MCP's authorization); `client` is
    /// a client registered for Sid by hand, for a server that registers none by itself.
    Connect { title: String, server: String, client: Option<String> },
    /// Lets runs use the server, or not.
    SetServer { record: String, on: bool },
    /// Takes the server away, revoking its sign-in where it can.
    RemoveServer { record: String },
}

/// What follows an intent.
pub fn intend(intent: &Intent) -> Result<Effect, String> {
    match intent {
        Intent::SignIn { app } => {
            let skill = skillset::by_name(app).filter(|skill| !skill.sign_in.is_empty()).ok_or_else(|| format!("{app} has no sign-in"))?;
            let away_from = skill.sign_in.split(['?', '#']).next().unwrap_or(skill.sign_in).to_string();
            Ok(Effect::SignIn { address: skill.sign_in.to_string(), away_from })
        }
        Intent::Agent { app, on } => {
            if !app::apps().any(|(skill, _)| skill.name == app) {
                return Err(format!("{app} is not an app of the page"));
            }
            Ok(Effect::SetSkill { skill: app.clone(), on: *on })
        }
        Intent::Connect { app } => {
            let app = catalog::by_id(app).ok_or_else(|| format!("{app} is not an app of the catalog"))?;
            Ok(Effect::Connect { title: app.title.clone(), server: app.server.clone(), client: app.client.clone() })
        }
        Intent::Server { record, on } => Ok(Effect::SetServer { record: record_of(record)?, on: *on }),
        Intent::Remove { record } => Ok(Effect::RemoveServer { record: record_of(record)? }),
    }
}

/// A record's id as the view sent it: some text, which the platform checks against what it keeps.
fn record_of(record: &str) -> Result<String, String> {
    let record = record.trim();
    if record.is_empty() || record.len() > 64 || !record.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("no such server".into());
    }
    Ok(record.to_string())
}
