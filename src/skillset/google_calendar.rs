//! google-calendar (`googleCalendar`): the person's Google Calendar, read with their own login and no tab, from the
//! agenda Calendar serves for embedding a calendar (`/calendar/htmlembed`, AGENDA): the events of a range of days, each
//! with its day, its time (none all day), its title and its address. A calendar is named by its id; the account's own is
//! its address, as Google lists the accounts signed in. A calendar the account may not see is not found (404). Making
//! an event is the person's: `createUrl` gives Calendar's own editor with the event filled in, to open in a tab, where
//! they save it.

use serde_json::{Map, Value, json};
use time::{Date, Duration, Month, PrimitiveDateTime, Time};

use super::google_docs::refused;
use super::text::{encode, html_text, number_arg, text_arg};
use super::{App, Category, Ctx, Function, Group, SiteSkill};
use crate::repl::SessionPort;

pub(crate) static SKILL: SiteSkill = SiteSkill {
    name: "google-calendar",
    global: "googleCalendar",
    sites: &["https://calendar.google.com", "https://accounts.google.com"],
    pages: &["calendar.google.com"],
    sign_in: "https://accounts.google.com/ServiceLogin?service=cl&continue=https://calendar.google.com/calendar/",
    changes: None,
    functions: &[Function { name: "events", run: events }, Function { name: "createUrl", run: create_url }],
    prelude: "",
    app: Some(App {
        title: "Google Calendar",
        summary: "See your events, and fill in new ones for you to save.",
        group: Group::Google,
        category: Category::Google,
        icon: "https://calendar.google.com/",
        signed_in: super::google_accounts::COOKIES,
        account: Some(&super::google_accounts::ACCOUNT),
    }),
};

const CALENDAR: &str = "https://calendar.google.com/calendar";
/// The days an agenda covers when the call names no end.
const DAYS: i64 = 7;

/// `googleCalendar.events({from, to, uid, calendar, timeZone})`: the events from `from` to `to`, both days included
/// (`2026-12-17`; today and the week after when not given), of `calendar` (the account's own when not given), with times
/// in `timeZone` (an IANA name; the computer's offset when not given).
fn events(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let options = options(args.first())?;
    let uid = number_arg(options.get("uid"), "uid", 0)?;
    let today = crate::tools::clock::local_now().date();
    let from = match options.get("from").and_then(Value::as_str) {
        Some(day) => date(day)?,
        None => today,
    };
    let to = match options.get("to").and_then(Value::as_str) {
        Some(day) => date(day)?,
        None => from + Duration::days(DAYS),
    };
    if to < from {
        return Err(format!("the agenda ends ({}) before it begins ({})", iso(to), iso(from)));
    }
    let zone = options.get("timeZone").and_then(Value::as_str).map_or_else(local_zone, str::to_owned);
    let calendar = match options.get("calendar").and_then(Value::as_str).map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => id.to_string(),
        None => own_calendar(ctx, uid)?,
    };
    let events = agenda(ctx, uid, &calendar, from, to, &zone)?;
    Ok(json!({"calendar": calendar, "timeZone": zone, "from": iso(from), "to": iso(to), "events": events}))
}

/// The events of `calendar` from `from` to `to`, both days included, as the account `uid`, with times in `zone`.
fn agenda(ctx: &mut Ctx<'_>, uid: u64, calendar: &str, from: Date, to: Date, zone: &str) -> Result<Vec<Value>, String> {
    let address = format!(
        "{CALENDAR}/htmlembed?src={}&mode=AGENDA&dates={}/{}&ctz={}&hl=en&authuser={uid}",
        encode(calendar),
        compact(from),
        compact(to + Duration::days(1)),
        encode(zone)
    );
    let reply = ctx.get(&address)?;
    if !reply.ok() || refused(&reply.text) || !reply.text.contains("view-container") {
        if let Some(signed_out) = super::google_accounts::signed_out(ctx, Some(uid)) {
            return Err(ctx.signed_out(&format!("Google Calendar did not give calendar {calendar}: {signed_out}")));
        }
        return Err(format!(
            "Google Calendar did not give calendar {calendar} to uid {uid} (HTTP {}): it may be another account's (pass another uid from googleAccounts.list), or one this account may not see. Calendar in a tab shows it: {CALENDAR}/u/{uid}/r/agenda",
            reply.status
        ));
    }
    Ok(events_of(&reply.text))
}

/// Each account's agenda: its uid, and its events.
pub(crate) type Agendas = Vec<(u64, Vec<Value>)>;

/// The agenda of every Google account signed in to the profile, each its own calendar from `from` to `to` in `zone`, as
/// `(uid, events)`: none when no account is signed in. An account whose agenda cannot be read is passed over; the read
/// fails only when none could be. For the Full Agent's Today rail (`connect::agenda`), with no page and nothing changed.
pub(crate) fn upcoming(port: &mut dyn SessionPort, from: Date, to: Date, zone: &str) -> Result<Option<Agendas>, String> {
    let mut ctx = Ctx::new(port, &SKILL, false, true);
    let accounts = super::google_accounts::list(&mut ctx, &[])?;
    let signed_in: Vec<(u64, String)> = accounts
        .as_array()
        .into_iter()
        .flatten()
        .filter(|account| account["needsSignIn"] != true)
        .filter_map(|account| Some((account["accountId"].as_u64()?, account["email"].as_str()?.to_owned())))
        .collect();
    if signed_in.is_empty() {
        return Ok(None);
    }
    let (mut read, mut failed) = (Vec::new(), None);
    for (uid, email) in signed_in {
        match agenda(&mut ctx, uid, &email, from, to, zone) {
            Ok(events) => read.push((uid, events)),
            Err(error) => failed = Some(error),
        }
    }
    match failed {
        Some(error) if read.is_empty() => Err(error),
        _ => Ok(Some(read)),
    }
}

/// The account's own calendar: its address, as Google lists the accounts signed in.
fn own_calendar(ctx: &mut Ctx<'_>, uid: u64) -> Result<String, String> {
    let accounts = super::google_accounts::list(ctx, &[]).map_err(|error| format!("{error} Pass {{calendar}} with the calendar's id."))?;
    let listed = accounts.as_array().map(Vec::as_slice).unwrap_or_default();
    if listed.is_empty() {
        return Err(ctx.signed_out("Google lists no account signed in to Sid"));
    }
    listed
        .iter()
        .find(|account| account["accountId"].as_u64() == Some(uid))
        .and_then(|account| account["email"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| format!("Google lists no account uid {uid}: pass one of the uids googleAccounts.list gives."))
}

/// The events of an agenda page: a part for each day (`date-section`), a row for each event in it.
pub(super) fn events_of(page: &str) -> Vec<Value> {
    let mut events = Vec::new();
    for section in page.split("class=\"date-section").skip(1) {
        let day = between(section, "<div class=\"date\">", "</div>").map(html_text).unwrap_or_default();
        for row in section.split("<tr class=\"event\"").skip(1) {
            let time = between(row, "<td class=\"event-time\">", "</td>").map(html_text).unwrap_or_default();
            let title = between(row, "<span class=\"event-summary\">", "</span>").map(html_text).unwrap_or_default();
            let url = between(row, "href=\"event?eid=", "\"").and_then(|rest| rest.split("&amp;").next()).map(|eid| format!("{CALENDAR}/event?eid={eid}"));
            events.push(json!({"date": iso_of_day(&day), "day": day, "time": time, "allDay": time.is_empty(), "title": title, "url": url}));
        }
    }
    events
}

/// The text between `start` and the next `end`.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = text.find(start)? + start.len();
    Some(&text[from..from + text[from..].find(end)?])
}

/// `Thu Dec 24, 2026` as `2026-12-24`; null when the agenda wrote the day another way.
fn iso_of_day(day: &str) -> Value {
    let words: Vec<&str> = day.split_whitespace().collect();
    let [_, month, number, year] = words.as_slice() else { return Value::Null };
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let Some(month) = months.iter().position(|known| month.starts_with(known)) else { return Value::Null };
    match (number.trim_end_matches(',').parse::<u8>(), year.parse::<i32>()) {
        (Ok(number), Ok(year)) => Month::try_from(month as u8 + 1).ok().and_then(|month| Date::from_calendar_date(year, month, number).ok()).map_or(Value::Null, |day| json!(iso(day))),
        _ => Value::Null,
    }
}

/// `googleCalendar.createUrl({title, start, end, details, location, uid, timeZone})`: Calendar's editor with the event
/// filled in, `{url}`, to open in a tab where the person saves it. `start` and `end` are a day (`2026-12-24`, all day)
/// or a day and a time (`2026-12-24T10:00`); an event with no end lasts an hour, or the day.
fn create_url(_ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let options = options(args.first())?;
    let title = text_arg(options.get("title"), "title")?;
    let start = text_arg(options.get("start"), "start")?;
    let uid = number_arg(options.get("uid"), "uid", 0)?;
    let dates = match (moment(start)?, options.get("end").and_then(Value::as_str).map(moment).transpose()?) {
        (Moment::Day(day), None) => format!("{}/{}", compact(day), compact(day + Duration::days(1))),
        (Moment::Day(day), Some(Moment::Day(last))) => format!("{}/{}", compact(day), compact(last + Duration::days(1))),
        (Moment::At(at), None) => format!("{}/{}", stamp(at), stamp(at + Duration::hours(1))),
        (Moment::At(at), Some(Moment::At(end))) => format!("{}/{}", stamp(at), stamp(end)),
        _ => return Err("start and end must both be days, or both a day and a time".into()),
    };
    let mut url = format!("{CALENDAR}/u/{uid}/r/eventedit?text={}&dates={dates}", encode(title));
    for (key, name) in [("details", "details"), ("location", "location"), ("timeZone", "ctz")] {
        if let Some(value) = options.get(key).and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty()) {
            url.push_str(&format!("&{name}={}", encode(value)));
        }
    }
    Ok(json!({"url": url}))
}

/// The options a script passed as an object; none passed is no option.
fn options(value: Option<&Value>) -> Result<Map<String, Value>, String> {
    match value {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(map)) => Ok(map.clone()),
        Some(_) => Err("pass the options as an object".into()),
    }
}

/// A day, or a day and a time of day.
enum Moment {
    Day(Date),
    At(PrimitiveDateTime),
}

fn moment(text: &str) -> Result<Moment, String> {
    match text.trim().split_once('T') {
        None => date(text).map(Moment::Day),
        Some((day, at)) => {
            let parts: Vec<u8> = at.split(':').map(|part| part.parse().map_err(|_| format!("{text:?} is not a time (2026-12-24T10:00)"))).collect::<Result<_, _>>()?;
            let time = match parts.as_slice() {
                [hour, minute] => Time::from_hms(*hour, *minute, 0),
                [hour, minute, second] => Time::from_hms(*hour, *minute, *second),
                _ => return Err(format!("{text:?} is not a time (2026-12-24T10:00)")),
            }
            .map_err(|_| format!("{text:?} is not a time of day"))?;
            Ok(Moment::At(PrimitiveDateTime::new(date(day)?, time)))
        }
    }
}

/// `2026-12-24` as a day.
fn date(text: &str) -> Result<Date, String> {
    let wrong = || format!("{text:?} is not a day (2026-12-24)");
    let parts: Vec<&str> = text.trim().split('-').collect();
    let [year, month, day] = parts.as_slice() else { return Err(wrong()) };
    let month = month.parse::<u8>().ok().and_then(|month| Month::try_from(month).ok()).ok_or_else(wrong)?;
    Date::from_calendar_date(year.parse().map_err(|_| wrong())?, month, day.parse().map_err(|_| wrong())?).map_err(|_| wrong())
}

fn iso(day: Date) -> String {
    format!("{:04}-{:02}-{:02}", day.year(), u8::from(day.month()), day.day())
}

/// A day as Calendar's addresses write it: `20261224`.
fn compact(day: Date) -> String {
    iso(day).replace('-', "")
}

/// A day and a time as Calendar's addresses write it: `20261224T100000`.
fn stamp(at: PrimitiveDateTime) -> String {
    format!("{}T{:02}{:02}{:02}", compact(at.date()), at.hour(), at.minute(), at.second())
}

/// The computer's offset as a zone Calendar knows: `Etc/GMT-9` for nine hours ahead (the sign is the other way round in
/// those names), UTC when the offset is not whole hours.
fn local_zone() -> String {
    let offset = crate::tools::clock::local_now().offset();
    match (offset.whole_hours(), offset.minutes_past_hour()) {
        (0, 0) => "UTC".to_string(),
        (hours, 0) => format!("Etc/GMT{:+}", -hours),
        _ => "UTC".to_string(),
    }
}

#[cfg(test)]
mod tests;
