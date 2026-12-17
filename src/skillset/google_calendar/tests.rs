use serde_json::json;

use super::*;
use crate::skillset::testing::{FakeSite, call};

const LIST: &str = "https://accounts.google.com/ListAccounts";
const TWO: &str = r#"["gaia.l.a.r",[["gaia.l.a",1,"Ana","ana@example.com","",1,1,0,null,1,"111"],["gaia.l.a",1,"Work","ana@work.example","",1,1,0,null,1,"222"]]]"#;

/// An agenda as Calendar served it on 2026-12-17 (a public calendar's), with a timed event added in its shape.
const AGENDA: &str = r#"<div class="view-container-border"><div class="view-container">
<div class="date-section date-section-even date-section-0"><div class="date">Thu Dec 24, 2026</div>
<table class="events"><tr class="event"><td class="event-time"><div class="t2 tbg"></div><div class="t0 tbg"></div></td>
<td class="event-eventInfo"><div class="event-summary"><a class="event-link" href="event?eid=NjhvMzRk&amp;ctz=UTC" target="_blank"><span class="event-summary">Christmas Eve</span></a></div></td></tr></table></div> <div class="date-section date-section-odd date-section-1"><div class="date">Fri Dec 25, 2026</div>
<table class="events"><tr class="event"><td class="event-time">10:30am</td>
<td class="event-eventInfo"><div class="event-summary"><a class="event-link" href="event?eid=QWxsIGRheQ&amp;ctz=UTC" target="_blank"><span class="event-summary">Lunch &amp; gifts</span></a></div></td></tr></table></div></div></div>"#;

#[test]
fn an_agenda_gives_each_event_its_day_time_title_and_address() {
    let events = events_of(AGENDA);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], json!({"date": "2026-12-24", "day": "Thu Dec 24, 2026", "time": "", "allDay": true, "title": "Christmas Eve", "url": "https://calendar.google.com/calendar/event?eid=NjhvMzRk"}));
    assert_eq!(events[1]["time"], "10:30am");
    assert_eq!(events[1]["allDay"], false);
    assert_eq!(events[1]["title"], "Lunch & gifts");
}

#[test]
fn the_accounts_own_calendar_is_read_for_the_days_asked_in_the_zone_asked() {
    let mut site = FakeSite::new().on("POST", LIST, 200, TWO).get("https://calendar.google.com/calendar/htmlembed?src=ana%40work.example&mode=AGENDA&dates=20261224/20261226&ctz=Asia%2FSeoul&hl=en&authuser=1", 200, AGENDA);
    let read = call(&SKILL, "events", &[json!({"uid": 1, "from": "2026-12-24", "to": "2026-12-25", "timeZone": "Asia/Seoul"})], &mut site).unwrap();
    assert_eq!(read["calendar"], "ana@work.example");
    assert_eq!(read["events"].as_array().unwrap().len(), 2);
    assert_eq!(read["to"], "2026-12-25");
    let mut site = FakeSite::new().get("https://calendar.google.com/calendar/htmlembed?src=team%40group.calendar.google.com&", 200, AGENDA);
    let read = call(&SKILL, "events", &[json!({"calendar": "team@group.calendar.google.com", "from": "2026-12-24", "to": "2026-12-24"})], &mut site).unwrap();
    assert!(site.sent()[0].url.contains("dates=20261224/20261225"), "{}", site.sent()[0].url);
    assert_eq!(read["events"][0]["title"], "Christmas Eve");
}

#[test]
fn a_calendar_the_account_may_not_see_says_so_and_no_login_asks_for_the_sign_in() {
    let mut site = FakeSite::new().get("https://calendar.google.com/calendar/htmlembed?", 404, "Error 404 (Not Found)").on("POST", LIST, 200, TWO);
    let error = call(&SKILL, "events", &[json!({"calendar": "someone@example.com"})], &mut site).unwrap_err();
    assert!(error.contains("HTTP 404") && error.contains("another uid"), "{error}");
    let heard = |error: &str| crate::skillset::sign_in::heard(error).map(|skill| skill.name);
    let mut site = FakeSite::new().on("POST", LIST, 200, r#"["gaia.l.a.r",[]]"#);
    let error = call(&SKILL, "events", &[], &mut site).unwrap_err();
    assert_eq!(heard(&error), Some("google-calendar"), "{error}");
    let mut site = FakeSite::new();
    assert!(call(&SKILL, "events", &[json!({"from": "2026-12-24", "to": "2026-12-01", "calendar": "c"})], &mut site).unwrap_err().contains("ends"));
}

#[test]
fn a_new_event_is_calendars_own_editor_filled_in_for_the_person_to_save() {
    let mut site = FakeSite::new();
    let made = call(&SKILL, "createUrl", &[json!({"title": "Lunch with Ana", "start": "2026-12-24T12:30", "location": "Seoul", "uid": 1})], &mut site).unwrap();
    assert_eq!(made["url"], "https://calendar.google.com/calendar/u/1/r/eventedit?text=Lunch%20with%20Ana&dates=20261224T123000/20261224T133000&location=Seoul");
    let all_day = call(&SKILL, "createUrl", &[json!({"title": "Trip", "start": "2026-12-30", "end": "2027-01-02", "timeZone": "Asia/Seoul"})], &mut site).unwrap();
    assert_eq!(all_day["url"], "https://calendar.google.com/calendar/u/0/r/eventedit?text=Trip&dates=20261230/20270103&ctz=Asia%2FSeoul");
    assert!(call(&SKILL, "createUrl", &[json!({"title": "x", "start": "2026-12-30", "end": "2026-12-30T10:00"})], &mut site).is_err());
    assert!(call(&SKILL, "createUrl", &[json!({"title": "x", "start": "Friday"})], &mut site).is_err());
    assert!(site.sent().is_empty(), "nothing is sent: the person saves it");
}

#[test]
fn a_whole_hour_offset_is_a_zone_calendar_knows() {
    let zone = local_zone();
    assert!(zone == "UTC" || zone.starts_with("Etc/GMT"), "{zone}");
}
