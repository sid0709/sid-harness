use std::cell::RefCell;
use std::collections::BTreeMap;

use time::{Date, Month, UtcOffset};

use super::*;
use crate::ports::{Error, ErrorKind, Model, ModelRequest, ModelResponse};

/// A moment on a clock nine hours ahead of UTC, as in Seoul.
fn at(day: u8, hour: u8, minute: u8, second: u8) -> OffsetDateTime {
    let date = Date::from_calendar_date(2026, Month::December, day).unwrap();
    date.with_hms(hour, minute, second).unwrap().assume_offset(UtcOffset::from_hms(9, 0, 0).unwrap())
}

fn order<'a>(text: &'a str, at: OffsetDateTime) -> NewOrder<'a> {
    NewOrder { text, view: View::Panel, mission: "m-1", at }
}

fn day(name: &str, orders: usize, summarized: Option<usize>) -> Day {
    Day {
        day: name.into(),
        orders: (0..orders).map(|n| Order { time: format!("09:{n:02}"), text: format!("order {n} of {name}"), ..Order::default() }).collect(),
        summary: summarized.map(|orders| Summary { text: "- earlier".into(), orders, made_ms: 1 }),
    }
}

/// A model that writes what it is given to write, and keeps what it was asked.
struct Writes {
    reply: String,
    asked: RefCell<Vec<ModelRequest>>,
}

impl Writes {
    fn new(reply: &str) -> Self {
        Writes { reply: reply.into(), asked: RefCell::new(Vec::new()) }
    }
}

impl Model for Writes {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.asked.borrow_mut().push(request);
        if self.reply.is_empty() {
            return Err(Error::new(ErrorKind::Transport, "offline"));
        }
        Ok(ModelResponse { content: self.reply.clone(), ..Default::default() })
    }

    fn name(&self) -> &str {
        "writes"
    }
}

#[test]
fn an_order_is_kept_on_its_day_with_its_time_and_without_what_looks_like_a_secret() {
    let folder = tempfile::tempdir().unwrap();
    let secrets = Secrets::default();
    secrets.set(BTreeMap::from([("door".to_owned(), "hunter22x".to_owned())]));
    let first = at(17, 9, 41, 7);
    let kept = record(folder.path(), order("  Pay with 4242 4242 4242 4242, the code is hunter22x  ", first), &secrets).unwrap().unwrap();
    assert_eq!(kept.text, "Pay with [redacted], the code is [private]");
    assert_eq!((kept.time.as_str(), kept.mission.as_str(), kept.at_ms), ("09:41", "m-1", 1_797_468_067_000));
    let later = at(17, 23, 59, 0);
    record(folder.path(), NewOrder { view: View::FullAgent, ..order("Find a flight to Busan", later) }, &Secrets::default()).unwrap();
    // A moment's day is the person's: 00:30 on the 18th in Seoul is still the 17th in UTC, and is kept on the 18th.
    record(folder.path(), order("Book the dentist", at(18, 0, 30, 0)), &Secrets::default()).unwrap();
    let diary = load(folder.path());
    assert_eq!(diary.days.iter().map(|day| day.day.as_str()).collect::<Vec<_>>(), ["2026-12-17", "2026-12-18"]);
    assert_eq!(diary.days[0].orders[1].view, View::FullAgent);
    let text = std::fs::read_to_string(path(folder.path())).unwrap();
    assert!(!text.contains("4242") && !text.contains("hunter22x"), "{text}");
}

#[test]
fn empty_words_are_no_order_and_a_full_day_keeps_its_first_orders() {
    let folder = tempfile::tempdir().unwrap();
    let when = at(17, 10, 0, 0);
    assert_eq!(record(folder.path(), order(" \n ", when), &Secrets::default()).unwrap(), None);
    assert!(!path(folder.path()).exists(), "nothing was written");
    let mut diary = Diary::default();
    for n in 0..DAY_ORDERS {
        assert!(diary.add("2026-12-17".into(), Order { text: format!("order {n}"), ..Order::default() }));
    }
    assert!(!diary.add("2026-12-17".into(), Order { text: "one too many".into(), ..Order::default() }));
    assert!(diary.add("2026-12-16".into(), Order { text: "a day before".into(), ..Order::default() }));
    assert_eq!(diary.days[0].day, "2026-12-16", "the days stay in order");
    assert_eq!(clean(&"word ".repeat(2_000), &Secrets::default()).chars().count(), ORDER_CHARS);
}

#[test]
fn the_days_due_are_the_earlier_ones_with_orders_not_summarized_and_today_when_the_diary_is_opened() {
    let diary = Diary {
        days: vec![
            day("2026-12-14", 3, Some(3)),
            day("2026-12-15", 2, Some(1)),
            day("2026-12-16", 4, None),
            day("2026-12-17", 1, None),
        ],
    };
    assert_eq!(diary.due("2026-12-17", false), ["2026-12-15", "2026-12-16"]);
    assert_eq!(diary.due("2026-12-17", true), ["2026-12-15", "2026-12-16", "2026-12-17"]);
    assert!(!diary.day("2026-12-14").unwrap().stale() && diary.day("2026-12-15").unwrap().stale());
    assert!(Diary::default().due("2026-12-17", true).is_empty());
}

#[test]
fn a_summary_is_written_from_that_day_s_orders_alone_in_the_person_s_language_and_cleaned() {
    let model = Writes::new(
        r#"{"summary":"- Asked for flights to Busan\n\n- Asked to pay with 4111 1111 1111 1111\n- c\n- d\n- e\n- f\n- g\n- h\n- i"}"#,
    );
    let written = write_summary(&model, &day("2026-12-16", 2, None), "Korean").unwrap();
    let lines: Vec<&str> = written.lines().collect();
    assert_eq!(lines.len(), SUMMARY_LINES);
    assert_eq!(lines[..2], ["- Asked for flights to Busan", "- Asked to pay with [redacted]"]);
    let asked = model.asked.borrow();
    assert_eq!(asked[0].schema_name, SCHEMA_NAME);
    assert!(asked[0].messages[0].text.contains("Write in Korean.") && asked[0].messages[0].text.contains("at most 8 lines"));
    assert_eq!(asked[0].messages[1].text, "The orders of 2026-12-16:\n- 09:00 order 0 of 2026-12-16\n- 09:01 order 1 of 2026-12-16\n");
    drop(asked);
    let unnamed = Writes::new(r#"{"summary":"- x"}"#);
    write_summary(&unnamed, &day("2026-12-16", 1, None), " ").unwrap();
    assert!(unnamed.asked.borrow()[0].messages[0].text.contains("in the language the orders are written in"));
}

#[test]
fn a_reply_that_is_not_a_summary_is_an_error() {
    for reply in [r#"{"summary":"  \n "}"#, "I cannot.", ""] {
        assert!(write_summary(&Writes::new(reply), &day("2026-12-16", 1, None), "").is_err(), "{reply:?}");
    }
}

#[test]
fn the_due_days_are_summarized_and_kept_and_a_deleted_day_stays_deleted() {
    let folder = tempfile::tempdir().unwrap();
    for (text, at) in [
        ("Find a flight", at(15, 9, 0, 0)),
        ("Book the dentist", at(16, 9, 0, 0)),
        ("Read my mail", at(17, 9, 0, 0)),
    ] {
        record(folder.path(), order(text, at), &Secrets::default()).unwrap();
    }
    let model = Writes::new(r#"{"summary":"- asked"}"#);
    let done = summarize_due(folder.path(), &model, "", "2026-12-17", false, 7).unwrap();
    assert_eq!(done, ["2026-12-15", "2026-12-16"]);
    let diary = load(folder.path());
    assert_eq!(diary.days[0].summary, Some(Summary { text: "- asked".into(), orders: 1, made_ms: 7 }));
    assert!(diary.days[2].summary.is_none(), "today waits for the diary to be opened");
    assert!(summarize_due(folder.path(), &model, "", "2026-12-17", false, 8).unwrap().is_empty(), "nothing is due twice");
    // A day given an order after its summary is due again.
    record(folder.path(), order("And a hotel", at(16, 21, 0, 0)), &Secrets::default()).unwrap();
    assert_eq!(load(folder.path()).due("2026-12-17", false), ["2026-12-16"]);
    delete_day(folder.path(), "2026-12-16").unwrap();
    assert!(!keep_summary(folder.path(), "2026-12-16", Summary::default()).unwrap(), "a deleted day is not brought back");
    assert_eq!(load(folder.path()).days.len(), 2);
    let failing = Writes::new("");
    let failed = summarize_due(folder.path(), &failing, "", "2026-12-18", false, 9).unwrap_err();
    assert!(failed.contains("2026-12-17") && failed.contains("offline"), "{failed}");
}
