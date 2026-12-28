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

/// What Calendar's service gives of a week: an event in the zone asked for, one of whole days, one of the day after, a cancelled one.
#[test]
fn the_events_of_the_days_come_from_calendars_service_with_all_they_have() {
    let items = json!([
        {"id": "a1", "status": "confirmed", "summary": "Dentist", "location": "Main St 1", "description": "Bring <b>the card</b>", "hangoutLink": "https://meet.google.com/abc", "htmlLink": "https://www.google.com/calendar/event?eid=YTEgYW5hQG0&ctz=UTC",
         "start": {"dateTime": "2026-12-24T09:05:00+09:00"}, "end": {"dateTime": "2026-12-24T10:00:00+09:00"}, "attendees": [{"email": "bo@example.com", "displayName": "Bo", "responseStatus": "declined"}], "recurringEventId": "a"},
        {"id": "a2", "status": "confirmed", "start": {"date": "2026-12-24"}, "end": {"date": "2026-12-26"}},
        {"id": "a3", "status": "confirmed", "summary": "Later", "start": {"dateTime": "2026-12-26T00:30:00+09:00"}, "end": {"dateTime": "2026-12-26T01:00:00+09:00"}},
        {"id": "a4", "status": "cancelled", "start": {"date": "2026-12-24"}, "end": {"date": "2026-12-25"}},
    ]);
    let mut site = FakeSite::new().page("https://calendar.google.com", move |call| {
        let url = call.argument["url"].as_str().unwrap();
        assert!(url.starts_with("https://clients6.google.com/calendar/v3/calendars/primary/events?singleEvents=true&orderBy=startTime&maxResults=250&timeMin=2026-12-23T00:00:00Z&timeMax=2026-12-27T00:00:00Z&timeZone=Asia%2FSeoul&q=card&key="), "{url}");
        Ok(json!({"status": 200, "text": json!({"summary": "ana@example.com", "timeZone": "Asia/Seoul", "items": items}).to_string()}))
    });
    let read = call(&SKILL, "events", &[json!({"from": "2026-12-24", "to": "2026-12-25", "timeZone": "Asia/Seoul", "query": "card"})], &mut site).unwrap();
    assert_eq!((&read["calendar"], &read["timeZone"], read["events"].as_array().unwrap().len()), (&json!("ana@example.com"), &json!("Asia/Seoul"), 2));
    assert_eq!(read["events"][0], json!({"id": "a1", "title": "Dentist", "date": "2026-12-24", "day": "Thu Dec 24, 2026", "time": "9:05am", "allDay": false, "start": "2026-12-24T09:05", "end": "2026-12-24T10:00", "url": "https://calendar.google.com/calendar/event?eid=YTEgYW5hQG0",
        "location": "Main St 1", "details": "Bring the card", "meet": "https://meet.google.com/abc", "guests": [{"email": "bo@example.com", "name": "Bo", "answer": "no"}], "seriesId": "a"}));
    assert_eq!((&read["events"][1]["title"], &read["events"][1]["end"], &read["events"][1]["allDay"]), (&json!("(No title)"), &json!("2026-12-25"), &json!(true)), "the last day is the last one it takes");
    assert!(site.sent().is_empty(), "nothing else is asked for");
}

/// With the service not to be asked, the agenda gives the days; a search in it could not be told from a list, and says what went wrong.
#[test]
fn the_agenda_is_read_when_calendars_service_cannot_be_asked() {
    let agenda = || FakeSite::new().get("https://calendar.google.com/calendar/htmlembed?src=c&", 200, AGENDA).page("https://calendar.google.com", |_| Ok(json!({"status": 500, "text": "Backend Error"})));
    let read = call(&SKILL, "events", &[json!({"calendar": "c", "from": "2026-12-24", "to": "2026-12-25"})], &mut agenda()).unwrap();
    assert_eq!(read["events"][1]["title"], "Lunch & gifts");
    let error = call(&SKILL, "events", &[json!({"calendar": "c", "query": "gifts"})], &mut agenda()).unwrap_err();
    assert!(error.contains("HTTP 500") && error.contains("Backend Error"), "{error}");
    let mut site = FakeSite::new().page("https://calendar.google.com", |_| Ok(json!({"status": 200, "text": json!({"items": [{"id": "c1", "summary": "Mine", "summaryOverride": "Work", "timeZone": "UTC", "accessRole": "owner", "primary": true}, {"id": "c2", "summary": "Holidays", "accessRole": "reader"}]}).to_string()})));
    let calendars = call(&SKILL, "calendars", &[], &mut site).unwrap();
    assert_eq!((&calendars[0]["name"], &calendars[0]["canWrite"], &calendars[0]["own"], &calendars[1]["canWrite"]), (&json!("Work"), &json!(true), &json!(true), &json!(false)));
}
