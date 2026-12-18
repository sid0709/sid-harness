//! The next days of the person's Google calendars, for the Full Agent's Today rail
//! (`mission::agenda`): each signed-in Google account's own calendar, read through the calendar
//! skill with the browser's sign-in and no page (`skillset::google_calendar::upcoming`), its rows
//! made events. The agenda a calendar serves for embedding gives the time an event starts and not
//! when it ends: a timed event is given an hour, a day's event the whole day.

use serde_json::Value;
use time::{Date, Duration, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use super::Port;
use super::check::Fetching;
use crate::mission::agenda::{Event, HORIZON_MS};
use crate::skillset::google_calendar;

/// The calendars as the rail shows them: whether one is there to read, and its events by when
/// they start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Calendars {
    pub connected: bool,
    pub events: Vec<Event>,
}

/// The events of the next [`HORIZON_MS`] of every Google account signed in, when the calendar
/// skill is among the skills `on`; `offset` is the computer's.
pub fn agenda(port: &mut dyn Port, on: &[String], offset: UtcOffset) -> Result<Calendars, String> {
    if !on.iter().any(|name| name == google_calendar::SKILL.name) {
        return Ok(Calendars::default());
    }
    let (zone, offset) = zone_of(offset);
    let now = OffsetDateTime::now_utc().to_offset(offset);
    let horizon = Duration::milliseconds(i64::try_from(HORIZON_MS).unwrap_or(i64::MAX));
    let read = google_calendar::upcoming(&mut Fetching(port), now.date(), (now + horizon).date(), &zone)?;
    let Some(accounts) = read else {
        return Ok(Calendars::default());
    };
    let mut events: Vec<Event> = accounts
        .iter()
        .flat_map(|(uid, rows)| rows.iter().filter_map(move |row| event_of(*uid, row, offset)))
        .collect();
    events.sort_by_key(|event| event.starts_ms);
    Ok(Calendars { connected: true, events })
}

/// The zone the agenda is asked in, and the offset its times are read with: the computer's offset
/// as a zone Calendar knows (`Etc/GMT-9` for nine hours ahead: the sign is the other way round in
/// those names), or UTC when the offset is not whole hours.
fn zone_of(offset: UtcOffset) -> (String, UtcOffset) {
    match (offset.whole_hours(), offset.minutes_past_hour()) {
        (0, 0) => ("UTC".to_string(), UtcOffset::UTC),
        (hours, 0) => (format!("Etc/GMT{:+}", -hours), offset),
        _ => ("UTC".to_string(), UtcOffset::UTC),
    }
}

/// An event of the agenda's row `{date, time, allDay, title, url}`, told by its account.
fn event_of(uid: u64, row: &Value, offset: UtcOffset) -> Option<Event> {
    let date = date_of(row["date"].as_str()?)?;
    let title = row["title"].as_str().map(str::trim).filter(|title| !title.is_empty()).unwrap_or("(No title)");
    let (start, end, all_day) = match clock_of(row["time"].as_str().unwrap_or_default()) {
        Some(at) => {
            let start = PrimitiveDateTime::new(date, at).assume_offset(offset);
            (start, start + Duration::hours(1), false)
        }
        None => {
            let midnight = PrimitiveDateTime::new(date, Time::MIDNIGHT).assume_offset(offset);
            (midnight, midnight + Duration::days(1), true)
        }
    };
    let eid = row["url"].as_str().and_then(|url| url.split("eid=").nth(1)).map(str::to_owned);
    Some(Event {
        id: format!("{uid}:{}", eid.unwrap_or_else(|| format!("{}:{title}", row["date"].as_str().unwrap_or_default()))),
        title: title.to_owned(),
        starts_ms: ms(start)?,
        ends_ms: ms(end)?,
        all_day,
        place: String::new(),
    })
}

/// `2026-12-24` as a day.
fn date_of(text: &str) -> Option<Date> {
    let mut parts = text.splitn(3, '-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month = Month::try_from(parts.next()?.parse::<u8>().ok()?).ok()?;
    Date::from_calendar_date(year, month, parts.next()?.parse().ok()?).ok()
}

/// The time of day the agenda writes (`10:30am`, `9pm`, `12:15pm`, `14:00`), from its first word:
/// none for an event of whole days, which has no time.
fn clock_of(text: &str) -> Option<Time> {
    let first = text.split(|c: char| c.is_whitespace() || c == '–' || c == '-').find(|word| !word.is_empty())?.to_ascii_lowercase();
    let (digits, afternoon) = match (first.strip_suffix("pm"), first.strip_suffix("am")) {
        (Some(digits), _) => (digits.to_owned(), Some(true)),
        (_, Some(digits)) => (digits.to_owned(), Some(false)),
        _ => (first.clone(), None),
    };
    let (hour, minute) = match digits.split_once(':') {
        Some((hour, minute)) => (hour.parse::<u8>().ok()?, minute.parse::<u8>().ok()?),
        None => (digits.parse::<u8>().ok()?, 0),
    };
    let hour = match afternoon {
        Some(true) if hour < 12 => hour + 12,
        Some(false) if hour == 12 => 0,
        _ => hour,
    };
    Time::from_hms(hour, minute, 0).ok()
}

fn ms(at: OffsetDateTime) -> Option<u64> {
    u64::try_from(at.unix_timestamp_nanos() / 1_000_000).ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_agendas_times_are_read_as_the_clock_writes_them() {
        assert_eq!(clock_of("10:30am"), Time::from_hms(10, 30, 0).ok());
        assert_eq!(clock_of("9pm"), Time::from_hms(21, 0, 0).ok());
        assert_eq!(clock_of("12:15pm"), Time::from_hms(12, 15, 0).ok());
        assert_eq!(clock_of("12am"), Time::from_hms(0, 0, 0).ok());
        assert_eq!(clock_of("14:00"), Time::from_hms(14, 0, 0).ok());
        assert_eq!(clock_of("10am – 11am"), Time::from_hms(10, 0, 0).ok());
        assert_eq!(clock_of(""), None, "a day's event has no time");
        assert_eq!(clock_of("Tomorrow"), None);
    }

    #[test]
    fn a_row_is_an_event_of_its_account_an_hour_long_or_the_whole_day() {
        let seoul = UtcOffset::from_hms(9, 0, 0).unwrap();
        let timed = json!({"date": "2026-12-15", "time": "3pm", "title": "Design review", "url": "https://calendar.google.com/calendar/event?eid=abc"});
        let event = event_of(1, &timed, seoul).unwrap();
        // 15:00 in Seoul is 06:00 UTC.
        assert_eq!(event.starts_ms, 1_797_314_400_000);
        assert_eq!(event.ends_ms - event.starts_ms, 60 * 60 * 1000);
        assert_eq!((event.id.as_str(), event.all_day), ("1:abc", false));
        let day = json!({"date": "2026-12-16", "time": "", "title": " "});
        let event = event_of(0, &day, seoul).unwrap();
        // The 16th begins at midnight in Seoul: 15:00 UTC on the 15th.
        assert_eq!(event.starts_ms, 1_797_346_800_000);
        assert_eq!(event.ends_ms - event.starts_ms, 24 * 60 * 60 * 1000);
        assert!(event.all_day);
        assert_eq!(event.title, "(No title)");
        assert!(event_of(0, &json!({"time": "3pm"}), seoul).is_none(), "no day, no event");
    }

    #[test]
    fn the_zone_is_the_computers_offset_when_it_is_whole_hours() {
        assert_eq!(zone_of(UtcOffset::from_hms(9, 0, 0).unwrap()).0, "Etc/GMT-9");
        assert_eq!(zone_of(UtcOffset::from_hms(-5, 0, 0).unwrap()).0, "Etc/GMT+5");
        assert_eq!(zone_of(UtcOffset::from_hms(5, 30, 0).unwrap()), ("UTC".to_string(), UtcOffset::UTC));
        assert_eq!(zone_of(UtcOffset::UTC).0, "UTC");
    }
}
