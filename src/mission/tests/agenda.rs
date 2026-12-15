//! The Today rail (`agenda.rs`): what waits for the person, oldest first, across missions and scheduled runs; what
//! works, newest first; what comes up in the next two days, by time; and every scheduled task, the next to run first
//! and the paused last.

use super::{Script, choice, decision, detail, plain};
use crate::mission::{
    Change, MissionSnapshot,
    agenda::{Approval, Event, Feed, HORIZON_MS, Item, Kind, LastHow, Reminder, Section, Source, Task, TaskRun, today},
};

const NOW: u64 = 10_000_000_000;
const HOUR: u64 = 60 * 60 * 1000;

/// A mission whose first change comes a second after `start`.
fn from(start: u64) -> Script {
    let mut script = Script::new();
    script.at_ms = start;
    script
}

fn task(id: &str, title: &str, next_ms: Option<u64>) -> Task {
    Task { id: id.into(), title: title.into(), when: "Every day at 8:00".into(), next_ms, ..Task::default() }
}

fn event(id: &str, starts_ms: u64, ends_ms: u64) -> Event {
    Event { id: id.into(), title: format!("Event {id}"), starts_ms, ends_ms, place: "Room 2".into(), ..Event::default() }
}

fn in_section(items: &[Item], section: Section) -> Vec<&Item> {
    items.iter().filter(|item| item.section == section).collect()
}

fn titles(items: &[&Item]) -> Vec<String> {
    items.iter().map(|item| item.title.clone()).collect()
}

#[test]
fn the_sections_come_in_order_and_what_waits_longest_for_the_person_comes_first_across_missions_and_scheduled_runs() {
    let mut later = from(NOW - 2 * HOUR);
    later.begun("Book the dentist").asked(plain("q1", "Which day suits you?"));
    let mut earlier = from(NOW - 5 * HOUR);
    earlier.begun("Pay the phone bill").asked(decision("q1"));
    let mut working = from(NOW - HOUR);
    working.begun("Find a flight to Jeju").change(Change::Step { text: "Opening the airline's site".into() });
    let mut idle = from(NOW - 6 * HOUR);
    idle.begun("Say hello").change(Change::Finished { answered: true, text: "Hello!".into(), sources: Vec::new() });
    let missions = [("later", &later.mission), ("earlier", &earlier.mission), ("working", &working.mission), ("idle", &idle.mission)];
    let mut weather = task("weather", "Weather", Some(NOW + HOUR));
    weather.running = Some(TaskRun { run: "weather@1".into(), since_ms: NOW - 3 * HOUR, step: "Reading the forecast".into() });
    let feed = Feed {
        tasks: vec![weather],
        approvals: vec![Approval {
            id: "a1".into(),
            task: "news".into(),
            title: "News".into(),
            what: "Click Subscribe".into(),
            asked_ms: NOW - 3 * HOUR,
        }],
        events: Vec::new(),
        reminders: Vec::new(),
    };

    let items = today(missions, &feed, NOW);

    let sections: Vec<Section> = items.iter().map(|item| item.section).collect();
    let mut sorted = sections.clone();
    sorted.sort();
    assert_eq!(sections, sorted, "the sections come in their order");
    assert_eq!(titles(&in_section(&items, Section::NeedsYou)), ["Pay the phone bill", "News", "Book the dentist"]);
    let needs = in_section(&items, Section::NeedsYou);
    assert_eq!(needs[0].kind, Kind::Approval);
    assert_eq!(needs[0].source, Source::Mission { id: "earlier".into() });
    assert_eq!(needs[1].source, Source::Approval { id: "a1".into(), task: "news".into() });
    assert_eq!(needs[1].detail, "Click Subscribe");
    assert_eq!((needs[2].kind.clone(), needs[2].detail.as_str()), (Kind::Question, "Which day suits you?"));
    // The newest work first: the mission began an hour ago, the task's run three.
    let running = in_section(&items, Section::Running);
    assert_eq!(titles(&running), ["Find a flight to Jeju", "Weather"]);
    assert_eq!(running[0].detail, "Opening the airline's site");
    assert_eq!(running[1].source, Source::TaskRun { task: "weather".into(), run: "weather@1".into() });
    assert_eq!(titles(&in_section(&items, Section::Upcoming)), ["Weather"]);
    assert_eq!(titles(&in_section(&items, Section::Routines)), ["Weather"]);
    // A mission whose run ended with nothing open is not on the rail.
    assert!(!items.iter().any(|item| item.source == Source::Mission { id: "idle".into() }));
}

#[test]
fn a_mission_is_one_line_with_the_oldest_thing_it_waits_for_and_how_many_more() {
    let mut asking = from(NOW - HOUR);
    asking.begun("Book a table").asked(choice("q1")).asked(detail("q2", "phone number", false));
    let mut handed = from(NOW - HOUR);
    handed.begun("Sign in to the bank").change(Change::Handoff { message: "Please sign in on the page.".into() });

    let items = today([("asking", &asking.mission), ("handed", &handed.mission)], &Feed::default(), NOW);

    assert_eq!(items.len(), 2);
    let asking = items.iter().find(|item| item.source == Source::Mission { id: "asking".into() }).unwrap();
    assert_eq!(asking.kind, Kind::Question);
    assert_eq!(asking.detail, "Which slot should I book?");
    assert_eq!(asking.more, 1);
    let handed = items.iter().find(|item| item.source == Source::Mission { id: "handed".into() }).unwrap();
    assert_eq!((handed.kind.clone(), handed.detail.as_str()), (Kind::Handoff, "Please sign in on the page."));
}

#[test]
fn what_still_waits_after_its_run_ended_stays_and_a_blank_mission_is_not_listed() {
    let mut kept_detail = from(NOW - HOUR);
    kept_detail
        .begun("Order the gift")
        .asked(detail("q1", "address", false))
        .asked(plain("q2", "Gift wrap?"))
        .change(Change::Finished { answered: false, text: "I need your address.".into(), sources: Vec::new() });
    let mut fact = from(NOW - HOUR);
    fact.begun("Renew the passport")
        .change(Change::Fact { question: "Are you a citizen?".into() })
        .change(Change::Finished { answered: false, text: "Tell me first.".into(), sources: Vec::new() });
    let blank = MissionSnapshot::default();

    let items = today([("detail", &kept_detail.mission), ("fact", &fact.mission), ("blank", &blank)], &Feed::default(), NOW);

    // The plain question closed with its run; the question for a detail stays, and so does the yes-or-no one.
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|item| item.section == Section::NeedsYou));
    let detail = items.iter().find(|item| item.source == Source::Mission { id: "detail".into() }).unwrap();
    assert_eq!((detail.kind.clone(), detail.more), (Kind::Detail, 0));
    let fact = items.iter().find(|item| item.source == Source::Mission { id: "fact".into() }).unwrap();
    assert_eq!((fact.kind.clone(), fact.detail.as_str()), (Kind::Fact, "Are you a citizen?"));
}

#[test]
fn work_shows_what_holds_it_up_or_else_its_last_step() {
    let mut held = from(NOW - 2 * HOUR);
    held.begun("Compare the prices")
        .change(Change::Step { text: "Reading the page".into() })
        .change(Change::Status { status: Some("Waiting for the model · 12 s".into()) });
    let mut stepping = from(NOW - HOUR);
    stepping
        .begun("Find the opening hours")
        .change(Change::Step { text: "Opening the library's site".into() })
        .change(Change::Note { text: "The site has a hours page".into(), detail: String::new() })
        .change(Change::Step { text: "Reading the hours".into() });

    let items = today([("held", &held.mission), ("stepping", &stepping.mission)], &Feed::default(), NOW);

    assert_eq!(titles(&items.iter().collect::<Vec<_>>()), ["Find the opening hours", "Compare the prices"]);
    assert_eq!(items[0].detail, "Reading the hours");
    assert_eq!(items[1].detail, "Waiting for the model · 12 s");
    assert_eq!(items[1].at_ms, held.mission.started_at_ms);
}

#[test]
fn upcoming_has_the_next_two_days_by_time_with_an_event_that_goes_on_first() {
    let feed = Feed {
        tasks: vec![
            task("soon", "Weather", Some(NOW + 2 * HOUR)),
            task("far", "Monthly report", Some(NOW + HORIZON_MS + HOUR)),
            Task { paused: true, ..task("paused", "Backup", Some(NOW + HOUR)) },
        ],
        approvals: Vec::new(),
        events: vec![
            event("later", NOW + 3 * HOUR, NOW + 4 * HOUR),
            event("over", NOW - 3 * HOUR, NOW - 1),
            event("on", NOW - HOUR, NOW + HOUR),
            event("beyond", NOW + HORIZON_MS + 1, NOW + HORIZON_MS + HOUR),
        ],
        reminders: Vec::new(),
    };

    let items = today([], &feed, NOW);

    let upcoming = in_section(&items, Section::Upcoming);
    assert_eq!(titles(&upcoming), ["Event on", "Weather", "Event later"]);
    assert_eq!(upcoming[0].ends_ms, Some(NOW + HOUR));
    assert_eq!(upcoming[0].detail, "Room 2");
    assert_eq!(upcoming[1].kind, Kind::Scheduled);
    assert_eq!(upcoming[1].detail, "Every day at 8:00");
}

#[test]
fn routines_list_every_task_the_next_to_run_first_and_the_paused_last() {
    let feed = Feed {
        tasks: vec![
            task("weather", "Weather", Some(NOW + 5 * HOUR)),
            Task { paused: true, last: Some(LastHow::Failed), ..task("backup", "Backup", None) },
            Task { last: Some(LastHow::Done), ..task("news", "News", Some(NOW + HOUR)) },
            task("report", "Monthly report", Some(NOW + HORIZON_MS + HOUR)),
        ],
        approvals: Vec::new(),
        events: Vec::new(),
        reminders: Vec::new(),
    };

    let items = today([], &feed, NOW);

    let routines = in_section(&items, Section::Routines);
    assert_eq!(titles(&routines), ["News", "Weather", "Monthly report", "Backup"]);
    assert_eq!(routines[0].kind, Kind::Task { paused: false, last: Some(LastHow::Done) });
    assert_eq!(routines[3].kind, Kind::Task { paused: true, last: Some(LastHow::Failed) });
    assert_eq!(routines[3].at_ms, None);
    // Each line has a key of its own, also a task that is in two sections.
    let mut keys: Vec<String> = items.iter().map(Item::key).collect();
    let all = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), all);
}

#[test]
fn a_question_keeps_when_it_was_asked_and_one_kept_before_that_uses_the_missions_last_change() {
    let mut script = from(NOW - HOUR);
    script.begun("Book a table").asked(plain("q1", "For how many?")).change(Change::Fact { question: "Is it for you?".into() });
    assert_eq!(script.mission.asks[0].asked_ms, NOW - HOUR + 2_000);
    assert_eq!(script.mission.facts[0].asked_ms, NOW - HOUR + 3_000);

    let mut kept_before = script.mission.clone();
    kept_before.asks[0].asked_ms = 0;
    kept_before.facts[0].asked_ms = 0;
    let items = today([("m", &kept_before)], &Feed::default(), NOW);
    assert_eq!(items[0].at_ms, Some(kept_before.updated_ms));
    // A mission kept before the moment was told reads with none.
    let json = serde_json::to_value(&script.mission.asks[0]).unwrap();
    let mut older = json.as_object().unwrap().clone();
    older.remove("askedMs");
    let read: crate::mission::Ask = serde_json::from_value(serde_json::Value::Object(older)).unwrap();
    assert_eq!(read.asked_ms, 0);
}

#[test]
fn a_run_whose_tab_the_person_took_waits_for_them() {
    let mut taken = from(NOW - HOUR);
    taken.begun("Fill the form").change(Change::Step { text: "Typing the name".into() }).change(Change::TakenOver);

    let items = today([("taken", &taken.mission)], &Feed::default(), NOW);

    assert_eq!(items.len(), 1);
    assert_eq!((items[0].section, items[0].kind.clone()), (Section::NeedsYou, Kind::TakenOver));
}

/// Reminders (the app's docs/full-agent-harness.md §4.6): one that came waits for the person; those to come and those
/// put off are under Reminders, the next first and the paused last; one that is done is not on the rail.
#[test]
fn a_reminder_that_came_waits_for_the_person_and_the_others_are_under_reminders() {
    let reminder = |id: &str, text: &str| Reminder { id: id.into(), text: text.into(), when: "Once".into(), ..Reminder::default() };
    let feed = Feed {
        reminders: vec![
            Reminder { due_ms: Some(NOW - HOUR), ..reminder("came", "Call the bank") },
            Reminder { snoozed_ms: Some(NOW + 2 * HOUR), ..reminder("put-off", "Water the plants") },
            Reminder { next_ms: Some(NOW + HOUR), ..reminder("next", "Renew the passport") },
            Reminder { paused: true, ..reminder("paused", "Stretch") },
            reminder("done", "Pay the rent"),
        ],
        ..Feed::default()
    };

    let items = today([], &feed, NOW);

    let needs = in_section(&items, Section::NeedsYou);
    assert_eq!(titles(&needs), ["Call the bank"]);
    assert_eq!(needs[0].source, Source::Reminder { id: "came".into() });
    assert_eq!(needs[0].kind, Kind::Reminder { snoozed: false, paused: false });
    let reminders = in_section(&items, Section::Reminders);
    assert_eq!(titles(&reminders), ["Renew the passport", "Water the plants", "Stretch"]);
    assert_eq!(reminders[1].kind, Kind::Reminder { snoozed: true, paused: false });
    assert_eq!(reminders[2].at_ms, None);
    // Reminders come after Upcoming and before Routines.
    assert!(Section::Upcoming < Section::Reminders && Section::Reminders < Section::Routines);
}
