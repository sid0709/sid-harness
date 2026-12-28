use std::time::SystemTime;

use super::*;
use crate::route::Routing;

fn said(run: &str, via: Via, text: &str) -> Line {
    Line::new(run, Item::User { via, text: text.into(), files: Vec::new() }, SystemTime::now())
}

fn routing(route: Route) -> Routing {
    Routing {
        route,
        weights: Default::default(),
        usage: Default::default(),
        latency: Default::default(),
        attempts: 0,
        refers_back: None,
        apps_offered: false,
        followed: false,
        deep: None,
        services: Vec::new(),
    }
}

#[test]
fn a_task_taken_up_says_what_the_person_first_asked_past_the_asks_to_go_on() {
    let lines = [
        said("one", Via::Chat, "Apply to the three jobs"),
        said("one", Via::Say, "Only remote ones"),
        said("two", Via::Chat, "Continue the task where you left off."),
    ];
    let asked = asked("Continue the task where you left off.", &lines);
    assert!(asked.ends_with("The task to take up, as the person asked it:\nApply to the three jobs"), "{asked}");
    assert_eq!(super::asked("Go on", &[]), "Go on");
}

#[test]
fn an_answer_picked_on_a_card_gives_no_leave_that_the_request_did_not_give() {
    use crate::task::Irreversible::{Delete, Pay, Post, Send};
    let read = || Sheet { allowances: [(Pay, Allowance::Auto), (Send, Allowance::Auto), (Post, Allowance::Never), (Delete, Allowance::Ask)].into(), ..Sheet::default() };
    let asked = Carried { allow: [("send".to_owned(), "auto".to_owned()), ("pay".to_owned(), "ask".to_owned())].into(), ..Carried::default() };
    let mut sheet = read();
    no_more_leave(&mut sheet, Some(&asked));
    assert_eq!(sheet.allowances, [(Pay, Allowance::Ask), (Send, Allowance::Auto), (Post, Allowance::Never), (Delete, Allowance::Ask)].into());
    // The turn that asked had not understood the request yet: the run asks.
    let mut sheet = read();
    no_more_leave(&mut sheet, None);
    assert!(sheet.allowances.values().all(|allowance| *allowance != Allowance::Auto));
}

#[test]
fn a_task_taken_up_is_never_taken_for_talk_and_keeps_what_it_had() {
    let mut talk = routing(Route::Talk);
    keep_to(&mut talk, None);
    assert!(talk.follows_up() && talk.route == Route::Personal);
    let mut search = routing(Route::Fact);
    keep_to(&mut search, Some(&Prior { route: "work".into(), by: "work".into(), age_secs: 60 }));
    assert_eq!(search.route, Route::Work);
    let mut apps = routing(Route::Apps);
    keep_to(&mut apps, None);
    assert_eq!(apps.route, Route::Apps);
}

#[test]
fn an_answer_goes_the_way_of_the_turn_that_asked_when_its_few_words_look_like_talk() {
    let asked = |route: &str| Prior { route: route.into(), by: "browser".into(), age_secs: 86_400 };
    let mut talk = routing(Route::Talk);
    answer_to(&mut talk, Some(&asked("act")));
    assert!(talk.follows_up() && talk.route == Route::Act);
    let mut search = routing(Route::Gather);
    answer_to(&mut search, Some(&asked("work")));
    assert_eq!(search.route, Route::Work);
    // One that says where to do it goes there.
    let mut apps = routing(Route::Apps);
    answer_to(&mut apps, Some(&asked("personal")));
    assert_eq!(apps.route, Route::Apps);
    let mut lost = routing(Route::Talk);
    answer_to(&mut lost, None);
    assert_eq!(lost.route, Route::Personal);
}

#[test]
fn a_run_that_asked_what_the_person_meant_hands_nothing_on() {
    let runs = tempfile::tempdir().unwrap();
    let session = crate::session::Session::new(crate::task::Task::new("Renew my permit"), crate::profile::Profile::default());
    let state = serde_json::to_string(&RunState::of(&session, "https://permits.example/", "Permits")).unwrap();
    for run in ["one", "two"] {
        std::fs::create_dir(runs.path().join(run)).unwrap();
        std::fs::write(runs.path().join(run).join("state.json"), &state).unwrap();
    }
    let ended = |run: &str, stop: Option<serde_json::Value>| {
        let item = Item::Agent { route: None, by: "browser".into(), status: "need_person".into(), text: "Which one?".into(), page: Default::default(), quotes: Vec::new(), assumed: Vec::new(), stop, seconds: 0.0, cost: 0.0, carried: None };
        Line::new(run, item, SystemTime::now())
    };
    let folders = |lines: &[Line]| states(runs.path(), lines).map(|(folder, _)| folder.file_name().unwrap().to_owned()).collect::<Vec<_>>();
    let before = [said("one", Via::Chat, "Water the plants"), ended("one", None), said("two", Via::Chat, "Renew my permit")];
    let asked = [&before[..], &[ended("two", Some(serde_json::json!({"reason": UNCLEAR})))]].concat();
    assert_eq!(folders(&asked), ["one"], "what it kept is a step it never took");
    let stopped = [&before[..], &[ended("two", Some(serde_json::json!({"reason": "decision"})))]].concat();
    assert_eq!(folders(&stopped), ["two", "one"]);
}

#[test]
fn what_the_last_task_did_follows_the_record_and_a_folder_with_no_state_has_none() {
    assert!(with("Person: apply", "Sent the form.").ends_with("do not do again what it says was done):\nSent the form."));
    assert!(state_in(Path::new("no-such-folder-of-a-run")).is_none());
}
