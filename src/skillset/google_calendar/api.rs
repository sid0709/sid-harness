//! Google Calendar's own service, the one Google documents (Calendar API v3), asked with the person's login
//! (`google_service.rs`): what the calendars and their events are, and how a script is given an event.

use std::sync::Mutex;

use base64::Engine;
use serde_json::{Map, Value, json};
use time::{Date, Duration};

use super::super::google_service::{Ask, Service};
use super::super::text::{encode, html_text, number_arg};
use super::super::{Ctx, Reply};
use super::{CALENDAR, date, iso};

pub(super) static SERVICE: Service = Service {
    origin: "https://calendar.google.com",
    base: "https://clients6.google.com/calendar/v3",
    key: "AIzaSyA7GKm43l8WNxlLTjsldq9z9n80CL6KW4U",
    app: "https://calendar.google.com/calendar/u/{uid}/r",
    found: Mutex::new(None),
};

/// The most events one read gives.
const MOST: usize = 250;
/// The account's own calendar, as Google names it.
pub(super) const OWN: &str = "primary";
/// What stands for the computer's time zone until the page puts its name there (`google_page.js`).
pub(super) const HERE: &str = "{zone}";

/// How the page's refusal of a time zone that was guessed begins (`google_page.js`).
pub(super) const GUESSED: &str = "The person's computer is in ";

/// What every call says of where it is: the account, the calendar, and the time zone its times are in.
pub(super) struct Place {
    pub(super) uid: u64,
    pub(super) calendar: String,
    pub(super) zone: String,
    /// The zone was named, and not said to be another place's (`elsewhere`): it has to be the computer's.
    own: bool,
}

impl Place {
    pub(super) fn of(options: &Map<String, Value>, calendar: Option<String>) -> Result<Self, String> {
        let words = |key: &str| options.get(key).and_then(Value::as_str).map(str::trim).filter(|words| !words.is_empty()).map(str::to_string);
        let zone = words("timeZone");
        Ok(Place {
            uid: number_arg(options.get("uid"), "uid", 0)?,
            calendar: words("calendar").or(calendar).unwrap_or_else(|| OWN.to_string()),
            own: zone.is_some() && options.get("elsewhere") != Some(&json!(true)),
            zone: zone.unwrap_or_else(|| HERE.to_string()),
        })
    }

    pub(super) fn events(&self) -> String {
        format!("/calendars/{}/events", encode(&self.calendar))
    }

    pub(super) fn event(&self, id: &str) -> String {
        format!("{}/{}", self.events(), encode(id))
    }

    /// The zone in an address: the computer's is left for the page to name.
    fn zone_part(&self) -> String {
        if self.zone == HERE { HERE.to_string() } else { encode(&self.zone) }
    }

    /// The event as it is now, with its times in the zone.
    pub(super) fn read(&self, ctx: &mut Ctx<'_>, id: &str) -> Result<Value, String> {
        let path = format!("{}?timeZone={}", self.event(id), self.zone_part());
        self.answer(ctx, "GET", &path, None, &format!("Google Calendar did not give event {id} of calendar {}", self.calendar))
    }

    pub(super) fn ask(&self, ctx: &mut Ctx<'_>, method: &str, path: &str, body: Option<&Value>) -> Result<Reply, String> {
        let body = body.map(|body| ("application/json", body.to_string()));
        SERVICE.ask(ctx, &Ask { uid: self.uid, method, path, body, own_zone: self.own.then_some(self.zone.as_str()) })
    }

    /// The service's answer to a request that `what` went wrong with when it is refused.
    pub(super) fn answer(&self, ctx: &mut Ctx<'_>, method: &str, path: &str, body: Option<&Value>, what: &str) -> Result<Value, String> {
        let reply = self.ask(ctx, method, path, body)?;
        if reply.ok() { reply.json() } else { Err(SERVICE.refusal(ctx, self.uid, what, &reply)) }
    }
}

/// The events of the calendar that touch the days from `from` to `to`, both included, in their order; those that hold `words`, when
/// some are given. Also the calendar's name, and whether there are more.
pub(super) fn events(ctx: &mut Ctx<'_>, place: &Place, (from, to): (Date, Date), words: &str) -> Result<Value, String> {
    // The days are wider than asked for, since the zone's distance from UTC is Google's to know; the days themselves choose below.
    let mut path = format!(
        "{}?singleEvents=true&orderBy=startTime&maxResults={MOST}&timeMin={}T00:00:00Z&timeMax={}T00:00:00Z&timeZone={}",
        place.events(),
        iso(from - Duration::days(1)),
        iso(to + Duration::days(2)),
        place.zone_part()
    );
    if !words.is_empty() {
        path.push_str(&format!("&q={}", encode(words)));
    }
    let what = format!("Google Calendar did not give calendar {} to uid {}; it may be another account's (pass another uid from googleAccounts.list), or one this account may not see", place.calendar, place.uid);
    let read = place.answer(ctx, "GET", &path, None, &what)?;
    let (first, last) = (iso(from), iso(to));
    let events: Vec<Value> = read["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["status"] != "cancelled")
        .map(shown)
        .filter(|event| event["start"].as_str().is_some_and(|start| start[..10] <= *last) && event["end"].as_str().is_some_and(|end| end[..10] >= *first))
        .collect();
    let mut found = json!({"calendar": read["summary"], "timeZone": read["timeZone"], "from": first, "to": last, "events": events});
    // The days of a wrong year read as empty ones.
    let today = crate::tools::clock::local_now().date();
    if to < today {
        found["note"] = json!(format!("These days have passed: today is {}. A day said with no year is the next one to come.", iso(today)));
    }
    if read["nextPageToken"].is_string() {
        found["more"] = json!("There are more events than these: ask for fewer days.");
    }
    Ok(found)
}

/// An event as a script gets it: its day and time, its title, and of the rest what it has. `start` and `end` are days for an event of
/// whole days, the last day included, else a day and a time of the zone that was asked for.
pub(super) fn shown(item: &Value) -> Value {
    let all_day = item["start"]["date"].is_string();
    let (start, end) = (moment(&item["start"], 0), moment(&item["end"], i64::from(all_day)));
    let (day, time) = start.split_once('T').unwrap_or((&start, ""));
    let mut event = json!({
        "id": item["id"],
        "title": item["summary"].as_str().unwrap_or("(No title)"),
        "date": day,
        "day": date(day).map(|day| spoken(day)).unwrap_or_default(),
        "time": clock(time),
        "allDay": all_day,
        "start": start,
        "end": end,
        "url": url(item),
    });
    // One that was deleted can still be read by its id: it says so, or it would be taken for one that stands.
    if item["status"] == "cancelled" {
        event["status"] = json!("cancelled");
    }
    let words = |key: &str| item[key].as_str().map(str::trim).filter(|words| !words.is_empty());
    if let Some(place) = words("location") {
        event["location"] = json!(place);
    }
    if let Some(notes) = words("description") {
        event["details"] = json!(if notes.contains('<') { html_text(notes) } else { notes.to_string() });
    }
    if let Some(meet) = words("hangoutLink") {
        event["meet"] = json!(meet);
    }
    let guests: Vec<Value> = item["attendees"].as_array().into_iter().flatten().filter_map(guest).collect();
    if !guests.is_empty() {
        event["guests"] = json!(guests);
    }
    if item["reminders"]["useDefault"] == false {
        event["remind"] = item["reminders"]["overrides"].as_array().into_iter().flatten().map(|one| one["minutes"].clone()).collect();
    }
    if item["recurrence"].is_array() {
        event["repeat"] = item["recurrence"].clone();
    }
    if item["recurringEventId"].is_string() {
        event["seriesId"] = item["recurringEventId"].clone();
    }
    event
}

/// `{dateTime: "2026-12-24T10:30:00-06:00"}` as `2026-12-24T10:30`, `{date: "2026-12-25"}` as the day `back` days before it.
fn moment(at: &Value, back: i64) -> String {
    match (at["dateTime"].as_str(), at["date"].as_str()) {
        (Some(at), _) => at.chars().take(16).collect(),
        (None, Some(day)) => date(day).map(|day| iso(day - Duration::days(back))).unwrap_or_else(|_| day.to_string()),
        _ => String::new(),
    }
}

fn guest(item: &Value) -> Option<Value> {
    let mut guest = Map::new();
    guest.insert("email".into(), json!(item["email"].as_str()?));
    if let Some(name) = item["displayName"].as_str() {
        guest.insert("name".into(), json!(name));
    }
    let answer = match item["responseStatus"].as_str() {
        Some("accepted") => "yes",
        Some("declined") => "no",
        Some("tentative") => "maybe",
        _ => "not yet",
    };
    guest.insert("answer".into(), json!(answer));
    Some(Value::Object(guest))
}

/// `10:30` as Calendar writes it: `10:30am`; nothing for no time.
fn clock(time: &str) -> String {
    let Some((hour, minute)) = time.split_once(':') else { return String::new() };
    let hour: u32 = hour.parse().unwrap_or(0);
    format!("{}:{minute}{}", if hour.is_multiple_of(12) { 12 } else { hour % 12 }, if hour < 12 { "am" } else { "pm" })
}

/// `Thu Dec 24, 2026`.
fn spoken(day: Date) -> String {
    let (weekday, month) = (day.weekday().to_string(), day.month().to_string());
    format!("{} {} {}, {}", &weekday[..3], &month[..3], day.day(), day.year())
}

/// The event's address in Calendar, from the one Google gives.
fn url(item: &Value) -> Value {
    let eid = item["htmlLink"].as_str().and_then(|link| super::super::text::query_value(link, "eid"));
    eid.map_or(Value::Null, |eid| json!(format!("{CALENDAR}/event?eid={eid}")))
}

/// What names an event in a call: its id, its address, or the event itself as it was given. The calendar comes with an address, as
/// Google's code in it (`eid`) holds both, the ends of the usual ones cut to a letter.
pub(super) fn named(target: Option<&Value>) -> Result<(String, Option<String>), String> {
    let wrong = || "name the event by the id or the url that googleCalendar.events gave with it".to_string();
    let text = match target {
        Some(Value::String(text)) => text.trim(),
        Some(event @ Value::Object(_)) => event["url"].as_str().or_else(|| event["id"].as_str()).ok_or_else(wrong)?,
        _ => return Err(wrong()),
    };
    if !text.contains("eid=") {
        let plain = !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '@' | '.'));
        return if plain { Ok((text.to_string(), None)) } else { Err(wrong()) };
    }
    let eid = super::super::text::query_value(text, "eid").ok_or_else(wrong)?;
    let code = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(eid.trim_end_matches('=')).ok().and_then(|code| String::from_utf8(code).ok()).ok_or_else(wrong)?;
    let Some((id, calendar)) = code.split_once(' ') else { return Ok((code, None)) };
    let whole = [("m", "gmail.com"), ("g", "group.calendar.google.com"), ("i", "import.calendar.google.com"), ("v", "group.v.calendar.google.com")];
    let calendar = calendar.split_once('@').map(|(name, host)| format!("{name}@{}", whole.iter().find(|(cut, _)| *cut == host).map_or(host, |(_, whole)| whole)));
    Ok((id.to_string(), calendar))
}
