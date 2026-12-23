use super::loading::Planning;
use super::*;

use super::loading::buttons;

#[test]
fn a_click_named_by_words_for_a_control_the_map_does_not_have_waits_for_the_look_after_the_click_that_opens_it() {
    use crate::page::{PageMap, PageNode};
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let plan = r#"{"status":"working","message":"Choosing.","actions":[{"kind":"click","target":2,"label":"Phone Device Type"},{"kind":"click","target":null,"x":null,"y":null,"label":"Mobile"}]}"#;
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone())));
    let mut task = Task::new("fill the form");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    obs.page = Some(buttons(1, &["Phone Device Type"]));
    let first = agent.step(&id, obs).unwrap();
    // Only the click that opens the list goes out: the option is in no map yet.
    assert_eq!(first.actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["s1a1"]);
    assert!(first.dropped.is_empty(), "{:?}", first.dropped);
    assert!(agent.session(&id).unwrap().lock().unwrap().continuation);
    // The list is open: the option is on the map, and the click goes out with no model call.
    let mut obs = look();
    let node = |id: u32, role: &str, name: &str, y: f64| PageNode { id, role: role.into(), name: name.into(), x: 10.0, y, w: 30.0, h: 10.0, ..Default::default() };
    obs.page = Some(PageMap { nodes: vec![node(1, "heading", "Application", 5.0), node(2, "button", "Phone Device Type", 20.0), node(3, "listbox", "", 35.0), node(4, "option", "Home", 40.0), node(5, "option", "Mobile", 52.0)] });
    obs.results = vec![ActionResult { id: "s1a1".into(), ok: true, effect: "the page changed: a list of 2 options opened".into(), ..Default::default() }];
    let second = agent.step(&id, obs).unwrap();
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(second.actions.iter().map(|a| (a.id.as_str(), a.target.as_ref().map(|t| (t.id, t.role.as_str())))).collect::<Vec<_>>(), vec![("s1a2", Some((5, "option")))]);
    assert!(!agent.session(&id).unwrap().lock().unwrap().continuation);
    // A click that opened nothing leaves the option unfound: the model looks, told which control is missing.
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone())));
    let mut task = Task::new("fill the form");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let before = asked.load(std::sync::atomic::Ordering::SeqCst);
    let mut obs = look();
    obs.page = Some(buttons(1, &["Phone Device Type"]));
    agent.step(&id, obs).unwrap();
    let mut obs = look();
    obs.page = Some(buttons(1, &["Phone Device Type"]));
    obs.results = vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }];
    let third = agent.step(&id, obs).unwrap();
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), before + 2, "the model is asked again");
    assert!(third.dropped.iter().any(|line| line.contains("no control on the page is named \"Mobile\"")), "{:?}", third.dropped);
}

#[test]
fn the_step_after_a_control_was_told_to_go_round_in_circles_is_planned_by_the_stronger_model_once() {
    use crate::page::{PageMap, PageNode};
    let (main_asked, stronger_asked) = (std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)), std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let flip = r#"{"status":"working","message":"Ticking.","actions":[{"kind":"click","target":4,"label":"I currently work here"}]}"#;
    let wait = r#"{"status":"working","message":"Waiting.","actions":[{"kind":"wait","ms":100}]}"#;
    let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 5, max_stale: 100, ..Config::default() }, Box::new(Planning(flip, main_asked.clone()))).with_escalation(Box::new(Planning(wait, stronger_asked.clone())));
    let id = agent.start(Task::new("fill the form"), Profile::default());
    let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
    let look_with = |results: Vec<ActionResult>| {
        let mut obs = look();
        obs.page = Some(PageMap { nodes: vec![node(1, "group", "Work Experience 1", 0), node(2, "checkbox", "I currently work here", 1), node(3, "group", "Work Experience 2", 0), node(4, "checkbox", "I currently work here", 1)] });
        obs.results = results;
        obs
    };
    let flipped = |step: u32, was: &str, now: &str| vec![ActionResult { id: format!("s{step}a1"), ok: true, detail: format!("checked: {was} → {now}"), ..Default::default() }];
    let count = |asked: &std::sync::Arc<std::sync::atomic::AtomicUsize>| asked.load(std::sync::atomic::Ordering::SeqCst);
    agent.step(&id, look_with(Vec::new())).unwrap();
    agent.step(&id, look_with(flipped(1, "false", "true"))).unwrap();
    assert_eq!((count(&main_asked), count(&stronger_asked)), (2, 0));
    // The second flip is told, and the stronger model plans the step that follows it.
    let third = agent.step(&id, look_with(flipped(2, "true", "false"))).unwrap();
    assert_eq!((count(&main_asked), count(&stronger_asked)), (2, 1));
    assert_eq!(third.actions[0].kind, Kind::Wait { ms: 100 });
    // Then the driving model goes on.
    agent.step(&id, look_with(Vec::new())).unwrap();
    assert_eq!((count(&main_asked), count(&stronger_asked)), (3, 1));
}

/// A list opened and closed again and again is a loop each step of which reads sensibly: the page goes back to how it
/// looked two looks before. The model is told when it has happened a few times, and the run ends when it goes on.
#[test]
fn a_page_that_keeps_going_back_to_how_it_looked_two_looks_before_is_told_and_then_the_run_ends() {
    use std::sync::{Arc, Mutex};
    struct Seeing(Arc<Mutex<Vec<String>>>);
    impl Model for Seeing {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            self.0.lock().unwrap().push(request.messages.last().map(|m| m.text.clone()).unwrap_or_default());
            Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "seeing"
        }
    }
    let texts = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 4, max_stale: 100, ..Config::default() }, Box::new(Seeing(texts.clone())));
    let id = agent.start(Task::new("open the list"), Profile::default());
    let screen = |marked: bool| Observation { screenshot: change::test_screenshot(80, 60, marked), viewport: Viewport { width: 80, height: 60, ..Default::default() }, ..Default::default() };
    // Closed, open, closed, open: the third look is the first to be a return, the fourth the second (told), the sixth the fourth (ends).
    for (look_number, marked) in [(1, false), (2, true), (3, false)] {
        assert_eq!(agent.step(&id, screen(marked)).unwrap().status, Status::Working, "look {look_number}");
    }
    assert!(!texts.lock().unwrap().iter().any(|text| text.contains("gone back to how it looked")), "one return is not a loop");
    assert_eq!(agent.step(&id, screen(true)).unwrap().status, Status::Working);
    assert!(texts.lock().unwrap().last().unwrap().contains("gone back to how it looked two looks before, 2 times"), "{}", texts.lock().unwrap().last().unwrap());
    // Told once.
    assert_eq!(agent.step(&id, screen(false)).unwrap().status, Status::Working);
    assert!(!texts.lock().unwrap().last().unwrap().contains("gone back to how it looked"));
    let last = agent.step(&id, screen(true)).unwrap();
    assert_eq!(last.status, Status::Stuck);
    assert_eq!(last.stop.unwrap().reason, StopReason::NoProgress);
}

/// A page that goes somewhere new ends the count; one that was seen before, but not two looks ago, is not a return.
#[test]
fn a_page_that_goes_somewhere_new_clears_the_count_of_returns() {
    let reply = r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#;
    let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 3, max_stale: 100, ..Config::default() }, Box::new(Fixed(reply)));
    let id = agent.start(Task::new("go"), Profile::default());
    let screen = |corner: u8| Observation { screenshot: change::test_screenshot_in(80, 60, corner), viewport: Viewport { width: 80, height: 60, ..Default::default() }, ..Default::default() };
    let state = || {
        let session = agent.session(&id).unwrap();
        let session = session.lock().unwrap();
        (session.returns, session.returns_told)
    };
    // A, B, A, B: two returns, and the model was told.
    for corner in [0, 1, 0, 1] {
        assert_eq!(agent.step(&id, screen(corner)).unwrap().status, Status::Working);
    }
    assert_eq!(state(), (2, true));
    // A page never seen before: the count starts again.
    assert_eq!(agent.step(&id, screen(2)).unwrap().status, Status::Working);
    assert_eq!(state(), (0, false));
    // The first of the earlier pages again is not a return (two looks before was another), and the next that is, is the first.
    assert_eq!(agent.step(&id, screen(0)).unwrap().status, Status::Working);
    assert_eq!(state(), (0, false));
    assert_eq!(agent.step(&id, screen(2)).unwrap().status, Status::Working);
    assert_eq!(state(), (1, false));
}

#[test]
fn a_stronger_model_that_fails_leaves_the_step_to_the_driving_model() {
    use crate::page::{PageMap, PageNode};
    struct Down;
    impl Model for Down {
        fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
            Err(Error::new(ErrorKind::Other, "the stronger model is not known to the provider"))
        }
        fn name(&self) -> &str {
            "down"
        }
    }
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let flip = r#"{"status":"working","message":"Ticking.","actions":[{"kind":"click","target":4,"label":"I currently work here"}]}"#;
    let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 5, max_stale: 100, ..Config::default() }, Box::new(Planning(flip, asked.clone()))).with_escalation(Box::new(Down));
    let id = agent.start(Task::new("fill the form"), Profile::default());
    let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
    let look_with = |results: Vec<ActionResult>| {
        let mut obs = look();
        obs.page = Some(PageMap { nodes: vec![node(1, "group", "Work Experience 1", 0), node(2, "checkbox", "I currently work here", 1), node(3, "group", "Work Experience 2", 0), node(4, "checkbox", "I currently work here", 1)] });
        obs.results = results;
        obs
    };
    let flipped = |step: u32, was: &str, now: &str| vec![ActionResult { id: format!("s{step}a1"), ok: true, detail: format!("checked: {was} → {now}"), ..Default::default() }];
    agent.step(&id, look_with(Vec::new())).unwrap();
    agent.step(&id, look_with(flipped(1, "false", "true"))).unwrap();
    // The second flip is told; the stronger model is down, and the driving model plans the step all the same.
    let third = agent.step(&id, look_with(flipped(2, "true", "false"))).unwrap();
    assert_eq!(third.status, Status::Working);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 3);
}

/// A model that never answers: it counts how often it was asked and fails the way a request that timed out does.
struct Silent(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Model for Silent {
    fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err(Error::new(ErrorKind::Transport, "read model response: timeout: global"))
    }
    fn name(&self) -> &str {
        "silent"
    }
}

#[test]
fn a_driving_model_that_fails_leaves_the_step_to_the_stronger_model_once() {
    let (driving_asked, stronger_asked) = (std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)), std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let wait = r#"{"status":"working","message":"Waiting.","actions":[{"kind":"wait","ms":100}]}"#;
    let agent = Agent::new(Config::default(), Box::new(Silent(driving_asked.clone()))).with_escalation(Box::new(Planning(wait, stronger_asked.clone())));
    let id = agent.start(Task::new("fill the form"), Profile::default());
    let count = |asked: &std::sync::Arc<std::sync::atomic::AtomicUsize>| asked.load(std::sync::atomic::Ordering::SeqCst);
    // The driving model does not answer: the stronger model plans the step, and the run goes on.
    let first = agent.step(&id, look()).unwrap();
    assert_eq!(first.status, Status::Working);
    assert_eq!(first.actions[0].kind, Kind::Wait { ms: 100 });
    assert_eq!((count(&driving_asked), count(&stronger_asked)), (1, 1));
    // The next step asks the driving model first again: a model that failed once is not given up for the run.
    agent.step(&id, look()).unwrap();
    assert_eq!((count(&driving_asked), count(&stronger_asked)), (2, 2));
}

#[test]
fn a_step_that_both_models_fail_ends_with_both_errors_and_asks_each_model_once() {
    let (driving_asked, stronger_asked) = (std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)), std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let agent = Agent::new(Config::default(), Box::new(Silent(driving_asked.clone()))).with_escalation(Box::new(Silent(stronger_asked.clone())));
    let id = agent.start(Task::new("fill the form"), Profile::default());
    match agent.step(&id, look()) {
        Err(StepError::Model(error)) => {
            assert!(error.message.contains("; the stronger model failed too: read model response"), "{}", error.message);
            assert_eq!(error.kind, ErrorKind::Transport, "the driving model's own kind is kept");
        }
        other => panic!("expected the model error, got {other:?}"),
    }
    // Neither model is asked again for the same step: the driving model is not called back after the stronger one failed.
    assert_eq!((driving_asked.load(std::sync::atomic::Ordering::SeqCst), stronger_asked.load(std::sync::atomic::Ordering::SeqCst)), (1, 1));
    // The step after it starts with the driving model, as every step does: the stronger model is not left to go first.
    assert!(!agent.session(&id).unwrap().lock().unwrap().escalate_next);
}

/// A model that fails its first `down` calls and answers `reply` after them, and counts how often it was asked.
struct Down {
    down: usize,
    reply: &'static str,
    asked: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Model for Down {
    fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
        if self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < self.down {
            return Err(Error::new(ErrorKind::Server, "overloaded"));
        }
        Ok(ModelResponse { content: self.reply.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "down"
    }
}

const WAIT: &str = r#"{"status":"working","message":"Waiting.","actions":[{"kind":"wait","ms":100}]}"#;

/// The stand-in takes a step the driving model failed, and not the stronger model, which is kept for a step the run is stuck at. A
/// driving model that fails again and again is not waited for at every step, and one that answers again drives the run again.
#[test]
fn a_driving_model_that_keeps_failing_rests_while_another_stands_in_and_drives_again_once_it_answers() {
    let asked: Vec<std::sync::Arc<std::sync::atomic::AtomicUsize>> = (0..3).map(|_| Default::default()).collect();
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Down { down: 3, reply: WAIT, asked: asked[0].clone() }))
        .with_stand_in(Box::new(Planning(WAIT, asked[1].clone())))
        .with_escalation(Box::new(Planning(WAIT, asked[2].clone())));
    let id = agent.start(Task::new("fill the form"), Profile::default());
    let count = |at: usize| asked[at].load(std::sync::atomic::Ordering::SeqCst);
    let mut seen = Vec::new();
    for _ in 0..9 {
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        seen.push((count(0), count(1)));
    }
    // It fails steps 1 and 2, rests step 3, fails step 4 and rests to step 7; it answers step 8, and step 9 is its own again.
    assert_eq!(seen, [(1, 1), (2, 2), (2, 3), (3, 4), (3, 5), (3, 6), (3, 7), (4, 7), (5, 7)]);
    assert_eq!(count(2), 0, "the stronger model is for a step the run is stuck at");
}

#[test]
fn a_step_every_model_failed_says_how_each_did_and_the_last_word_is_asked_of_the_one_that_answers() {
    let asked: Vec<std::sync::Arc<std::sync::atomic::AtomicUsize>> = (0..3).map(|_| Default::default()).collect();
    let count = |at: usize| asked[at].load(std::sync::atomic::Ordering::SeqCst);
    let agent = Agent::new(Config::default(), Box::new(Silent(asked[0].clone())))
        .with_escalation(Box::new(Down { down: 9, reply: WAIT, asked: asked[1].clone() }))
        .with_stand_in(Box::new(Fixed("not an answer")));
    let id = agent.start(Task::new("fill the form"), Profile::default());
    agent.session(&id).unwrap().lock().unwrap().escalate_next = true;
    match agent.step(&id, look()) {
        Err(StepError::Model(error)) => {
            assert!(error.timed_out(), "the driving model's own failure comes first: {}", error.message);
            assert!(error.message.contains("; the stronger model failed too: overloaded; the stand-in model failed too: "), "{}", error.message);
        }
        other => panic!("expected the model error, got {other:?}"),
    }
    assert_eq!((count(0), count(1)), (1, 1));
    // A run that ends while its driving model is down still has its last word, from the model that stands in.
    let last = r#"{"status":"done","message":"Ended.","answer":"Two of the three are set.","actions":[]}"#;
    let agent = Agent::new(Config::default(), Box::new(Silent(asked[0].clone()))).with_stand_in(Box::new(Fixed(last)));
    let mut task = Task::new("fill the form");
    task.persistence.max_steps = 0;
    let id = agent.start(task, Profile::default());
    let ended = agent.step(&id, look()).unwrap();
    assert_eq!((ended.status, ended.answer.as_deref()), (Status::Stuck, Some("Two of the three are set.")));
}

#[test]
fn a_driving_model_that_fails_with_no_stronger_model_to_ask_ends_the_step_as_it_did() {
    let driving_asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let agent = Agent::new(Config::default(), Box::new(Silent(driving_asked.clone())));
    let id = agent.start(Task::new("fill the form"), Profile::default());
    match agent.step(&id, look()) {
        Err(StepError::Model(error)) => assert_eq!(error.message, "read model response: timeout: global"),
        other => panic!("expected the model error, got {other:?}"),
    }
    assert_eq!(driving_asked.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn a_control_the_run_keeps_flipping_is_told_to_the_model_with_a_picture_and_then_ends_the_run() {
    use crate::page::{PageMap, PageNode};
    struct Seeing(std::sync::Arc<std::sync::Mutex<Vec<(usize, String)>>>);
    impl Model for Seeing {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            let last = request.messages.last().unwrap();
            self.0.lock().unwrap().push((last.images.len(), last.text.clone()));
            Ok(ModelResponse { content: r#"{"status":"working","message":"Ticking.","actions":[{"kind":"click","target":4,"label":"I currently work here"}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "seeing"
        }
    }
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 3, max_stale: 100, ..Config::default() }, Box::new(Seeing(calls.clone())));
    let mut task = Task::new("fill the form");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
    // The same checkbox in each of two entries: the model is told which one by its section.
    let page = || PageMap { nodes: vec![node(1, "group", "Work Experience 1", 0), node(2, "checkbox", "I currently work here", 1), node(3, "group", "Work Experience 2", 0), node(4, "checkbox", "I currently work here", 1)] };
    let flipped = |step: u32, now: &str, was: &str| vec![ActionResult { id: format!("s{step}a1"), ok: true, detail: format!("checked: {was} → {now}"), ..Default::default() }];
    let look_with = |results: Vec<ActionResult>| {
        let mut obs = look();
        obs.page = Some(page());
        obs.results = results;
        obs
    };
    agent.step(&id, look_with(Vec::new())).unwrap();
    // The second flip is the one told.
    agent.step(&id, look_with(flipped(1, "true", "false"))).unwrap();
    assert_eq!(calls.lock().unwrap().len(), 2);
    let third = agent.step(&id, look_with(flipped(2, "false", "true"))).unwrap();
    assert_eq!(third.status, Status::Working);
    {
        let calls = calls.lock().unwrap();
        assert!(!calls[1].1.contains("You have now changed"), "{}", calls[1].1);
        assert_eq!(calls[2].0, 1, "the screen comes with it");
        assert!(calls[2].1.contains("You have now changed checkbox \"I currently work here\" in \"Work Experience 2\" 2 times (false → true; true → false)"), "{}", calls[2].1);
    }
    // The flip after that ends the run, and says which control.
    let fourth = agent.step(&id, look_with(flipped(3, "true", "false"))).unwrap();
    assert_eq!(fourth.status, Status::Stuck);
    let stop = fourth.stop.unwrap();
    assert_eq!(stop.reason, StopReason::NoProgress);
    assert!(stop.problem.contains("I currently work here") && stop.problem.contains("would not settle"), "{}", stop.problem);
    // The step that ended it planned nothing: the one call made is for the run's last word.
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 4, "one model call, for the run's last word");
    assert!(calls[3].1.contains("The run is ending now: The run changed"), "{}", calls[3].1);
}
