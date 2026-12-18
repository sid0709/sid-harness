use serde_json::{Value, json};

use super::*;
use crate::browse::SessionFetch;
use crate::skillset::testing::FakeSite;

const GOOGLE: &str = "https://accounts.google.com/";
const LIST: &str = "https://accounts.google.com/ListAccounts";
/// Two accounts as Google lists them in JSON: a name, an address, a photo, the session holding (9) and an id (10).
const TWO_ACCOUNTS: &str = r#"["gaia.l.a.r",[["gaia.l.a",1,"You","you@example.com","",1,1,0,null,1,"1111"],["gaia.l.a",1,"Work","work@example.com","",1,1,0,null,1,"2222"]]]"#;

fn cookies(held: &[(&str, &str)]) -> CookieNames {
    let mut names = CookieNames::new();
    for (address, name) in held {
        names.entry((*address).to_string()).or_default().push((*name).to_string());
    }
    names
}

/// What a check finds with these cookies, the account calls answered by `site`.
fn found(cookies: CookieNames, site: &mut FakeSite) -> Found {
    let accounts = check::accounts(site, &cookies);
    Found { cookies, accounts }
}

fn every_skill_on() -> Vec<String> {
    crate::skillset::SKILLS.iter().map(|skill| skill.name.to_string()).collect()
}

fn section<'a>(page: &'a Snapshot, id: &str) -> &'a Section {
    page.sections.iter().find(|section| section.id == id).unwrap_or_else(|| panic!("no section {id}"))
}

fn app<'a>(page: &'a Snapshot, id: &str) -> &'a Row {
    page.sections.iter().flat_map(|section| &section.apps).find(|row| row.id == id).unwrap_or_else(|| panic!("no app {id}"))
}

#[test]
fn a_profile_signed_in_to_google_shows_every_google_app_connected_with_its_accounts() {
    let mut site = FakeSite::new().on("POST", LIST, 200, TWO_ACCOUNTS);
    let found = found(cookies(&[(GOOGLE, "NID"), (GOOGLE, "SAPISID")]), &mut site);
    let page = snapshot(&every_skill_on(), Some(&found), &[]);
    let google = section(&page, "google");
    assert_eq!(google.accounts, ["you@example.com", "work@example.com"]);
    assert_eq!(google.sign_in_with.as_deref(), Some("google-accounts"));
    let names: Vec<&str> = google.apps.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(
        names,
        ["Gmail", "Google Calendar", "Google Contacts", "Google Docs", "Google Drive", "Google Sheets", "Google Slides", "YouTube"],
        "in the order of their names"
    );
    for id in ["gmail", "google-calendar", "google-docs", "google-drive", "google-sheets", "google-slides", "google-people"] {
        assert_eq!(app(&page, id).state, State::Connected { accounts: vec!["you@example.com".into(), "work@example.com".into()] }, "{id}");
    }
    // YouTube keeps cookies of its own, and the profile holds none of them.
    assert!(matches!(app(&page, "youtube").state, State::SignedOut { .. }));
    assert_eq!(page.connected, 7);
}

#[test]
fn before_the_first_check_every_app_is_checking() {
    let page = snapshot(&every_skill_on(), None, &[]);
    let skills = page.sections.iter().flat_map(|section| &section.apps).filter(|row| row.kind == "skill");
    assert!(skills.into_iter().all(|row| row.state == State::Checking));
    assert_eq!(page.connected, 0);
}

#[test]
fn no_login_shows_each_app_signed_out_with_its_own_sign_in_and_asks_no_site() {
    let mut site = FakeSite::new();
    let found = found(cookies(&[(GOOGLE, "NID")]), &mut site);
    assert!(found.accounts.is_empty() && site.sent().is_empty(), "no account call without a login");
    let page = snapshot(&every_skill_on(), Some(&found), &[]);
    assert_eq!(page.connected, 0);
    for row in page.sections.iter().flat_map(|section| &section.apps).filter(|row| row.kind == "skill") {
        let skill = crate::skillset::by_name(&row.id).unwrap();
        assert_eq!(row.state, State::SignedOut { sign_in: skill.sign_in.to_string() }, "{}", row.id);
    }
    assert!(section(&page, "google").accounts.is_empty());
    assert_eq!(section(&page, "google").sign_in_with.as_deref(), Some("google-accounts"), "one sign-in for every Google app");
    assert_eq!(section(&page, "signed-in").sign_in_with, None, "each site signs in on its own");
}

#[test]
fn a_skill_turned_off_shows_its_switch_off() {
    let on: Vec<String> = every_skill_on().into_iter().filter(|name| name != "gmail").collect();
    let page = snapshot(&on, Some(&Found::default()), &[]);
    assert!(!app(&page, "gmail").agent);
    assert!(app(&page, "google-docs").agent);
}

#[test]
fn the_sites_signed_in_by_their_own_cookies_show_connected_unnamed() {
    let found = found(cookies(&[("https://app.slack.com/", "d"), ("https://x.com/", "guest_id")]), &mut FakeSite::new());
    let page = snapshot(&every_skill_on(), Some(&found), &[]);
    let names: Vec<&str> = section(&page, "signed-in").apps.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(names, ["Notion", "Slack", "X"]);
    assert_eq!(app(&page, "slack").state, State::Connected { accounts: Vec::new() });
    assert!(matches!(app(&page, "x-twitter").state, State::SignedOut { .. }), "a cookie of a visitor is no login");
    assert!(page.sections.iter().flat_map(|section| &section.apps).all(|row| row.id != "image-search"), "a skill that needs no sign-in is no app");
}

#[test]
fn notion_names_its_workspaces_from_the_address_that_holds_the_login() {
    let spaces = json!({
        "u1": {"space": {"s1": {"value": {"value": {"name": "Team space"}, "role": "editor"}}, "s2": {"value": {"name": "Notes"}}}},
        "u2": {"space": {"s3": {"value": {"name": "Team space"}}}},
    });
    let mut site = FakeSite::new()
        .on("POST", "https://app.notion.com/api/v3/getSpaces", 401, "{}")
        .on("POST", "https://www.notion.so/api/v3/getSpaces", 200, &spaces.to_string());
    let found = found(cookies(&[("https://www.notion.so/", "token_v2")]), &mut site);
    let page = snapshot(&every_skill_on(), Some(&found), &[]);
    assert_eq!(app(&page, "notion").state, State::Connected { accounts: vec!["Team space".into(), "Notes".into()] });
    assert_eq!(site.sent().len(), 2);
}

#[test]
fn a_login_the_site_refuses_is_signed_out_and_a_failed_call_leaves_the_cookies_word() {
    let mut site = FakeSite::new()
        .on("POST", "https://app.notion.com/api/v3/getSpaces", 401, "{}")
        .on("POST", "https://www.notion.so/api/v3/getSpaces", 403, "{}")
        .on("POST", LIST, 500, "");
    let found = found(cookies(&[("https://app.notion.com/", "token_v2"), (GOOGLE, "SID")]), &mut site);
    let page = snapshot(&every_skill_on(), Some(&found), &[]);
    assert!(matches!(app(&page, "notion").state, State::SignedOut { .. }), "neither address knows the login");
    assert_eq!(app(&page, "gmail").state, State::Connected { accounts: Vec::new() }, "Google did not answer: the cookies stand");
}

#[test]
fn google_signed_out_of_every_account_is_signed_out_whatever_cookies_are_left() {
    let mut site = FakeSite::new().on("POST", LIST, 200, r#"["gaia.l.a.r",[]]"#);
    let found = found(cookies(&[(GOOGLE, "SID")]), &mut site);
    let page = snapshot(&every_skill_on(), Some(&found), &[]);
    assert!(matches!(app(&page, "gmail").state, State::SignedOut { .. }));
    assert_eq!(page.connected, 0);
}

#[test]
fn apps_that_share_a_login_share_one_call_and_each_address_is_asked_once() {
    let mut site = FakeSite::new().on("POST", LIST, 200, TWO_ACCOUNTS);
    let found = found(cookies(&[(GOOGLE, "SAPISID")]), &mut site);
    assert_eq!(found.accounts.len(), 1);
    assert_eq!(site.sent().iter().filter(|call| call.url.starts_with(LIST)).count(), 1);
    let mut addresses = addresses();
    let all = addresses.len();
    addresses.dedup();
    assert_eq!(addresses.len(), all, "each address once");
    assert!(addresses.contains(&GOOGLE));
}

/// A platform made of answers: the cookies' names it holds by address, and the requests it answers.
struct FakePort {
    held: CookieNames,
    asked: Vec<String>,
    sent: Vec<SessionFetch>,
}

impl Port for FakePort {
    fn session_cookies(&mut self, address: &str) -> Result<Value, String> {
        self.asked.push(address.to_string());
        let names = self.held.get(address).cloned().unwrap_or_default();
        Ok(json!({"cookies": names.iter().map(|name| json!({"name": name, "domain": ".example"})).collect::<Vec<_>>()}))
    }

    fn session_fetch(&mut self, request: SessionFetch) -> Result<Value, String> {
        let answer = if request.url.starts_with(LIST) { json!({"status": 200, "text": TWO_ACCOUNTS}) } else { json!({"status": 404, "text": ""}) };
        self.sent.push(request);
        Ok(answer)
    }
}

#[test]
fn a_check_asks_the_platform_for_every_address_then_makes_the_account_calls() {
    let mut port = FakePort { held: cookies(&[(GOOGLE, "SAPISID")]), asked: Vec::new(), sent: Vec::new() };
    let found = check(&mut port);
    assert_eq!(port.asked, addresses());
    assert_eq!(port.sent.len(), 1, "one call for Google's apps, none for the sites with no login");
    assert_eq!(port.sent[0].method, "POST");
    assert_eq!(found.cookies[GOOGLE], ["SAPISID"]);
    assert_eq!(found.accounts["google-accounts"], Ok(vec!["you@example.com".to_string(), "work@example.com".to_string()]));
    let page = snapshot(&every_skill_on(), Some(&found), &[]);
    assert_eq!(section(&page, "google").accounts.len(), 2);
}

#[test]
fn sign_in_opens_the_apps_own_address_and_waits_for_the_tab_to_move_on() {
    let gmail = crate::skillset::by_name("gmail").unwrap();
    let Effect::SignIn { address, away_from } = intend(&Intent::SignIn { app: "gmail".into() }).unwrap() else { panic!("a sign-in") };
    assert_eq!(address, gmail.sign_in);
    assert!(!away_from.contains('?') && address.starts_with(&away_from));
    assert!(intend(&Intent::SignIn { app: "image-search".into() }).is_err(), "a skill with no sign-in");
    assert!(intend(&Intent::SignIn { app: "nothing".into() }).is_err());
}

#[test]
fn the_agents_switch_turns_an_apps_skill_on_or_off_and_nothing_else() {
    assert_eq!(intend(&Intent::Agent { app: "slack".into(), on: false }), Ok(Effect::SetSkill { skill: "slack".into(), on: false }));
    assert_eq!(intend(&Intent::Agent { app: "gmail".into(), on: true }), Ok(Effect::SetSkill { skill: "gmail".into(), on: true }));
    assert!(intend(&Intent::Agent { app: "captcha".into(), on: false }).is_err(), "not an app");
}

#[test]
fn the_page_and_the_intents_cross_to_the_views_in_their_shape() {
    let found = Found { cookies: cookies(&[(GOOGLE, "SAPISID")]), accounts: Accounts::new() };
    let text = serde_json::to_value(snapshot(&every_skill_on(), Some(&found), &[])).unwrap();
    assert_eq!(text["sections"][0]["signInWith"], "google-accounts");
    assert_eq!(text["sections"][0]["apps"][0]["state"]["kind"], "connected");
    assert_eq!(text["sections"][1]["apps"][0]["state"]["kind"], "signedOut");
    assert!(text["sections"][1]["apps"][0]["state"]["signIn"].is_string());
    assert_eq!(serde_json::to_value(snapshot(&[], None, &[])).unwrap()["sections"][0]["apps"][0]["state"], json!({"kind": "checking"}));
    let intent: Intent = serde_json::from_value(json!({"kind": "agent", "app": "gmail", "on": false})).unwrap();
    assert_eq!(intent, Intent::Agent { app: "gmail".into(), on: false });
    assert_eq!(serde_json::to_value(Effect::SignIn { address: "a".into(), away_from: "b".into() }).unwrap(), json!({"kind": "signIn", "address": "a", "awayFrom": "b"}));
    assert_eq!(serde_json::to_value(Effect::SetSkill { skill: "gmail".into(), on: true }).unwrap(), json!({"kind": "setSkill", "skill": "gmail", "on": true}));
}

#[test]
fn the_catalog_holds_checked_servers_of_apps_no_skill_reaches() {
    let apps = catalog::catalog();
    assert!(apps.len() >= 10, "the catalog was not read");
    let mut ids: Vec<&str> = apps.iter().map(|app| app.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), apps.len(), "an id twice");
    for app in apps {
        assert!(app.server.starts_with("https://") && !app.checked.is_empty(), "{}", app.id);
        assert!(["work", "chat", "developer", "design"].contains(&app.category.as_str()), "{}", app.id);
        let host = url::Url::parse(&app.server).unwrap().host_str().unwrap().to_owned();
        for skill in crate::skillset::SKILLS {
            assert!(skill.app.as_ref().is_none_or(|own| own.title != app.title), "{} is a skill's app", app.id);
            assert!(!skill.sites.iter().any(|site| site.ends_with(&host)), "{} is reached by the {} skill", app.id, skill.name);
        }
    }
    assert_eq!(catalog::for_address("https://mcp.linear.app/mcp/").map(|app| app.id.as_str()), Some("linear"));
    assert!(catalog::for_address("https://mcp.linear.app/other").is_none());
}

#[test]
fn a_catalog_app_is_connected_when_the_platform_keeps_a_server_at_its_address() {
    let servers = [
        Server { record: "rec-linear".into(), address: Some("https://mcp.linear.app/mcp/".into()), enabled: false },
        Server { record: "rec-own".into(), address: Some("https://tools.example/mcp".into()), enabled: true },
        Server { record: "rec-program".into(), address: None, enabled: true },
    ];
    let page = snapshot(&every_skill_on(), Some(&Found::default()), &servers);
    let apps = section(&page, "apps");
    assert_eq!(apps.apps.len(), catalog::catalog().len());
    let linear = app(&page, "linear");
    assert_eq!(linear.kind, "server");
    assert_eq!(linear.record.as_deref(), Some("rec-linear"));
    assert_eq!(linear.state, State::Connected { accounts: Vec::new() });
    assert!(!linear.agent, "the server is turned off");
    let sentry = app(&page, "sentry");
    assert_eq!((sentry.state.clone(), sentry.record.clone()), (State::NotConnected, None));
    assert_eq!(page.connected, 1);
}

#[test]
fn connecting_a_catalog_app_adds_its_server_and_a_server_is_turned_off_or_taken_away_by_its_record() {
    let Effect::Connect { title, server, client } = intend(&Intent::Connect { app: "linear".into() }).unwrap() else { panic!("a connection") };
    assert_eq!((title.as_str(), server.as_str(), client), ("Linear", "https://mcp.linear.app/mcp", None));
    assert!(intend(&Intent::Connect { app: "notion".into() }).is_err(), "Notion is a skill's");
    assert_eq!(intend(&Intent::Server { record: "rec-1".into(), on: false }), Ok(Effect::SetServer { record: "rec-1".into(), on: false }));
    assert_eq!(intend(&Intent::Remove { record: "rec-1".into() }), Ok(Effect::RemoveServer { record: "rec-1".into() }));
    assert!(intend(&Intent::Remove { record: "../x".into() }).is_err());
    assert!(intend(&Intent::Server { record: String::new(), on: true }).is_err());
}

/// A platform signed in to Google whose calendar's agenda holds two days of events.
struct CalendarPort {
    listed: &'static str,
    sent: Vec<String>,
}

impl Port for CalendarPort {
    fn session_cookies(&mut self, _address: &str) -> Result<Value, String> {
        Ok(json!({"cookies": []}))
    }

    fn session_fetch(&mut self, request: SessionFetch) -> Result<Value, String> {
        self.sent.push(request.url.clone());
        let page = r#"<div class="view-container"><div class="date-section"><div class="date">Fri Dec 25, 2026</div><table class="events"><tr class="event"><td class="event-time">10:30am</td><td><span class="event-summary">Brunch</span></td></tr></table></div><div class="date-section"><div class="date">Thu Dec 24, 2026</div><table class="events"><tr class="event"><td class="event-time"></td><td><a class="event-link" href="event?eid=Eve&amp;ctz=UTC"><span class="event-summary">Christmas Eve</span></a></td></tr></table></div></div>"#;
        Ok(if request.url.starts_with(LIST) {
            json!({"status": 200, "text": self.listed})
        } else if request.url.contains("/calendar/htmlembed?") {
            json!({"status": 200, "text": page})
        } else {
            json!({"status": 404, "text": ""})
        })
    }
}

#[test]
fn the_today_rail_reads_each_accounts_calendar_through_the_skill_by_when_its_events_start() {
    let mut port = CalendarPort { listed: TWO_ACCOUNTS, sent: Vec::new() };
    let read = agenda(&mut port, &every_skill_on(), time::UtcOffset::UTC).unwrap();
    assert!(read.connected);
    assert_eq!(read.events.len(), 4, "two events of each of two accounts");
    assert_eq!(read.events[0].title, "Christmas Eve");
    assert!(read.events[0].all_day && read.events[0].id.ends_with(":Eve"));
    assert_eq!(read.events.last().unwrap().title, "Brunch");
    let asked: Vec<&String> = port.sent.iter().filter(|url| url.contains("htmlembed")).collect();
    assert!(asked[0].contains("src=you%40example.com") && asked[0].contains("authuser=0"), "{}", asked[0]);
    assert!(asked[1].contains("src=work%40example.com") && asked[1].contains("authuser=1"), "{}", asked[1]);
}

#[test]
fn the_rail_reads_no_calendar_when_its_skill_is_off_or_no_one_is_signed_in() {
    let mut port = CalendarPort { listed: TWO_ACCOUNTS, sent: Vec::new() };
    let off: Vec<String> = every_skill_on().into_iter().filter(|name| name != "google-calendar").collect();
    assert_eq!(agenda(&mut port, &off, time::UtcOffset::UTC).unwrap(), Calendars::default());
    assert!(port.sent.is_empty(), "nothing is asked of a calendar the person turned off");
    let mut port = CalendarPort { listed: r#"["gaia.l.a.r",[]]"#, sent: Vec::new() };
    assert!(!agenda(&mut port, &every_skill_on(), time::UtcOffset::UTC).unwrap().connected);
}
