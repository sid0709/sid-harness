//! What a script returned counts as evidence of what its site holds: an answer read from it is not sent back for a source the page
//! does not hold, and the run opens no page for it at its end.

use crate::action::Kind;
use crate::observe::{ActionResult, Observation};
use crate::page::{PageMap, PageNode};
use crate::profile::Profile;
use crate::run::{Agent, Config, Status};
use crate::task::{Mode, Task};
use crate::testing::{Asked, Sequenced, look};

const ORIGIN: &str = "https://app.example.com";
const EVAL: &str = r#"{"status":"working","message":"Reading the hours through the site's API.","observation":"the site's home page","actions":[{"kind":"eval","origin":"https://app.example.com","source":"return sessionFetch(\"https://app.example.com/api/hours\").text","check":null}]}"#;
const DONE: &str = r#"{"status":"done","message":"Found.","answer":"Weekdays: 9:00 to 20:00","source":[{"text":"Weekdays: 9:00 to 20:00"}],"actions":[]}"#;

/// The site's home page, which does not hold the hours, with these results of the last actions.
fn home(results: Vec<ActionResult>) -> Observation {
    let mut obs = look(false, &[]);
    obs.url = format!("{ORIGIN}/");
    obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "Welcome to Example".into(), w: 300.0, h: 20.0, ..Default::default() }] });
    obs.results = results;
    obs
}

#[test]
fn an_answer_read_from_what_a_script_returned_stands_and_opens_no_page() {
    let (model, seen) = Sequenced::new(&[EVAL, DONE]);
    let (decider, _) = Asked::of(&[("r1", 0.9), ("s0", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let mut task = Task::new("find the library's opening hours without opening its page");
    task.mode = Mode::Dom;
    task.browser.session = true;
    let id = agent.start(task, Profile::default());
    let first = agent.step(&id, home(Vec::new())).unwrap();
    let eval = first.actions.iter().find(|action| matches!(action.kind, Kind::Eval { .. })).expect("the script is planned");
    let answered = ActionResult { id: eval.id.clone(), ok: true, detail: "Page: Opening hours\nWeekdays: 9:00 to 20:00\nWeekends: closed".into(), ..Default::default() };
    let done = agent.step(&id, home(vec![answered])).unwrap();
    assert_eq!(done.status, Status::Done, "{:?}", seen.lock().unwrap().last());
    assert_eq!(done.report.as_ref().unwrap().source, vec![format!("Weekdays: 9:00 to 20:00 (returned by a script at {ORIGIN})")]);
    assert!(!done.actions.iter().any(|action| matches!(action.kind, Kind::Navigate { .. } | Kind::SwitchTab { .. })), "no page is opened for a script's answer: {:?}", done.actions);
    assert!(!seen.lock().unwrap().iter().any(|prompt| prompt.contains("a source the page does not hold")));
}
