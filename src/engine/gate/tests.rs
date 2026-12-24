use super::*;
use super::completion::requirement_questions;

use crate::profile::Profile;
use crate::run::Config;
use crate::task::{Irreversible, Task};
use crate::testing::{Asked, Replying, Sequenced, look};

/// A "done" is read against each requirement of the request: one left unmet, that what is shown speaks against, is sent
/// back naming it, and once the passes are used up the "done" stands with its answer, its report naming what the check
/// could not confirm. A checker that confirms each lets the first "done" stand, and a task with none written is read
/// against its request.
#[test]
fn a_done_that_leaves_a_requirement_unmet_is_sent_back_naming_it_then_stands_with_it_named() {
    let reply = r#"{"status":"done","message":"Sent.","answer":"The form was sent.","actions":[]}"#;
    let (model, seen) = Replying::new(reply);
    let (decider, questions) = Asked::of(&[("r1", 0.95), ("r2", 0.2), ("g1", 0.9)]);
    let agent = Agent::new(Config { done_passes: 1, max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let mut task = Task::new("send the form with my name");
    task.requirements = vec!["the form sent".to_string(), "with the person's name".to_string()];
    let id = agent.start(task, Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(first.status, Status::Working);
    assert_eq!(first.message, DONE_PASS_MESSAGE);
    assert!(matches!(first.actions[0].kind, Kind::Wait { .. }));
    let second = agent.step(&id, look(true, &[])).unwrap();
    assert_eq!(second.status, Status::Done);
    assert_eq!(second.report.as_ref().unwrap().not_confirmed, ["with the person's name"]);
    assert_eq!(second.answer.as_deref(), Some("The form was sent."));
    let text = seen.lock().unwrap()[1].clone();
    let note = text.lines().find(|line| line.contains("You reported done")).unwrap_or_default().to_string();
    assert!(note.contains("these requirements are not met yet: \"with the person's name\" (20% sure it is met): the result or the answer leaves out part of it, or says it is unknown or not confirmed."), "{note}");
    assert!(!note.contains("\"the form sent\""), "a requirement that is met is not named: {note}");
    // What the check found is listed with the look after it, the met one too.
    assert!(text.contains("- met: \"the form sent\"\n- not met yet: \"with the person's name\" (20% sure it is met): the result or the answer leaves out part of it, or says it is unknown or not confirmed\n"), "{text}");
    {
        let asked = questions.lock().unwrap();
        assert_eq!(asked.iter().filter(|q| q.starts_with("The request asks for this:")).count(), 4, "two questions at each of two dones: {asked:?}");
        assert!(asked.iter().any(|q| q.starts_with("The request asks for this: \"with the person's name\".")), "{asked:?}");
    }
    let (model, _) = Replying::new(reply);
    let (decider, questions) = Asked::of(&[("r1", 0.9)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let id = agent.start(Task::new("send the form"), Profile::default());
    assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Done);
    let asked = questions.lock().unwrap();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].starts_with("The request asks for this: \"send the form\"."), "{asked:?}");
}

/// A requirement the check cannot confirm, that nothing shown speaks against (what the run was not to do, a step of how it
/// went), sends nothing back: the first "done" stands, named beside its answer, and the checker read the person's words.
#[test]
fn a_requirement_only_not_confirmed_lets_the_first_done_stand_named_beside_the_answer() {
    let reply = r#"{"status":"done","message":"Written.","answer":"The page is written.","actions":[]}"#;
    let (model, _) = Replying::new(reply);
    let (decider, questions, states) = Asked::recording(&[("r1", 0.95), ("r2", 0.3), ("g1", 0.1)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let mut task = Task::new("write the page, and do not open the other page");
    task.requirements = vec!["the page written".to_string(), "the other page not opened".to_string()];
    let id = agent.start(task, Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(first.status, Status::Done);
    assert_eq!(first.report.as_ref().unwrap().not_confirmed, ["the other page not opened"]);
    assert_eq!(questions.lock().unwrap().iter().filter(|q| q.starts_with("What, of what is shown, speaks against this")).count(), 1);
    let words = "The person's request, in their own words: \"write the page, and do not open the other page\"";
    assert!(states.lock().unwrap().iter().any(|(_, text)| text.contains(words)));
}

/// The checker of a "done" is told what the run reports: its answer, what it names as the proof, and its own account.
#[test]
fn the_checker_of_a_done_is_told_its_answer_its_proof_and_its_account() {
    let done = r#"{"status":"done","message":"Open.","proof":"the counter at the top right reads 12 comments","answer":"The newest article has 12 comments.","actions":[]}"#;
    let (model, _) = Sequenced::new(&[done]);
    let (decider, _, states) = Asked::recording(&[("r1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let id = agent.start(Task::new("open the newest article"), Profile::default());
    assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Done);
    let states = states.lock().unwrap();
    let (_, text) = states.last().expect("the requirements were asked about");
    assert!(text.contains("Its answer: \"The newest article has 12 comments.\"."), "{text}");
    assert!(text.contains("What it names on the page as showing it: \"the counter at the top right reads 12 comments\"."), "{text}");
    assert!(text.contains("Its own account: \"Open.\"."), "{text}");
}

/// A "done" with a required field the page shows empty is sent back twice, on a page the run
/// filled something in, then let through with the fields named in its message and its answer
/// as it was; a run that filled nothing (a lookup), or filled only on another page (a search
/// typed before it went on), is not held.
#[test]
fn a_done_is_held_for_required_fields_the_page_shows_empty_then_names_them() {
    use crate::observe::RequiredField;
    let type_it = r#"{"status":"working","message":"Typing.","actions":[{"kind":"click","x":10,"y":10,"label":"Name"},{"kind":"type","text":"Ada"}]}"#;
    let done = r#"{"status":"done","message":"Filled.","answer":"The form is filled.","actions":[]}"#;
    let empty = |done: &[&str]| {
        let mut obs = look(false, done);
        obs.required = vec![
            RequiredField { label: "Country".into(), answered: false, y: 10.0, ..Default::default() },
            RequiredField { label: "Email".into(), answered: true, y: 20.0, ..Default::default() },
            RequiredField { label: "Gender".into(), answered: false, optional: true, y: 30.0, ..Default::default() },
        ];
        obs
    };
    let (model, seen) = Sequenced::new(&[type_it, done, done, done]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let mut task = Task::new("fill the form");
    task.mode = crate::task::Mode::Image;
    let id = agent.start(task, Profile::default());
    assert_eq!(agent.step(&id, empty(&[])).unwrap().status, Status::Working);
    // The look after the plan says it was done: the name is filled on this page.
    let first = agent.step(&id, empty(&["s1a1", "s1a2"])).unwrap();
    assert_eq!(first.status, Status::Working);
    assert_eq!(first.message, REQUIRED_PASS_MESSAGE);
    assert_eq!(agent.step(&id, empty(&[])).unwrap().message, REQUIRED_PASS_MESSAGE);
    let last = agent.step(&id, empty(&[])).unwrap();
    assert_eq!(last.status, Status::Done);
    assert!(last.message.contains("Required fields the page still shows empty: \"Country\"."), "{:?}", last.message);
    assert_eq!(last.answer.as_deref(), Some("The form is filled."));
    let seen = seen.lock().unwrap();
    assert!(seen[2].contains("these fields as required and they hold no answer: \"Country\""), "{}", seen[2]);
    assert!(seen[1].contains("Fields the page marks as required that hold no answer now"), "{}", seen[1]);
    assert!(seen[1].contains("Optional fields of this form that are still empty: \"Gender\""), "{}", seen[1]);
    // An empty optional field never holds a "done".
    assert!(!seen[2].contains("they hold no answer: \"Country\", \"Gender\""), "{}", seen[2]);
    drop(seen);
    // Nothing typed or chosen: the same page is no form of the run's, and the done stands.
    let (model, _) = Sequenced::new(&[done]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("read the page"), Profile::default());
    assert_eq!(agent.step(&id, empty(&[])).unwrap().status, Status::Done);
    // Filled on another page (a search typed before the run went on): this page is no form of
    // the run's either, and the done stands with its answer as it was.
    let go_on = r#"{"status":"working","message":"Going on.","actions":[{"kind":"wait","ms":100}]}"#;
    let (model, _) = Sequenced::new(&[type_it, go_on, done]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let mut task = Task::new("look it up");
    task.mode = crate::task::Mode::Image;
    let id = agent.start(task, Profile::default());
    let on = |url: &str, done: &[&str]| {
        let mut obs = empty(done);
        obs.url = url.to_string();
        obs
    };
    assert_eq!(agent.step(&id, on("https://a.example/search", &[])).unwrap().status, Status::Working);
    assert_eq!(agent.step(&id, on("https://a.example/search", &["s1a1", "s1a2"])).unwrap().status, Status::Working);
    let elsewhere = agent.step(&id, on("https://b.example/result", &["s2a1"])).unwrap();
    assert_eq!(elsewhere.status, Status::Done);
    assert_eq!(elsewhere.answer.as_deref(), Some("The form is filled."));
    // Filled in one form of the page (the boxes that narrow a list): a required field of another of its forms (a
    // sign-up box at its foot) is no field of the run's, and the done stands.
    let (model, _) = Sequenced::new(&[type_it, done]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let mut task = Task::new("narrow the list");
    task.mode = crate::task::Mode::Image;
    let id = agent.start(task, Profile::default());
    let two_forms = |done: &[&str]| {
        let mut obs = look(false, done);
        obs.required = vec![
            RequiredField { label: "Name".into(), answered: true, optional: true, y: 10.0, form: "#0".into(), ..Default::default() },
            RequiredField { label: "Email".into(), answered: false, y: 900.0, form: "#1".into(), ..Default::default() },
        ];
        obs
    };
    assert_eq!(agent.step(&id, two_forms(&[])).unwrap().status, Status::Working);
    assert_eq!(agent.step(&id, two_forms(&["s1a1", "s1a2"])).unwrap().status, Status::Done);
}

/// A list the page draws is judged from the words its box shows, once for the same words;
/// with no decision model it is neither empty nor answered, so nothing is held for it.
#[test]
fn a_list_the_page_draws_is_judged_from_the_words_its_box_shows() {
    use crate::observe::RequiredField;
    let list = |label: &str, text: &str| RequiredField { label: label.into(), drawn: true, box_text: text.into(), ..Default::default() };
    let fresh = || {
        let mut obs = look(false, &[]);
        obs.required = vec![list("Country", "Country * United States +1"), list("City", "City * Select...")];
        obs
    };
    let (model, _) = Sequenced::new(&[r#"{"status":"working","message":"","actions":[]}"#]);
    let (decider, questions) = Asked::of(&[("l0", 0.93), ("l1", 0.04)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let mut s = Session::new(Task::new("fill the form"), Profile::default());
    let mut obs = fresh();
    agent.read_lists(&mut s, &mut obs);
    assert!(obs.required[0].answered && !obs.required[0].unsure, "{:?}", obs.required[0]);
    assert!(!obs.required[1].answered && !obs.required[1].unsure, "{:?}", obs.required[1]);
    assert_eq!(obs.required_empty(), vec!["City"]);
    assert_eq!(obs.drawn_shown(), vec![("Country", "Country * United States +1")]);
    {
        let asked = questions.lock().unwrap();
        // One call, a question for each box.
        assert_eq!(asked.len(), 2);
        assert!(asked[0].contains("Everything the box shows reads: \"Country * United States +1\"."), "{}", asked[0]);
    }
    // The same words on the next look are not asked about again, and read the same.
    let mut again = fresh();
    agent.read_lists(&mut s, &mut again);
    assert_eq!(questions.lock().unwrap().len(), 2);
    assert!(again.required[0].answered && !again.required[1].answered);
    // No decision model: unsure, so neither held nor listed as empty.
    let (model, _) = Sequenced::new(&[r#"{"status":"working","message":"","actions":[]}"#]);
    let agent = Agent::new(Config::default(), model);
    let mut s = Session::new(Task::new("fill the form"), Profile::default());
    let mut blind = fresh();
    agent.read_lists(&mut s, &mut blind);
    assert!(blind.required.iter().all(|f| f.unsure));
    assert!(blind.required_empty().is_empty());
}

/// A proof that spans two pages: the list the run took an item from, then that item opened. The check of the
/// requirements is shown the look before, on the list, beside the item's page.
#[test]
fn a_done_is_checked_against_the_look_before_when_it_was_on_another_page() {
    let open = r#"{"status":"working","message":"Opening the first article.","actions":[{"kind":"click","x":10,"y":10,"label":"Spring Fair"}]}"#;
    let done = r#"{"status":"done","message":"Open.","proof":"the list had Spring Fair at the top; it is open","answer":"Spring Fair, the newest article","actions":[]}"#;
    let (model, _) = Sequenced::new(&[open, done]);
    let (decider, questions, states) = Asked::recording(&[("r1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let id = agent.start(Task::new("open the newest article"), Profile::default());
    let mut list = look(false, &[]);
    list.url = "https://news.test/latest".into();
    assert_eq!(agent.step(&id, list).unwrap().status, Status::Working);
    let mut article = look(true, &["s1a1"]);
    article.url = "https://news.test/spring-fair".into();
    assert_eq!(agent.step(&id, article).unwrap().status, Status::Done);
    let states = states.lock().unwrap();
    let (images, text) = states.iter().find(|(_, text)| text.contains("The look before this one was on another page")).expect("the check was shown the look before");
    assert_eq!(*images, 2, "the look before and this one: {text}");
    assert!(text.contains("The look before this one was on another page, https://news.test/latest; what it showed counts too:"), "{text}");
    assert!(questions.lock().unwrap().iter().any(|q| q.starts_with("The request asks for this: \"open the newest article\".")));
}

/// In DOM mode a done's source is looked up in the map: a quote the page holds goes on to the check of the
/// requirements, and the run ends with the end scrolling the line into view for the person; a quote the page does
/// not hold is sent back once, then let through and named in the report.
#[test]
fn a_done_with_a_source_the_map_holds_ends_at_once_and_one_it_does_not_is_sent_back_once() {
    use crate::page::{PageMap, PageNode};
    let page = PageMap {
        nodes: vec![
            PageNode { id: 1, role: "heading".into(), name: "Opening hours".into(), y: 10.0, w: 300.0, h: 20.0, ..Default::default() },
            PageNode { id: 2, role: "cell".into(), name: "9:00 to 20:00".into(), y: 1800.0, w: 100.0, h: 20.0, ..Default::default() },
        ],
    };
    let dom_look = |results: &[&str]| {
        let mut obs = look(false, results);
        obs.viewport.page_height = 3000.0;
        obs.page = Some(page.clone());
        obs
    };
    let held = r#"{"status":"done","message":"Found.","answer":"Weekdays: 9:00 to 20:00","source":[{"node":2,"text":"9:00 to 20:00"}],"actions":[]}"#;
    let (model, _) = Replying::new(held);
    // The decision model is asked whether a line found says what the quote says (key s0 for the first quote), and whether the request is met.
    let (decider, questions) = Asked::of(&[("r1", 0.9), ("s0", 0.9)]);
    let mut task = Task::new("find the library's opening hours");
    task.mode = crate::task::Mode::Dom;
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let id = agent.start(task.clone(), Profile::default());
    let step = agent.step(&id, dom_look(&[])).unwrap();
    assert_eq!(step.status, Status::Done);
    assert_eq!(step.report.as_ref().unwrap().source, vec!["[2] 9:00 to 20:00"]);
    // The requirements were asked about once, and the line below the view is scrolled to.
    assert_eq!(questions.lock().unwrap().iter().filter(|q| q.starts_with("The request asks for this:")).count(), 1);
    assert!(matches!(step.actions[0].kind, Kind::Scroll { to: Some(to), .. } if to > 1700.0 && to < 1800.0), "{:?}", step.actions);

    let made_up = r#"{"status":"done","message":"Found.","answer":"Weekdays: 8:00 to 22:00","source":[{"node":2,"text":"8:00 to 22:00"}],"actions":[]}"#;
    // A line of the page shares words with the made-up quote ("to", "00"), and is put to the decision model, which says it is another figure.
    let (model, seen) = Replying::new(made_up);
    let (decider, _) = Asked::of(&[("r1", 0.9), ("s0", 0.1)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let id = agent.start(task, Profile::default());
    let first = agent.step(&id, dom_look(&[])).unwrap();
    assert_eq!(first.status, Status::Working);
    assert_eq!(first.message, ANSWER_PASS_MESSAGE);
    let second = agent.step(&id, dom_look(&["s1a1"])).unwrap();
    assert!(seen.lock().unwrap()[1].contains("with a source the page does not hold (\"8:00 to 22:00\")"), "{}", seen.lock().unwrap()[1]);
    assert_eq!(second.status, Status::Done);
    assert_eq!(second.report.as_ref().unwrap().unconfirmed, vec!["8:00 to 22:00"]);
}

#[test]
fn a_done_without_an_answer_is_sent_back_once_and_the_answer_reaches_the_step() {
    let bare = r#"{"status":"done","message":"Open.","proof":"the row shows 9:00 to 20:00","actions":[]}"#;
    let answered = r#"{"status":"done","message":"Open.","proof":"the row shows 9:00 to 20:00","answer":"Weekdays: 9:00 to 20:00","actions":[]}"#;
    let (model, seen) = Sequenced::new(&[bare, answered]);
    let (decider, _) = Asked::of(&[("r1", 0.95)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let id = agent.start(Task::new("find the library's opening hours"), Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(first.status, Status::Working);
    assert_eq!(first.message, ANSWER_PASS_MESSAGE);
    let second = agent.step(&id, look(false, &[])).unwrap();
    assert!(seen.lock().unwrap()[1].contains("without an \"answer\""));
    assert_eq!(second.status, Status::Done);
    assert_eq!(second.answer.as_deref(), Some("Weekdays: 9:00 to 20:00"));
}

#[test]
fn a_stop_is_sent_back_once_to_finish_the_page_and_a_reason_the_policy_bars_is_refused() {
    let reply = r#"{"status":"need_person","message":"Your turn.","stop":{"reason":"other","problem":"A thing.","action":"Do it."},"actions":[]}"#;
    let (model, seen) = Replying::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("fill the form"), Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!((first.status, first.message.as_str()), (Status::Working, STOP_PASS_MESSAGE));
    // The whole page was seen: the second stop stands.
    assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::NeedPerson);
    assert!(seen.lock().unwrap()[1].contains("You asked to stop for the person (other), but the person is asked last."));

    let (model, seen) = Replying::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let mut task = Task::new("fill the form");
    task.persistence = crate::task::Persistence::relentless();
    let id = agent.start(task, Profile::default());
    agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Working);
    assert!(seen.lock().unwrap()[1].contains("You asked to stop (other), but under this task's rules that is not a reason to stop"));
    // What the run may decide is a choice; a fact it was asked to find is read from a page, never decided.
    assert!(seen.lock().unwrap()[1].contains("A fact the task asks you to find is read from a page, never decided."));
}

#[test]
fn a_click_the_person_must_allow_is_held_and_asked_about_and_one_they_reserved_ends_the_run_ready() {
    let plan = r#"{"status":"working","message":"Sending.","actions":[{"kind":"click","x":10,"y":10,"label":"Name"},{"kind":"type","text":"A"},{"kind":"click","x":10,"y":40,"label":"Send","commit":"send"},{"kind":"wait","ms":500}]}"#;
    let (model, seen) = Replying::new(plan);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("send the form"), Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(first.actions.len(), 2);
    assert_eq!(first.dropped, vec!["\"Send\" was held back (1 later action with it): the person is asked first whether the run may send or submit"]);
    assert_eq!(first.questions[0].allows, Some(Irreversible::Send));
    agent.answer_decided(&id, &first.questions[0].id, "Yes.", Some(true)).unwrap();
    let second = agent.step(&id, look(true, &[])).unwrap();
    // With no checker the click that sends does not go out behind the typing before it: the model looks first.
    assert_eq!(second.actions.len(), 2);
    assert!(second.questions.is_empty());
    assert!(seen.lock().unwrap()[1].contains("The person allows you to send or submit on their behalf"));

    let (model, _) = Replying::new(plan);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("send the form").allow(Irreversible::Send, Allowance::Never), Profile::default());
    assert_eq!(agent.step(&id, look(false, &[])).unwrap().actions.len(), 2);
    agent.forbid(&id, Irreversible::Send).unwrap();
    // Nothing else left but the reserved click: the run ends ready for the person.
    let (model, _) = Replying::new(r#"{"status":"working","message":"","actions":[{"kind":"click","x":10,"y":40,"label":"Send","commit":"send"}]}"#);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("send the form").allow(Irreversible::Send, Allowance::Never), Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(step.status, Status::NeedPerson);
    assert_eq!(step.stop.unwrap().reason, StopReason::Reserved);
    assert!(step.actions.is_empty());
}

#[test]
fn the_send_is_held_while_the_list_has_a_field_empty_or_the_plan_lost_actions() {
    use crate::observe::SurveyScreen;
    // The model reads a required field as empty, then plans the send: the send waits.
    let reply = r#"{"status":"working","message":"","fields":[{"label":"Email","screen":1,"y":20,"state":"empty"}],
        "actions":[{"kind":"click","screen":1,"x":10,"y":10,"label":"Name"},{"kind":"type","text":"A"},{"kind":"click","screen":1,"x":10,"y":40,"label":"Send","commit":"send"}]}"#;
    let (model, seen) = Replying::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("send the form").allow(Irreversible::Send, Allowance::Auto), Profile::default());
    let survey = || {
        let mut obs = look(false, &[]);
        obs.survey = vec![SurveyScreen { screenshot: obs.screenshot.clone(), scroll_y: 0.0 }];
        obs
    };
    // Even a field the same plan fills holds the send: it goes out once a survey shows the
    // list clear.
    let first = agent.step(&id, survey()).unwrap();
    assert_eq!(first.actions.len(), 2);
    assert_eq!(first.dropped, vec!["\"Send\" was held back (0 later actions with it): the to-do list still has 1 field empty"]);
    assert_eq!(agent.step(&id, survey()).unwrap().actions.len(), 2);
    assert!(seen.lock().unwrap()[1].contains("your to-do list still has these required fields empty: \"Email\"."));
    // A plan that lost an action (a point off the screen) does not press the send either.
    let reply = r#"{"status":"working","message":"","actions":[{"kind":"click","x":900,"y":10,"label":"Name"},{"kind":"click","x":10,"y":40,"label":"Send","commit":"send"}]}"#;
    let (model, _) = Replying::new(reply);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(Task::new("send the form").allow(Irreversible::Send, Allowance::Auto), Profile::default());
    let step = agent.step(&id, look(false, &[])).unwrap();
    assert!(step.dropped.iter().any(|d| d == "\"Send\" was held back: the plan lost 1 action"), "{:?}", step.dropped);
    assert!(matches!(step.actions[0].kind, Kind::Wait { .. }));
}

#[test]
fn a_done_while_a_pick_never_took_is_held_once_and_told_what_stood_in_the_way() {
    use crate::observe::ActionResult;
    let (model, _) = Replying::new(r#"{"status":"working","message":"x","actions":[]}"#);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(Task::new("fill the form"), Profile::default());
    let session = agent.session(&id).unwrap();
    let mut s = session.lock().unwrap();
    let done = Reply { status: Status::Done, ..Default::default() };
    assert!(hold_unresolved(&mut s, &done).is_none(), "nothing is open");
    let by_id: std::collections::HashMap<String, Action> = [("c1".to_string(), Action::new("c1", Kind::Choose { option: "Computer Science".into(), hint: String::new() }))].into();
    let failed = ActionResult { id: "c1".into(), ok: false, control: "Field of Study".into(), error: "no option of the list is \"Computer Science\"".into(), ..Default::default() };
    s.progress.note(&[failed], &by_id, 3, 5);
    // Only a "done" is held: a plan that goes on is the model's way of making the pick.
    assert!(hold_unresolved(&mut s, &Reply { status: Status::Working, ..Default::default() }).is_none());
    let note = hold_unresolved(&mut s, &done).expect("held");
    assert!(note.contains("Field of Study") && note.contains("Computer Science") && note.contains("press it, then choose the result"), "{note}");
    assert!(hold_unresolved(&mut s, &done).is_none(), "told once: the second done is the model's word");
}

/// In auto mode a stop the policy bars is sent back for as long as the run moves, with what it would have asked of the
/// person handed back as the run's own to do, and no word of a last time. The same stop again on the screen of the one
/// sent back, with nothing done since, stands with what it found; with a stronger model wired in, only once that model
/// has planned the step after the stop.
#[test]
fn an_auto_stop_the_policy_bars_is_sent_back_while_the_run_moves_and_stands_when_it_does_not() {
    let reply = r#"{"status":"stuck","message":"Cannot.","answer":"Two of the three are set.","stop":{"reason":"page_problem","problem":"The page takes no value for this.","action":"Pick another."},"actions":[]}"#;
    let (model, seen) = Replying::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("renew the library card for two years").with_autonomy(crate::task::Autonomy::Auto), Profile::default());
    // The screen changes from one stop to the next: each is sent back.
    for mark in [false, true, false] {
        let step = agent.step(&id, look(mark, &[])).unwrap();
        assert_eq!((step.status, step.message.as_str()), (Status::Working, STOP_PASS_MESSAGE));
    }
    // The same screen again, with nothing done since the pause: the stop stands, with what it found.
    let still = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!((still.status, still.stop.map(|stop| stop.reason)), (Status::Stuck, Some(StopReason::PageProblem)));
    assert_eq!(still.answer.as_deref(), Some("Two of the three are set."));
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("What you would ask the person to do is yours to do now: \"Pick another.\""), "{}", seen[1]);
    assert!(seen[1].contains("The run ends only when what the request asks for is met"), "{}", seen[1]);
    assert!(!seen.iter().any(|text| text.contains("the last time you are sent back")));
    drop(seen);
    // With a stronger model wired in, the step after a stop is its to plan, and the stop stands only once it has had its turn.
    let (model, _) = Replying::new(reply);
    let (stronger, stronger_seen) = Replying::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_escalation(stronger);
    let id = agent.start(Task::new("renew the library card for two years").with_autonomy(crate::task::Autonomy::Auto), Profile::default());
    assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Working);
    assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Stuck);
    assert_eq!(stronger_seen.lock().unwrap().len(), 1, "the stronger model planned the step after the stop");
}

#[test]
fn an_unavailable_stop_is_sent_back_once_to_do_what_the_site_offers_and_the_second_stands() {
    let reply = r#"{"status":"stuck","message":"Cannot.","stop":{"reason":"unavailable","problem":"No such report.","action":"Look elsewhere."},"actions":[]}"#;
    let (model, seen) = Replying::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("summarize the newest report of the club"), Profile::default());
    let first = agent.step(&id, look(true, &[])).unwrap();
    assert_eq!((first.status, first.message.as_str()), (Status::Working, STOP_PASS_MESSAGE));
    assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Stuck);
    assert!(seen.lock().unwrap()[1].contains("You asked to stop because the task cannot be done here (unavailable). When the site offers part of what was asked, do that part"));
}

#[test]
fn an_unavailable_stop_is_earned_it_stands_when_the_decision_model_reads_the_task_as_closed_and_is_sent_back_while_the_page_offers_something() {
    let reply = r#"{"status":"stuck","message":"Cannot.","stop":{"reason":"unavailable","problem":"No such report.","action":"Look elsewhere."},"actions":[]}"#;
    // Closed for good: the stop stands at the first report, with nothing sent back.
    let (model, _) = Replying::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(crate::testing::Chooses::of("closed"));
    let id = agent.start(Task::new("summarize the newest report of the club"), Profile::default());
    assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Stuck);
    // The page still offers something to try: it is sent back, three times, and the fourth stands.
    let (model, seen) = Replying::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(crate::testing::Chooses::of("offers"));
    let id = agent.start(Task::new("summarize the newest report of the club"), Profile::default());
    for _ in 0..3 {
        assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Working);
    }
    assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Stuck);
    assert!(seen.lock().unwrap()[3].contains("You asked to stop because the task cannot be done here (unavailable)"));
}

/// Each requirement is one question. An empty result is no reason to call one unmet once the answer says what the same search
/// does find, and proves nothing before (a date filter whose last month was not counted showed none of the four papers there
/// were, and the run answered "0", 2026-12-23); the items an answer names each meet it, and a control the site lacks is no
/// proof that it cannot be met.
#[test]
fn each_requirement_is_one_question_that_counts_an_empty_result_only_of_a_search_that_finds_things() {
    let questions = requirement_questions(&["a kettle".to_string(), "under 20 euros".to_string()]);
    assert_eq!(questions.keys().cloned().collect::<Vec<_>>(), vec!["r1", "r2"]);
    let text = &questions["r2"].instructions;
    assert!(text.starts_with("The request asks for this: \"under 20 euros\"."), "{text}");
    assert!(text.contains("nothing on the site meets it and how that was found: the same search or filters, with a condition loosened, did find items"), "{text}");
    assert!(text.contains("A search or a filter that shows no result, with nothing said of what it does find, is not that"), "{text}");
    assert!(text.contains("answer yes only when each item it names meets it"), "{text}");
    assert!(text.contains("A filter or a sort the site does not have is not that"), "{text}");
    assert!(!text.contains("offers no way"), "{text}");
}
