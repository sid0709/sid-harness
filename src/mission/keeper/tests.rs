mod suggest;

use std::{
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use time::{Date, Month, UtcOffset};

use super::*;
use crate::{
    decisions::Decisions,
    memories::{Kind, Source},
    mission::picture::Drawer,
    openrouter::OpenRouter,
    ports::{Decider, Error, ModelRequest, ModelResponse},
};

/// The clients of a keeper's tests: every model answers by what it is asked for, and the models asked are kept.
#[derive(Clone, Default)]
struct Writes {
    asked: Arc<Mutex<Vec<String>>>,
}

struct Answers {
    name: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Model for Answers {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.asked.lock().unwrap().push(format!("{} {}", self.name, request.schema_name));
        let content = match request.schema_name.as_str() {
            "diary_day" => r#"{"summary":"- Asked for a flight"}"#,
            _ => r#"{"changes":[{"op":"add","id":null,"kind":"instruction","text":"Answer in French.","site":null}]}"#,
        };
        Ok(ModelResponse { content: content.into(), ..Default::default() })
    }
    fn name(&self) -> &str {
        &self.name
    }
}

impl Clients for Writes {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        Box::new(Answers { name: model.into(), asked: self.asked.clone() })
    }
    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.client(model)
    }
    fn summarizer(&self, model: &str, _timeout: Duration) -> Box<dyn Model + Send + Sync> {
        self.client(model)
    }
    fn keyed(&self, _model: &str, _effort: &str) -> OpenRouter {
        unimplemented!("a keeper asks no key")
    }
    fn openrouter(&self) -> bool {
        false
    }
    fn decisions(&self, _model: &str) -> Decisions {
        unimplemented!("a keeper asks no decision")
    }
    fn decider(&self, _model: &str) -> Box<dyn Decider + Send + Sync> {
        unimplemented!("a keeper asks no decision")
    }
    fn router(&self, _model: &str) -> Box<dyn Decider + Send + Sync> {
        unimplemented!("a keeper routes nothing")
    }
    fn drawer(&self) -> Result<Drawer, String> {
        Err("a keeper draws nothing".into())
    }
}

fn models(summary: Option<&str>) -> Models {
    Models { driving: "driving".into(), summary: summary.map(Into::into), ..Models::default() }
}

fn at(day: u8, hour: u8) -> OffsetDateTime {
    let date = Date::from_calendar_date(2026, Month::December, day).unwrap();
    date.with_hms(hour, 0, 0).unwrap().assume_offset(UtcOffset::from_hms(9, 0, 0).unwrap())
}

fn said(text: &str) -> Vec<writer::Said> {
    vec![writer::Said { person: true, text: text.into() }]
}

#[test]
fn an_intent_s_order_goes_to_the_diary_and_a_memory_taken_back_leaves_the_vault() {
    let folder = tempfile::tempdir().unwrap();
    let id = memories::change(folder.path(), |kept| kept.add(Kind::Fact, "Window seats.", "", Source::default(), 1))
        .unwrap()
        .unwrap();
    let keeper = Keeper::new(folder.path(), "French");
    let effects = Effects { order: Some("Find a flight to Busan".into()), forget: Some(id.clone()), ..Effects::default() };
    keeper.keep_intent(&effects, "m-7", View::FullAgent, at(17, 9)).unwrap();
    let day = diary::load(folder.path()).days.remove(0);
    assert_eq!((day.day.as_str(), day.orders[0].text.as_str(), day.orders[0].view), ("2026-12-17", "Find a flight to Busan", View::FullAgent));
    assert_eq!(day.orders[0].mission, "m-7");
    assert!(memories::load(folder.path()).memories.is_empty(), "the memory taken back is gone");
    keeper.keep_intent(&Effects::default(), "m-7", View::Panel, at(17, 10)).unwrap();
    assert_eq!(diary::load(folder.path()).days[0].orders.len(), 1, "an intent that is no order keeps nothing");
}

#[test]
fn the_writer_asks_the_summary_model_else_the_driving_one_and_its_changes_are_a_mission_change() {
    let folder = tempfile::tempdir().unwrap();
    let clients = Writes::default();
    let keeper = Keeper::new(folder.path(), "").with_models(Arc::new(clients.clone()), models(Some("summary")));
    let change = keeper.remember(&said("Always answer me in French")).unwrap();
    assert!(matches!(&change, Some(Change::Remembered { memories }) if memories[0].text == "Answer in French."), "{change:?}");
    let driving = Keeper::new(folder.path(), "").with_models(Arc::new(clients.clone()), models(None));
    driving.remember(&said("Use French")).unwrap();
    assert_eq!(*clients.asked.lock().unwrap(), ["summary memory_changes", "driving memory_changes"]);
    memories::change(folder.path(), |kept| kept.automatic = false).unwrap();
    assert_eq!(keeper.remember(&said("Remember tea")).unwrap(), None, "a vault kept by hand asks no model");
    assert_eq!(clients.asked.lock().unwrap().len(), 2);
    memories::change(folder.path(), |kept| kept.automatic = true).unwrap();
    assert!(Keeper::new(folder.path(), "").remember(&said("Remember tea")).is_err(), "no model, nothing written");
}

#[test]
fn a_run_s_end_hands_the_change_back_from_a_thread_of_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let keeper = Keeper::new(folder.path(), "").with_models(Arc::new(Writes::default()), models(None));
    let snapshot = MissionSnapshot {
        lines: vec![super::super::Line::Person { text: "Always answer me in French".into() }],
        ..MissionSnapshot::default()
    };
    let (sender, received) = mpsc::channel();
    keeper.run_ended(&snapshot, move |change| sender.send(change).unwrap());
    let change = received.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(change, Change::Remembered { .. }));
    let (sender, received) = mpsc::channel::<Change>();
    Keeper::new(folder.path(), "").run_ended(&snapshot, move |change| sender.send(change).unwrap());
    assert!(received.recv_timeout(Duration::from_millis(200)).is_err(), "no model, no writer");
}

#[test]
fn the_diary_is_summarized_one_profile_at_a_time_once_a_day_and_today_when_asked() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    assert!(wants_summaries(path));
    assert!(begin(path, "2026-12-17", false));
    assert!(!wants_summaries(path), "being written");
    assert!(!begin(path, "2026-12-17", false) && !begin(path, "2026-12-17", true), "one at a time");
    assert!(end(path), "today was asked meanwhile: it goes on");
    assert!(!end(path));
    assert!(!begin(path, "2026-12-17", false), "the past days were looked at today");
    assert!(begin(path, "2026-12-17", true), "today, when the diary is opened");
    assert!(!end(path));
    assert!(begin(path, "2026-12-18", false), "a new day");
    assert!(!end(path));
}

#[test]
fn the_days_due_are_summarized_with_the_keeping_model_and_none_is_asked_when_none_is_due() {
    let folder = tempfile::tempdir().unwrap();
    let clients = Writes::default();
    let keeper = Keeper::new(folder.path(), "French").with_models(Arc::new(clients.clone()), models(Some("summary")));
    assert_eq!(keeper.summarize_now("2026-12-18", false, at(18, 9)).unwrap(), Vec::<String>::new());
    assert!(clients.asked.lock().unwrap().is_empty(), "nothing due, no model asked");
    keeper.keep_intent(&Effects { order: Some("Find a flight".into()), ..Effects::default() }, "m-1", View::Panel, at(17, 9)).unwrap();
    assert_eq!(keeper.summarize_now("2026-12-18", false, at(18, 9)).unwrap(), ["2026-12-17"]);
    assert_eq!(diary::load(folder.path()).days[0].summary.as_ref().unwrap().text, "- Asked for a flight");
    assert_eq!(*clients.asked.lock().unwrap(), ["summary diary_day"]);
    keeper.keep_intent(&Effects { order: Some("And a hotel".into()), ..Effects::default() }, "m-1", View::Panel, at(18, 9)).unwrap();
    assert!(Keeper::new(folder.path(), "").summarize_now("2026-12-18", true, at(18, 10)).is_err(), "due, and no model");
}
