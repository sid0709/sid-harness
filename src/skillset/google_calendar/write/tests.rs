//! Events are made, changed and deleted on a calendar made of answers: Google's own rules as they were seen on 2026-12-28 (an id
//! that was used is a conflict for good, a deleted event is read as cancelled, a time comes back in the zone that was asked for).

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::skillset::google_calendar::SKILL;
use crate::skillset::testing::{FakeSite, call, call_with};

type Kept = Arc<Mutex<Vec<Value>>>;

/// A calendar that holds `kept` and what the calls make of it; `asked` hears each request as `METHOD path body`.
fn calendar(kept: &Kept, asked: &Arc<Mutex<Vec<String>>>) -> FakeSite {
    let (kept, asked) = (kept.clone(), asked.clone());
    FakeSite::new().page("https://calendar.google.com", move |page| {
        let argument = &page.argument;
        assert_eq!((page.path.as_str(), argument["host"].as_str()), ("/robots.txt", Some("calendar.google.com")));
        let url = argument["url"].as_str().unwrap().strip_prefix("https://clients6.google.com/calendar/v3").unwrap().split("key=").next().unwrap().trim_end_matches(['&', '?']).to_string();
        let method = argument["method"].as_str().unwrap();
        let body: Value = argument["body"].as_str().map(|body| serde_json::from_str(body).unwrap()).unwrap_or(Value::Null);
        asked.lock().unwrap().push(format!("{method} {url} {body}"));
        let answer = |status: u16, body: Value| Ok(json!({"status": status, "text": body.to_string()}));
        let refused = |status: u16, said: &str| Ok(json!({"status": status, "text": json!({"error": {"message": said}}).to_string()}));
        let id = url.split("/events/").nth(1).map(|rest| rest.split('?').next().unwrap().to_string());
        let mut kept = kept.lock().unwrap();
        let at = |kept: &[Value], id: &str| kept.iter().position(|event| event["id"] == id);
        match (method, id) {
            ("POST", None) => {
                if at(&kept, body["id"].as_str().unwrap()).is_some() {
                    return refused(409, "The requested identifier already exists.");
                }
                let mut event = body.clone();
                event["status"] = json!("confirmed");
                event["htmlLink"] = json!("https://www.google.com/calendar/event?eid=bmV3");
                kept.push(event.clone());
                answer(200, event)
            }
            ("GET", Some(id)) => at(&kept, &id).map_or_else(|| refused(404, "Not Found"), |at| answer(200, kept[at].clone())),
            ("PATCH", Some(id)) => {
                let at = at(&kept, &id).unwrap();
                for (key, value) in body.as_object().unwrap() {
                    match (value, &mut kept[at][key]) {
                        (Value::Object(new), Value::Object(old)) => {
                            new.iter().for_each(|(key, value)| drop(old.insert(key.clone(), value.clone())));
                            old.retain(|_, value| !value.is_null());
                        }
                        (value, old) => *old = value.clone(),
                    }
                }
                answer(200, kept[at].clone())
            }
            ("DELETE", Some(id)) => {
                let at = at(&kept, &id).unwrap();
                kept[at]["status"] = json!("cancelled");
                Ok(json!({"status": 204, "text": ""}))
            }
            other => panic!("{other:?}"),
        }
    })
}

fn timed(id: &str, start: &str, end: &str) -> Value {
    json!({"id": id, "status": "confirmed", "summary": "Review", "start": {"dateTime": format!("{start}:00-06:00"), "timeZone": "America/Chicago"}, "end": {"dateTime": format!("{end}:00-06:00"), "timeZone": "America/Chicago"}})
}

#[test]
fn an_event_is_saved_once_and_read_back_and_the_same_call_again_adds_none() {
    let (kept, asked) = (Kept::default(), Arc::default());
    let mut site = calendar(&kept, &asked);
    let lunch = json!({"title": "Lunch with Ana", "start": "2096-12-24T12:30", "location": "Cafe Uno", "guests": "ana@example.com", "remind": [10, 60], "repeat": "weekly", "meet": true});
    let made = call(&SKILL, "createEvent", &[lunch.clone()], &mut site).unwrap();
    assert_eq!((&made["verified"], &made["event"]["title"], &made["event"]["start"], &made["event"]["end"], &made["event"]["time"]), (&json!(true), &json!("Lunch with Ana"), &json!("2096-12-24T12:30"), &json!("2096-12-24T13:30"), &json!("12:30pm")));
    assert_eq!((&made["event"]["guests"][0]["email"], &made["event"]["url"]), (&json!("ana@example.com"), &json!("https://calendar.google.com/calendar/event?eid=bmV3")));
    let sent = kept.lock().unwrap()[0].clone();
    assert_eq!((&sent["start"]["timeZone"], &sent["recurrence"], &sent["reminders"]["overrides"][1]["minutes"]), (&json!("{zone}"), &json!(["RRULE:FREQ=WEEKLY"]), &json!(60)), "the page names the computer's zone");
    assert!(sent["conferenceData"]["createRequest"]["requestId"].is_string());
    let first = asked.lock().unwrap()[0].clone();
    assert!(first.starts_with("POST /calendars/primary/events?conferenceDataVersion=1&sendUpdates=all "), "{first}");
    assert!(site.pages_run()[0].argument["singleDispatch"] == true && site.sent().is_empty(), "a save is never sent twice by the platform");

    let again = call(&SKILL, "createEvent", &[lunch.clone()], &mut site).unwrap();
    assert!(again["already"].is_string() && kept.lock().unwrap().len() == 1, "{again}");
    // One that was deleted since is made anew.
    kept.lock().unwrap()[0]["status"] = json!("cancelled");
    let anew = call(&SKILL, "createEvent", &[lunch], &mut site).unwrap();
    assert!(anew.get("already").is_none() && kept.lock().unwrap().len() == 2, "{anew}");
}

#[test]
fn whole_days_and_wrong_times_are_told_before_anything_is_asked_for() {
    let (kept, asked) = (Kept::default(), Arc::default());
    let mut site = calendar(&kept, &asked);
    let trip = call(&SKILL, "createEvent", &[json!({"title": "Trip", "start": "2096-12-30", "end": "2097-01-02", "uid": 1, "calendar": "team@group.calendar.google.com"})], &mut site).unwrap();
    assert_eq!((&trip["event"]["start"], &trip["event"]["end"], &trip["event"]["allDay"], &trip["event"]["time"]), (&json!("2096-12-30"), &json!("2097-01-02"), &json!(true), &json!("")));
    assert_eq!(kept.lock().unwrap()[0]["end"], json!({"date": "2097-01-03"}), "Google counts the end one day further");
    assert!(asked.lock().unwrap()[0].starts_with("POST /calendars/team%40group.calendar.google.com/events?conferenceDataVersion=1&sendUpdates=none ") && site.pages_run()[0].argument["uid"] == 1);
    asked.lock().unwrap().clear();
    for wrong in [json!({"title": "x", "start": "Friday"}), json!({"title": "x", "start": "2096-12-30T10:00", "end": "2096-12-30T09:00"}), json!({"title": "x", "start": "2096-12-30", "end": "2096-12-30T10:00"}), json!({"start": "2096-12-30"}), json!({"title": "x", "start": "2096-12-30", "guests": "Ana"}), json!({"title": "x", "start": "2096-12-30", "repeat": "often"})] {
        let (outcome, held) = call_with(&SKILL, "createEvent", &[wrong], &mut site, false, false);
        assert!(outcome.is_err() && !held);
    }
    let (_, held) = call_with(&SKILL, "createEvent", &[json!({"title": "x", "start": "2096-12-30"})], &mut site, false, false);
    assert!(held && asked.lock().unwrap().is_empty(), "with no leave the script is held and nothing is sent");
    assert!(call_with(&SKILL, "deleteEvent", &[json!("abc")], &mut site, true, true).0.is_err() && asked.lock().unwrap().is_empty(), "Read only changes nothing");
}

#[test]
fn an_event_that_moves_keeps_its_length_and_its_guests() {
    let kept: Kept = Arc::new(Mutex::new(vec![timed("abc", "2097-01-20T10:00", "2097-01-20T11:30")]));
    kept.lock().unwrap()[0]["attendees"] = json!([{"email": "bo@example.com", "responseStatus": "accepted"}]);
    let asked = Arc::default();
    let mut site = calendar(&kept, &asked);
    let moved = call(&SKILL, "updateEvent", &[json!("abc"), json!({"start": "2097-01-21T15:00", "guests": ["ana@example.com", "BO@example.com"]})], &mut site).unwrap();
    assert_eq!((&moved["event"]["start"], &moved["event"]["end"]), (&json!("2097-01-21T15:00"), &json!("2097-01-21T16:30")));
    assert_eq!(moved["event"]["guests"], json!([{"email": "bo@example.com", "answer": "yes"}, {"email": "ana@example.com", "answer": "not yet"}]));
    assert_eq!(moved["event"]["title"], "Review");
    // A day alone is that day at the same hour; whole days only when they are asked for.
    let day = call(&SKILL, "updateEvent", &[json!("abc"), json!({"start": "2097-01-22", "title": "Review two"})], &mut site).unwrap();
    assert_eq!((&day["event"]["start"], &day["event"]["end"], &day["event"]["title"]), (&json!("2097-01-22T15:00"), &json!("2097-01-22T16:30"), &json!("Review two")));
    let whole = call(&SKILL, "updateEvent", &[json!("abc"), json!({"start": "2097-01-23", "allDay": true})], &mut site).unwrap();
    assert_eq!((&whole["event"]["start"], &whole["event"]["end"], &whole["event"]["allDay"]), (&json!("2097-01-23"), &json!("2097-01-23"), &json!(true)));
    assert!(call(&SKILL, "updateEvent", &[json!("abc"), json!({})], &mut site).unwrap_err().contains("say what to change"));
}

#[test]
fn a_whole_series_moves_by_as_much_as_the_event_of_it_that_was_named() {
    let mut one = timed("series_20970120T160000Z", "2097-01-20T10:00", "2097-01-20T11:00");
    one["recurringEventId"] = json!("series");
    let mut series = timed("series", "2097-01-06T10:00", "2097-01-06T11:00");
    series["recurrence"] = json!(["RRULE:FREQ=WEEKLY"]);
    let kept: Kept = Arc::new(Mutex::new(vec![one, series]));
    let asked = Arc::default();
    let mut site = calendar(&kept, &asked);
    let moved = call(&SKILL, "updateEvent", &[json!({"id": "series_20970120T160000Z"}), json!({"start": "2097-01-20T14:00", "all": true})], &mut site).unwrap();
    assert_eq!((&moved["event"]["id"], &moved["event"]["start"], &moved["event"]["end"]), (&json!("series"), &json!("2097-01-06T14:00"), &json!("2097-01-06T15:00")));
    assert!(call(&SKILL, "updateEvent", &[json!("series_20970120T160000Z"), json!({"start": "2097-01-21T14:00", "all": true})], &mut site).unwrap_err().contains("making it again"));
    let gone = call(&SKILL, "deleteEvent", &[json!("series_20970120T160000Z"), json!({"all": true})], &mut site).unwrap();
    assert!(gone["verified"] == true && kept.lock().unwrap()[1]["status"] == "cancelled" && kept.lock().unwrap()[0]["status"] == "confirmed", "{gone}");
}

#[test]
fn an_event_is_named_by_its_address_whose_code_holds_its_calendar() {
    // eid: "abc team@g", as Google cuts the ends of the usual calendars to a letter.
    let kept: Kept = Arc::new(Mutex::new(vec![timed("abc", "2097-01-20T10:00", "2097-01-20T11:00")]));
    let asked = Arc::default();
    let mut site = calendar(&kept, &asked);
    let gone = call(&SKILL, "deleteEvent", &[json!("https://calendar.google.com/calendar/event?eid=YWJjIHRlYW1AZw")], &mut site).unwrap();
    assert_eq!((&gone["verified"], &gone["event"]["title"], &gone["event"]["status"]), (&json!(true), &json!("Review"), &json!("cancelled")));
    assert!(asked.lock().unwrap().iter().all(|asked| asked.contains("/calendars/team%40group.calendar.google.com/events/abc")), "{:?}", asked.lock().unwrap());
    let calls = asked.lock().unwrap().len();
    assert!(call(&SKILL, "deleteEvent", &[json!("abc")], &mut site).unwrap()["verified"] == true && asked.lock().unwrap().len() == calls + 1, "one that is deleted already is only read");
    assert_eq!(call(&SKILL, "event", &[json!("abc")], &mut site).unwrap()["status"], "cancelled", "one that was deleted is not shown as one that stands");
    assert!(call(&SKILL, "event", &[json!("https://example.com/")], &mut site).is_err());
}

#[test]
fn a_save_whose_answer_was_lost_is_looked_up_and_no_login_asks_for_the_sign_in() {
    let mut calls = 0;
    let mut site = FakeSite::new().page("https://calendar.google.com", move |page| {
        calls += 1;
        match (calls, page.argument["method"].as_str()) {
            (1, Some("POST")) => Err("Chromium did not answer the page request.".into()),
            _ => Ok(json!({"status": 200, "text": timed("x", "2096-12-24T12:30", "2096-12-24T13:30").to_string().replace("Review", "Lunch")})),
        }
    });
    let made = call(&SKILL, "createEvent", &[json!({"title": "Lunch", "start": "2096-12-24T12:30"})], &mut site).unwrap();
    assert_eq!(made["verified"], true, "it was saved, though the answer never came");
    let mut site = FakeSite::new().page("https://calendar.google.com", |_| Ok(json!({"signedOut": "Google keeps no login in Sid"})));
    let error = call(&SKILL, "createEvent", &[json!({"title": "Lunch", "start": "2096-12-24T12:30"})], &mut site).unwrap_err();
    assert_eq!(crate::skillset::sign_in::heard(&error).map(|skill| skill.name), Some("google-calendar"), "{error}");
}

/// A request in Korean from a computer in Chicago was saved for Seoul's 10:00, the evening before (2026-12-28).
#[test]
fn a_time_zone_that_is_not_the_computers_has_to_be_meant() {
    let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
    let heard = asked.clone();
    let mut site = FakeSite::new().page("https://calendar.google.com", move |page| {
        heard.lock().unwrap().push(page.argument.clone());
        match page.argument["ownZone"].as_str() {
            Some("Asia/Seoul") => Ok(json!({"failed": "The person's computer is in America/Chicago, and Asia/Seoul is another time. Nothing was done. Leave timeZone out"})),
            _ => Ok(json!({"status": 200, "text": timed("x", "2097-01-07T10:00", "2097-01-07T11:00").to_string()})),
        }
    });
    let review = |more: Value| {
        let mut call = json!({"title": "Review", "start": "2097-01-07T10:00", "timeZone": "Asia/Seoul"});
        more.as_object().unwrap().iter().for_each(|(key, value)| call[key] = value.clone());
        call
    };
    let error = call(&SKILL, "createEvent", &[review(json!({}))], &mut site).unwrap_err();
    assert!(error.contains("Leave timeZone out") && !error.contains("not sure"), "{error}");
    let error = call(&SKILL, "events", &[json!({"from": "2097-01-07", "timeZone": "Asia/Seoul"})], &mut site).unwrap_err();
    assert!(error.contains("Leave timeZone out"), "a list in a guessed zone is no answer either, nor is the agenda asked for one: {error}");
    assert!(asked.lock().unwrap().len() == 2 && site.sent().is_empty(), "nothing was saved, and nothing asked again");
    assert_eq!(call(&SKILL, "createEvent", &[review(json!({"elsewhere": true}))], &mut site).unwrap()["verified"], true);
    assert!(asked.lock().unwrap()[2].get("ownZone").is_none(), "a zone the person named is asked with as it is");
    let page = include_str!("../../google_page.js");
    assert!(page.contains(super::super::api::GUESSED) && page.contains("Nothing was done."), "the page says it in the words that are looked for");
}

/// "January 15", asked for in December, was saved for the January before.
#[test]
fn an_event_for_a_day_that_has_passed_has_to_be_meant() {
    let (kept, asked) = (Kept::default(), Arc::default());
    let mut site = calendar(&kept, &asked);
    let today = crate::tools::clock::local_now().date();
    let day = |back: i64| crate::skillset::google_calendar::iso(today - time::Duration::days(back));
    let wrong = json!({"title": "Lunch", "start": format!("{}T12:00", day(300))});
    let (error, held) = call_with(&SKILL, "createEvent", &[wrong.clone()], &mut site, false, false);
    let error = error.unwrap_err();
    assert!(!held && error.contains("has passed") && error.contains("the next one to come") && error.contains(&format!("past: \"{}\"", day(300))), "{error}");
    // Said beforehand, it says nothing of the day: the refusal is read first.
    let mut hasty = wrong.clone();
    hasty["past"] = json!(true);
    assert!(call(&SKILL, "createEvent", &[hasty], &mut site).unwrap_err().contains("has passed"));
    assert!(asked.lock().unwrap().is_empty(), "nothing is asked, neither of the person nor of Calendar");
    let mut meant = wrong;
    meant["past"] = json!(day(300));
    assert_eq!(call(&SKILL, "createEvent", &[meant], &mut site).unwrap()["verified"], true);
    assert_eq!(call(&SKILL, "createEvent", &[json!({"title": "Now", "start": day(0)})], &mut site).unwrap()["verified"], true, "today is no past day");
    // One that is to come is not moved into the past; one that has passed may be put right.
    let ahead = kept.lock().unwrap()[1]["id"].as_str().unwrap().to_string();
    let gone = kept.lock().unwrap()[0]["id"].as_str().unwrap().to_string();
    assert!(call(&SKILL, "updateEvent", &[json!(ahead), json!({"start": day(200)})], &mut site).unwrap_err().contains("has passed"));
    assert_eq!(call(&SKILL, "updateEvent", &[json!(gone), json!({"start": format!("{}T13:00", day(301))})], &mut site).unwrap()["verified"], true);
}
