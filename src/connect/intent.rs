//! What the person's buttons on the page do: sign in to an app's site in a tab, or let the agent use an app or not.

use serde::{Deserialize, Serialize};

use crate::skillset::{self, app};

/// What the view sends when the person presses a button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Intent {
    /// Sign in to the site of an app, or of a section ([`super::Section::sign_in_with`]).
    SignIn { app: String },
    /// Let Sid's agent use an app, or not.
    Agent { app: String, on: bool },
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
    }
}
