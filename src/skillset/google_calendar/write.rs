//! Events made, changed and deleted with no tab, through Calendar's own service (`api.rs`). Each is the person's to allow
//! (`Ctx::change`), and is said to be done when the event, read again, is what it was asked to be. An event has an id made from what
//! was asked for, so that the same call made twice, or one whose answer was lost, never makes a second event.

use serde_json::{Map, Value, json};
use time::{Date, Duration, PrimitiveDateTime};

use super::super::Ctx;
use super::super::text::{addresses, text_arg};
use super::api::{Place, SERVICE, named, shown};
use super::{Moment, iso, moment, options};

/// The times an event of the same words may be there already, moved or deleted since, before it is given up.
const TWINS: u32 = 8;

/// `googleCalendar.calendars({uid})`: the calendars the account shows, and which of them it may write in.
pub(super) fn calendars(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let place = Place::of(&options(args.first())?, None)?;
    let path = "/users/me/calendarList?maxResults=250&fields=items(id,summary,summaryOverride,timeZone,accessRole,primary)";
    let listed = place.answer(ctx, "GET", path, None, "Google Calendar did not give the list of calendars")?;
    Ok(listed["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            json!({
                "id": item["id"],
                "name": item["summaryOverride"].as_str().or_else(|| item["summary"].as_str()),
                "timeZone": item["timeZone"],
                "own": item["primary"] == true,
                "canWrite": matches!(item["accessRole"].as_str(), Some("owner" | "writer")),
            })
        })
        .collect())
}

/// `googleCalendar.event(event, {uid, calendar, timeZone})`: one event, by its id or its address, with all it has.
pub(super) fn event(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (id, calendar) = named(args.first())?;
    let place = Place::of(&options(args.get(1))?, calendar)?;
    Ok(shown(&place.read(ctx, &id)?))
}

/// `googleCalendar.createEvent({title, start, end, timeZone, location, details, guests, repeat, remind, meet, calendar, uid})`.
pub(super) fn create(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let options = options(args.first())?;
    let place = Place::of(&options, None)?;
    text_arg(options.get("title"), "title")?;
    let start = moment(text_arg(options.get("start"), "start")?)?;
    let end = match options.get("end").and_then(Value::as_str) {
        Some(end) => moment(end)?,
        None => after(&start, None),
    };
    still_to_come(&start, &options)?;
    let mut event = fields(&options)?;
    set_times(&mut event, &start, &end, &place.zone)?;
    let guests = addresses(options.get("guests"), "guests")?;
    if !guests.is_empty() {
        event.insert("attendees".into(), guests.iter().map(|email| json!({"email": email})).collect());
    }
    let path = format!("{}?conferenceDataVersion=1&sendUpdates={}", place.events(), told(&options, !guests.is_empty()));
    let mark = mark(&place, &event);
    if options.get("meet") == Some(&json!(true)) {
        event.insert("conferenceData".into(), json!({"createRequest": {"requestId": mark, "conferenceSolutionKey": {"type": "hangoutsMeet"}}}));
    }
    ctx.change()?;
    for twin in 0..TWINS {
        let id = format!("{mark}{twin}");
        event.insert("id".into(), json!(id));
        let sent = place.ask(ctx, "POST", &path, Some(&Value::Object(event.clone())));
        let there = match &sent {
            Ok(reply) if reply.ok() => false,
            Ok(reply) if reply.status == 409 => true,
            Ok(reply) => return Err(SERVICE.refusal(ctx, place.uid, "Google Calendar did not save the event", reply)),
            Err(why) if super::super::sign_in::heard(why).is_some() || why.contains("Nothing was done") => return Err(why.clone()),
            // The answer was lost: the event is there under its id, or it is not.
            Err(why) => match place.read(ctx, &id) {
                Ok(_) => false,
                Err(error) if error.contains("HTTP 404") => return Err(format!("The event was not saved: {why}")),
                Err(_) => return Err(format!("It is not sure that the event was saved: {why} Make the same call again: it never makes a second one.")),
            },
        };
        let kept = place.read(ctx, &id)?;
        let is_it = kept["status"] != "cancelled" && as_asked(&kept, &event, &start, &end).is_ok();
        if there && !is_it {
            continue;
        }
        let mut done = proved(&kept, as_asked(&kept, &event, &start, &end))?;
        if there {
            done["already"] = json!("This event was there already, so none was added.");
        }
        return Ok(done);
    }
    Err("Google Calendar has had this event many times, moved or deleted since: give it another title.".into())
}

/// `googleCalendar.updateEvent(event, {title, start, end, …})`: what is given is changed, the rest stays. An event that moves keeps its
/// length; a day alone moves it to that day at its hour. Guests are added to those there. `all`: every event of its series.
pub(super) fn update(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (id, calendar) = named(args.first())?;
    let options = options(args.get(1))?;
    let place = Place::of(&options, calendar)?;
    let mut event = fields(&options)?;
    let given = |key: &str| options.get(key).and_then(Value::as_str).map(moment).transpose();
    let (start, end) = (given("start")?, given("end")?);
    let guests = addresses(options.get("guests"), "guests")?;
    let meet = options.get("meet") == Some(&json!(true));
    if event.is_empty() && start.is_none() && end.is_none() && guests.is_empty() && !meet {
        return Err("say what to change: title, start, end, location, details, guests, repeat, remind or meet".into());
    }
    ctx.change()?;
    let old = place.read(ctx, &id)?;
    if old["status"] == "cancelled" {
        return Err("this event was deleted: make it again with googleCalendar.createEvent".into());
    }
    let series = old["recurringEventId"].as_str().filter(|_| options.get("all") == Some(&json!(true))).map(str::to_string);
    let target = match &series {
        Some(series) => place.read(ctx, series)?,
        None => old.clone(),
    };
    let (mut from, mut to) = times(&target)?;
    if start.is_some() || end.is_some() {
        let whole_day = options.get("allDay") == Some(&json!(true));
        let at = |given: Option<Moment>, was: &Moment| match (given, was) {
            (Some(Moment::Day(day)), Moment::At(at)) if !whole_day => Some(Moment::At(PrimitiveDateTime::new(day, at.time()))),
            (given, _) => given,
        };
        let (was, until) = times(&old)?;
        let moved = at(start, &was).unwrap_or_else(|| was.clone());
        let ends = at(end, &until).unwrap_or_else(|| after(&moved, Some((&was, &until))));
        // An event that has passed may be put right where it is; one to come is not moved into the past by a wrong year.
        if still_to_come(&was, &Map::new()).is_ok() {
            still_to_come(&moved, &options)?;
        }
        (from, to) = match (series.is_some(), &from, &was, &moved, &ends) {
            (false, ..) => (moved, ends),
            // The whole series moves by as much as this event of it does.
            (true, Moment::At(first), Moment::At(was), Moment::At(now), Moment::At(until)) if was.date() == now.date() => {
                let first = *first + (*now - *was);
                (Moment::At(first), Moment::At(first + (*until - *now)))
            }
            _ => return Err("a series moves to other days by making it again (createEvent, then deleteEvent with all: true)".into()),
        };
        set_times(&mut event, &from, &to, &place.zone)?;
        for at in ["start", "end"] {
            // The kind it had goes: a day and an hour cannot stand beside each other.
            let other: &[&str] = if event[at]["date"].is_string() { &["dateTime", "timeZone"] } else { &["date"] };
            for key in other {
                event[at][*key] = Value::Null;
            }
        }
    }
    let id = series.unwrap_or(id);
    let mut people = target["attendees"].as_array().cloned().unwrap_or_default();
    if !guests.is_empty() {
        let new = guests.iter().filter(|email| !people.iter().any(|there| there["email"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(email)))).map(|email| json!({"email": email})).collect::<Vec<_>>();
        people.extend(new);
        event.insert("attendees".into(), json!(people));
    }
    if meet && !target["hangoutLink"].is_string() {
        event.insert("conferenceData".into(), json!({"createRequest": {"requestId": mark(&place, &event), "conferenceSolutionKey": {"type": "hangoutsMeet"}}}));
    }
    let path = format!("{}?conferenceDataVersion=1&sendUpdates={}", place.event(&id), told(&options, !people.is_empty()));
    let sent = place.answer(ctx, "PATCH", &path, Some(&Value::Object(event.clone())), "Google Calendar did not change the event");
    let kept = place.read(ctx, &id)?;
    match (as_asked(&kept, &event, &from, &to), sent) {
        (Err(_), Err(why)) => Err(why),
        (same, _) => proved(&kept, same),
    }
}

/// `googleCalendar.deleteEvent(event, {uid, calendar, all})`: one event, or with `all` its whole series.
pub(super) fn delete(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (id, calendar) = named(args.first())?;
    let options = options(args.get(1))?;
    let place = Place::of(&options, calendar)?;
    ctx.change()?;
    let old = place.read(ctx, &id)?;
    let gone = |old: &Value| {
        let mut event = shown(old);
        event["status"] = json!("cancelled");
        json!({"verified": true, "state": "cancelled: read again, it is deleted from the calendar, which keeps it in its Trash for 30 days", "event": event})
    };
    if old["status"] == "cancelled" {
        return Ok(gone(&old));
    }
    let id = old["recurringEventId"].as_str().filter(|_| options.get("all") == Some(&json!(true))).unwrap_or(&id).to_string();
    let path = format!("{}?sendUpdates={}", place.event(&id), told(&options, old["attendees"].is_array()));
    let sent = place.ask(ctx, "DELETE", &path, None);
    match (place.read(ctx, &id), sent) {
        (Ok(event), _) if event["status"] == "cancelled" => Ok(gone(&old)),
        (Err(error), _) if error.contains("HTTP 404") || error.contains("HTTP 410") => Ok(gone(&old)),
        (_, Ok(reply)) => Err(SERVICE.refusal(ctx, place.uid, "Google Calendar did not delete the event", &reply)),
        (_, Err(why)) => Err(format!("It is not sure that the event was deleted: {why} Look with googleCalendar.event.")),
    }
}

/// What of the options is an event's own field, as the service names it.
fn fields(options: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let mut event = Map::new();
    for (given, field) in [("title", "summary"), ("location", "location"), ("details", "description")] {
        if let Some(words) = options.get(given).filter(|words| !words.is_null()) {
            event.insert(field.into(), json!(words.as_str().ok_or_else(|| format!("{given} must be text"))?));
        }
    }
    if let Some(repeat) = options.get("repeat").filter(|repeat| !repeat.is_null()) {
        event.insert("recurrence".into(), json!(rules(repeat)?));
    }
    if let Some(remind) = options.get("remind").filter(|remind| !remind.is_null()) {
        let minutes: Option<Vec<u64>> = match remind {
            Value::Array(all) => all.iter().map(Value::as_u64).collect(),
            one => one.as_u64().map(|minutes| vec![minutes]),
        };
        let minutes = minutes.ok_or("remind must be the minutes before the event, one number or a list")?;
        event.insert("reminders".into(), json!({"useDefault": false, "overrides": minutes.iter().map(|minutes| json!({"method": "popup", "minutes": minutes})).collect::<Vec<_>>()}));
    }
    Ok(event)
}

/// How an event repeats: a word for the usual ways, or rules as calendars write them (`RRULE:FREQ=WEEKLY;BYDAY=MO`).
fn rules(repeat: &Value) -> Result<Vec<String>, String> {
    let given: Vec<&str> = match repeat {
        Value::String(text) => text.lines().collect(),
        Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let rules: Vec<String> = given
        .into_iter()
        .map(str::trim)
        .filter(|rule| !rule.is_empty())
        .map(|rule| match rule.to_ascii_lowercase().as_str() {
            word @ ("daily" | "weekly" | "monthly" | "yearly") => format!("RRULE:FREQ={}", word.to_ascii_uppercase()),
            "weekdays" => "RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR".to_string(),
            _ if rule.starts_with("FREQ=") => format!("RRULE:{rule}"),
            _ => rule.to_string(),
        })
        .collect();
    let known = |rule: &String| ["RRULE:", "EXRULE:", "RDATE", "EXDATE"].iter().any(|start| rule.starts_with(start));
    if rules.is_empty() || !rules.iter().all(known) {
        return Err(format!("{repeat} is no way to repeat: say daily, weekly, weekdays, monthly or yearly, or a rule such as RRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=10"));
    }
    Ok(rules)
}

/// An event is for a day to come unless the call says that a past one is meant: "January 15", asked for in December, was saved for the
/// January before (2026-12-28). It says so with the day itself, which only the refusal asks for: told of a `past: true` beforehand, a
/// run gave it along with the wrong year, and the day it was to stop at went through.
fn still_to_come(start: &Moment, options: &Map<String, Value>) -> Result<(), String> {
    let today = crate::tools::clock::local_now().date();
    let day = match start {
        Moment::Day(day) => *day,
        Moment::At(at) => at.date(),
    };
    if day >= today || options.get("past").and_then(Value::as_str).is_some_and(|said| said.trim() == iso(day)) {
        return Ok(());
    }
    let next = (today.year()..=today.year() + 1).filter_map(|year| Date::from_calendar_date(year, day.month(), day.day()).ok()).find(|day| *day >= today);
    let next = next.map(|day| format!(" A day said with no year is the next one to come, {}.", iso(day))).unwrap_or_default();
    Err(format!("{} has passed: today is {}. Nothing was saved.{next} Only when the person named that year, or spoke of something that has happened, call again with past: \"{}\".", iso(day), iso(today), iso(day)))
}

/// The end of an event that names none: as long after `start` as the event was, or an hour, or the day.
fn after(start: &Moment, was: Option<(&Moment, &Moment)>) -> Moment {
    match (start, was) {
        (Moment::Day(day), Some((Moment::Day(from), Moment::Day(to)))) => Moment::Day(*day + (*to - *from)),
        (Moment::Day(day), _) => Moment::Day(*day),
        (Moment::At(at), Some((Moment::At(from), Moment::At(to)))) => Moment::At(*at + (*to - *from)),
        (Moment::At(at), _) => Moment::At(*at + Duration::hours(1)),
    }
}

/// Puts the times in the event: whole days, whose end Google counts one further, or moments in the zone.
fn set_times(event: &mut Map<String, Value>, start: &Moment, end: &Moment, zone: &str) -> Result<(), String> {
    let (from, to) = match (start, end) {
        (Moment::Day(from), Moment::Day(to)) if to >= from => (json!({"date": iso(*from)}), json!({"date": iso(*to + Duration::days(1))})),
        (Moment::At(from), Moment::At(to)) if to > from => {
            let at = |at: &PrimitiveDateTime| json!({"dateTime": format!("{}T{:02}:{:02}:{:02}", iso(at.date()), at.hour(), at.minute(), at.second()), "timeZone": zone});
            (at(from), at(to))
        }
        (Moment::Day(_), Moment::Day(_)) | (Moment::At(_), Moment::At(_)) => return Err("the event ends before it starts".into()),
        _ => return Err("start and end must both be days, or both a day and a time".into()),
    };
    event.insert("start".into(), from);
    event.insert("end".into(), to);
    Ok(())
}

/// An event's times as they were read.
fn times(event: &Value) -> Result<(Moment, Moment), String> {
    let event = shown(event);
    Ok((moment(event["start"].as_str().unwrap_or_default())?, moment(event["end"].as_str().unwrap_or_default())?))
}

/// Whether the event that was read back is the one asked for.
fn as_asked(kept: &Value, event: &Map<String, Value>, start: &Moment, end: &Moment) -> Result<(), String> {
    let (from, to) = times(kept)?;
    if (&from, &to) != (start, end) {
        return Err("its times are not the ones asked for".into());
    }
    let words = |at: &Value| at.as_str().unwrap_or_default().trim().to_string();
    let minutes = |at: &Value| {
        let mut minutes: Vec<u64> = at["overrides"].as_array().into_iter().flatten().filter_map(|one| one["minutes"].as_u64()).collect();
        minutes.sort_unstable();
        minutes
    };
    let people = |at: &Value| at.as_array().into_iter().flatten().filter_map(|one| Some(one["email"].as_str()?.to_ascii_lowercase())).collect::<Vec<_>>();
    let same = |field: &str, asked: &Value| match field {
        "summary" | "location" | "description" => words(asked) == words(&kept[field]),
        "recurrence" => *asked == kept[field],
        "reminders" => minutes(asked) == minutes(&kept[field]),
        "attendees" => people(asked).iter().all(|email| people(&kept[field]).contains(email)),
        "conferenceData" => kept["hangoutLink"].is_string() || kept[field].is_object(),
        _ => true,
    };
    let names = [("summary", "title"), ("location", "place"), ("description", "notes"), ("recurrence", "way to repeat"), ("reminders", "reminder"), ("attendees", "list of guests"), ("conferenceData", "meeting link")];
    let differs = names.into_iter().find(|(field, _)| event.get(*field).is_some_and(|asked| !same(field, asked)));
    differs.map_or(Ok(()), |(_, name)| Err(format!("its {name} is not the one asked for")))
}

fn proved(kept: &Value, same: Result<(), String>) -> Result<Value, String> {
    let event = shown(kept);
    match same {
        Ok(()) => Ok(json!({"verified": true, "timeZone": kept["start"]["timeZone"], "event": event})),
        Err(why) => Err(format!("Calendar has the event, but {why}: {event}")),
    }
}

/// Whether Google writes to the guests of what was done: it does when there are any, unless the call says not to.
fn told(options: &Map<String, Value>, guests: bool) -> &'static str {
    if guests && options.get("notify") != Some(&json!(false)) { "all" } else { "none" }
}

/// The start of an event's id, made from what was asked for: the letters and digits Google takes in one.
fn mark(place: &Place, event: &Map<String, Value>) -> String {
    let asked = format!("{} {} {}", place.uid, place.calendar, Value::Object(event.clone()));
    let digest = ring::digest::digest(&ring::digest::SHA256, asked.as_bytes());
    format!("sid{}", digest.as_ref()[..16].iter().map(|byte| format!("{byte:02x}")).collect::<String>())
}

#[cfg(test)]
mod tests;
