//! The page drawn from what a check found: for each app, whether Sid holds a login and for whom, and whether the agent
//! may use it.

use super::check::holds_login;
use super::{Found, Row, Section, Snapshot, State};
use crate::skillset::{Group, SiteSkill, app};

/// The page: Google's apps first, then the other sites, each part in the order of its apps' names. `on` is the skills
/// that are on; `found` what the last check found, none before the first is done.
pub fn snapshot(on: &[String], found: Option<&Found>) -> Snapshot {
    let mut sections = Vec::new();
    for (group, id, title) in [(Group::Google, "google", "Google"), (Group::SignedIn, "signed-in", "Signed in with Sid")] {
        let mut apps: Vec<Row> = app::apps().filter(|(_, app)| app.group == group).map(|(skill, _)| row(skill, on, found)).collect();
        if apps.is_empty() {
            continue;
        }
        apps.sort_by_key(|row| row.title.to_lowercase());
        let (accounts, sign_in_with) = match group {
            Group::Google => (shared_accounts(&apps), shared_sign_in(group)),
            Group::SignedIn => (Vec::new(), None),
        };
        sections.push(Section { id: id.to_string(), title: title.to_string(), accounts, sign_in_with, apps });
    }
    let connected = sections.iter().flat_map(|section| &section.apps).filter(|row| matches!(row.state, State::Connected { .. })).count();
    Snapshot { connected, sections }
}

/// One app's row.
fn row(skill: &'static SiteSkill, on: &[String], found: Option<&Found>) -> Row {
    let app = skill.app.as_ref().expect("an app");
    let state = match found {
        None => State::Checking,
        Some(found) => {
            let signed_out = State::SignedOut { sign_in: skill.sign_in.to_string() };
            if !holds_login(app, &found.cookies) {
                signed_out
            } else {
                match app.account.and_then(|account| found.accounts.get(account.skill.name)) {
                    // The site says no one is signed in, whatever cookies are left.
                    Some(Ok(names)) if names.is_empty() => signed_out,
                    Some(Ok(names)) => State::Connected { accounts: names.clone() },
                    // No call for it, or the call failed: the cookies say there is a login, and no one is named.
                    Some(Err(_)) | None => State::Connected { accounts: Vec::new() },
                }
            }
        }
    };
    Row {
        id: skill.name.to_string(),
        title: app.title.to_string(),
        summary: app.summary.to_string(),
        category: app.category.id().to_string(),
        icon: app.icon.to_string(),
        state,
        agent: on.iter().any(|name| name == skill.name),
    }
}

/// The accounts the apps of a section share: the first app's that names any.
fn shared_accounts(apps: &[Row]) -> Vec<String> {
    apps.iter()
        .find_map(|row| match &row.state {
            State::Connected { accounts } if !accounts.is_empty() => Some(accounts.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The skill whose sign-in signs in to every app of the group: the one their shared account call belongs to.
fn shared_sign_in(group: Group) -> Option<String> {
    app::apps()
        .filter(|(_, app)| app.group == group)
        .find_map(|(_, app)| app.account)
        .filter(|account| !account.skill.sign_in.is_empty())
        .map(|account| account.skill.name.to_string())
}
