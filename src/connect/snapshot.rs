//! The page drawn from what a check found and what the platform keeps: for each app, whether Sid is
//! connected to it and for whom, and whether the agent may use it.

use super::check::holds_login;
use super::{Found, Row, Section, Server, Snapshot, State, catalog};
use crate::skillset::{Group, SiteSkill, app};

/// The page: Google's apps first, then the other sites, then the apps of the catalog, each part but
/// the catalog's in the order of its apps' names. `on` is the skills that are on; `found` what the
/// last check found, none before the first is done; `servers` the servers the platform keeps.
pub fn snapshot(on: &[String], found: Option<&Found>, servers: &[Server]) -> Snapshot {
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
    let apps: Vec<Row> = catalog::catalog().iter().map(|app| catalog_row(app, servers)).collect();
    sections.push(Section { id: "apps".to_string(), title: "Apps".to_string(), accounts: Vec::new(), sign_in_with: None, apps });
    let connected = sections.iter().flat_map(|section| &section.apps).filter(|row| matches!(row.state, State::Connected { .. })).count();
    Snapshot { connected, sections }
}

/// One app of the browser's sign-ins.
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
        kind: "skill".to_string(),
        record: None,
        title: app.title.to_string(),
        summary: app.summary.to_string(),
        category: app.category.id().to_string(),
        icon: app.icon.to_string(),
        state,
        agent: on.iter().any(|name| name == skill.name),
    }
}

/// One app of the catalog: connected when the platform keeps a server at its address.
fn catalog_row(app: &catalog::CatalogApp, servers: &[Server]) -> Row {
    let kept = servers
        .iter()
        .find(|server| server.address.as_deref().and_then(catalog::for_address).is_some_and(|found| found.id == app.id));
    Row {
        id: app.id.clone(),
        kind: "server".to_string(),
        record: kept.map(|server| server.record.clone()),
        title: app.title.clone(),
        summary: app.summary.clone(),
        category: app.category.clone(),
        icon: app.icon.clone(),
        state: if kept.is_some() { State::Connected { accounts: Vec::new() } } else { State::NotConnected },
        agent: kept.is_some_and(|server| server.enabled),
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
