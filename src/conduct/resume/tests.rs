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
fn what_the_last_task_did_follows_the_record_and_a_folder_with_no_state_has_none() {
    assert!(with("Person: apply", "Sent the form.").ends_with("do not do again what it says was done):\nSent the form."));
    assert!(state_in(Path::new("no-such-folder-of-a-run")).is_none());
}
