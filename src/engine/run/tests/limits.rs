use super::*;

#[test]
fn a_screen_that_never_changes_ends_the_run() {
    let reply = r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#;
    let agent = Agent::new(Config { max_stale: 2, ..Config::default() }, Box::new(Fixed(reply)));
    let id = agent.start(Task::new("wait"), Profile::default());
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    let third = agent.step(&id, look()).unwrap();
    assert_eq!(third.status, Status::Stuck);
    assert_eq!(third.stop.unwrap().reason, StopReason::NoChange);
    let mut wrong = look();
    wrong.viewport.width = 500;
    let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
    let id = agent.start(Task::new("wait"), Profile::default());
    assert!(matches!(agent.step(&id, wrong), Err(StepError::BadObservation(_))));
}

/// A run the harness ends is asked once for its last word, which is its answer; a last word
/// with no answer leaves the memo, as before.
#[test]
fn a_run_the_harness_ends_has_its_last_word_for_an_answer() {
    let wait = r#"{"status":"working","message":"","memo":"The price is on the page.","actions":[{"kind":"wait","ms":100}]}"#;
    let last = r#"{"status":"done","message":"Found.","answer":"$1,980","actions":[]}"#;
    let (model, seen) = crate::testing::Sequenced::new(&[wait, wait, last]);
    let agent = Agent::new(Config { max_stale: 2, ..Config::default() }, model);
    let id = agent.start(Task::new("find the price"), Profile::default());
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    let ended = agent.step(&id, look()).unwrap();
    assert_eq!(ended.status, Status::Stuck);
    assert_eq!(ended.stop.unwrap().reason, StopReason::NoChange);
    assert_eq!(ended.answer.as_deref(), Some("$1,980"));
    assert!(seen.lock().unwrap()[2].contains("The run is ending now: The page did not change for 2 steps in a row."));
    let agent = Agent::new(Config { max_stale: 2, ..Config::default() }, Box::new(Fixed(wait)));
    let id = agent.start(Task::new("find the price"), Profile::default());
    agent.step(&id, look()).unwrap();
    agent.step(&id, look()).unwrap();
    let ended = agent.step(&id, look()).unwrap();
    assert_eq!(ended.answer.as_deref(), Some("What the run found so far, from its notes: The price is on the page."));
}

/// A stop the gate sends back is answered with a pause, and the look after it is the harness's:
/// it does not count toward a page that stopped changing, which ended runs that asked to stop
/// with no answer. The same stop again on the same screen, with nothing done since, stands as
/// the model's own stop, with what it found (not tested here: the gate's tests).
#[test]
fn a_stop_sent_back_does_not_count_toward_a_page_that_stopped_changing() {
    let stop = r#"{"status":"stuck","message":"Nothing works.","answer":"The list is not open yet.","stop":{"reason":"other","problem":"The link does nothing.","action":"Open it yourself."},"actions":[]}"#;
    let agent = Agent::new(Config { max_stale: 1, ..Config::default() }, Box::new(Fixed(stop)));
    let mut task = Task::new("open the list");
    task.autonomy = crate::task::Autonomy::Auto;
    task.persistence = crate::task::Persistence::relentless();
    let id = agent.start(task, Profile::default());
    let first = agent.step(&id, look()).unwrap();
    assert_eq!(first.status, Status::Working);
    assert!(matches!(first.actions[0].kind, Kind::Wait { .. }));
    // The look after the pause shows the same screen: the run ends on the model's stop, not on a page that did not change.
    let second = agent.step(&id, look()).unwrap();
    assert_eq!((second.status, second.stop.map(|stop| stop.reason)), (Status::Stuck, Some(StopReason::Other)));
    assert_eq!(second.answer.as_deref(), Some("The list is not open yet."));
}

/// A run read the options of a form one by one, six `read` actions in a row, and the stale
/// count ended it as a page that stopped responding: a read leaves the page as it was.
#[test]
fn actions_that_only_read_the_page_do_not_count_as_a_page_that_never_changes() {
    use crate::page::{PageMap, PageNode};
    let reply = r#"{"status":"working","message":"Reading.","actions":[{"kind":"read","target":2}]}"#;
    let agent = Agent::new(Config { max_stale: 2, ..Config::default() }, Box::new(Fixed(reply)));
    let mut task = Task::new("read the options");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let page = PageMap {
        nodes: vec![
            PageNode { id: 1, role: "button".into(), name: "Go".into(), x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() },
            PageNode { id: 2, role: "text".into(), name: "A paragraph cut short…".into(), y: 30.0, w: 50.0, h: 10.0, ..Default::default() },
        ],
    };
    for _ in 0..4 {
        let mut obs = look();
        obs.page = Some(page.clone());
        let step = agent.step(&id, obs).unwrap();
        assert_eq!(step.status, Status::Working);
        assert!(matches!(step.actions[0].kind, Kind::Read), "{:?}", step.actions);
    }
}

/// In hybrid mode a picture of the screen comes with every look, as a person sees the page; a sign that the
/// map was not enough (an action that missed what it aimed at, a page with no map) adds a note saying what to
/// look at closely. In DOM mode there is never one.
#[test]
fn in_hybrid_mode_a_picture_comes_with_every_look_and_a_signal_says_what_to_look_at() {
    use crate::observe::ActionResult;
    use crate::page::{PageMap, PageNode};
    use std::sync::{Arc, Mutex};
    struct Seeing(Arc<Mutex<Vec<(usize, String)>>>);
    impl Model for Seeing {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            let last = request.messages.last();
            self.0.lock().unwrap().push((last.map(|m| m.images.len()).unwrap_or(0), last.map(|m| m.text.clone()).unwrap_or_default()));
            Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "seeing"
        }
    }
    let page = PageMap {
        nodes: (1..=8).map(|i| PageNode { id: i, role: "button".into(), name: format!("Go {i}"), x: 10.0, y: 10.0 * i as f64, w: 20.0, h: 8.0, ..Default::default() }).collect(),
    };
    for (mode, wants) in [(crate::task::Mode::Hybrid, 1), (crate::task::Mode::Dom, 0)] {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Seeing(seen.clone())));
        let mut task = Task::new("press go");
        task.mode = mode;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.page = Some(page.clone());
        assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
        let mut obs = look();
        obs.page = Some(page.clone());
        obs.results = vec![ActionResult { id: "s1a1".into(), ok: false, error: "[3] link \"1\" is covered by DIV".into(), ..Default::default() }];
        assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
        let mut obs = look();
        obs.page = Some(page.clone());
        assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.iter().map(|(images, _)| *images).collect::<Vec<_>>(), vec![wants; 3], "{mode:?}");
        // Only a look that has a sign of its own says what to look at.
        let told = |at: usize| seen[at].1.contains("Look at the picture of the screen closely this time");
        assert_eq!((told(0), told(1), told(2)), (false, wants == 1, false), "{mode:?}");
    }
    // No map at all: a DOM-mode run ends, a hybrid one looks at the picture.
    let seen = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Seeing(seen.clone())));
    let mut task = Task::new("press go");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let step = agent.step(&id, look()).unwrap();
    assert_eq!(step.status, Status::Working);
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].0, 1);
    assert!(seen[0].1.contains("the browser sent no map for this page"), "{}", seen[0].1);
}

/// Lines read off the screen are not the page's own: a map of one control with many words beside it lists them apart, and nothing
/// counts the nodes of the map to say it is too thin.
#[test]
fn lines_read_off_the_screen_are_listed_apart_from_the_map_of_a_page() {
    use crate::page::{PageMap, PageNode, SEEN};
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
    let words = |count: u32| -> Vec<PageNode> { (1..=count).map(|i| PageNode { id: 100 + i, role: SEEN.into(), name: format!("Row {i}"), x: 10.0, y: 40.0 + 20.0 * i as f64, w: 60.0, h: 12.0, ..Default::default() }).collect() };
    let texts = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Seeing(texts.clone())));
    let mut task = Task::new("press go");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    let mut nodes = vec![PageNode { id: 1, role: "button".into(), name: "Go".into(), x: 10.0, y: 10.0, w: 20.0, h: 8.0, ..Default::default() }];
    nodes.extend(words(8));
    obs.page = Some(PageMap { nodes });
    assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
    let texts = texts.lock().unwrap();
    assert!(texts[0].contains("SEEN ON THE SCREEN") && texts[0].contains("seen[105] \"Row 5\""), "{}", texts[0]);
    assert!(!texts[0].contains("too thin"), "no count of the map's nodes says it is thin: {}", texts[0]);
}

/// The same failure twice in a row, and a choose on a list the page draws, say what to look at in the picture.
#[test]
fn in_hybrid_mode_a_repeated_failure_and_a_custom_dropdown_say_what_to_look_at() {
    use crate::observe::ActionResult;
    use crate::page::{PageMap, PageNode};
    use std::sync::{Arc, Mutex};
    struct Seeing(Arc<Mutex<Vec<(usize, String)>>>);
    impl Model for Seeing {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            let last = request.messages.last();
            self.0.lock().unwrap().push((last.map(|m| m.images.len()).unwrap_or(0), last.map(|m| m.text.clone()).unwrap_or_default()));
            Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "seeing"
        }
    }
    let seen = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Seeing(seen.clone())));
    let mut task = Task::new("press go");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let page = PageMap {
        nodes: (1..=8).map(|i| PageNode { id: i, role: "button".into(), name: format!("Go {i}"), x: 10.0, y: 10.0 * i as f64, w: 20.0, h: 8.0, ..Default::default() }).collect(),
    };
    let failed = |error: &str| vec![ActionResult { id: "s1a1".into(), ok: false, error: error.into(), ..Default::default() }];
    for (error, signal) in [
        (None, false),
        (Some("something broke"), false),
        (Some("something broke"), true),
        (Some("the focused control is not a dropdown (it is a textbox): click the option"), true),
        (None, false),
    ] {
        let mut obs = look();
        obs.page = Some(page.clone());
        obs.results = error.map(failed).unwrap_or_default();
        assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
        let (images, text) = seen.lock().unwrap().last().cloned().unwrap();
        assert_eq!(images, 1, "{error:?}: the picture comes every look");
        assert_eq!(text.contains("Look at the picture of the screen closely this time"), signal, "{error:?}");
    }
}

/// The browser could not photograph a page mid-navigation and the run ended with an error:
/// in DOM mode the map carries the look, so it goes on; in image mode nothing does.
#[test]
fn a_look_without_a_picture_goes_on_in_dom_mode_and_is_refused_in_image_mode() {
    use crate::page::{PageMap, PageNode};
    let reply = r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#;
    let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
    let mut task = Task::new("wait");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    obs.screenshot = String::new();
    obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "button".into(), name: "Go".into(), x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() }] });
    assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
    let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
    let id = agent.start(Task::new("wait"), Profile::default());
    let mut obs = look();
    obs.screenshot = String::new();
    assert!(matches!(agent.step(&id, obs), Err(StepError::BadObservation(_))));
}

#[test]
fn a_step_names_the_actions_and_drops_points_off_screen() {
    let reply = r#"{"observation":"a form","memo":"first look","status":"working","message":"Filling the form.","stop":null,
        "actions":[{"kind":"click","x":10,"y":20},{"kind":"type","text":"hi"},{"kind":"click","x":900,"y":20}]}"#;
    let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
    let id = agent.start(Task::new("fill the form"), Profile::default());
    let step = agent.step(&id, look()).unwrap();
    assert_eq!(step.status, Status::Working);
    assert_eq!(step.number, 1);
    let ids: Vec<&str> = step.actions.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, vec!["s1a1", "s1a2"]);
    assert_eq!(step.dropped.len(), 1);
    assert!(agent.has(&id));
}

#[test]
fn the_step_limit_ends_the_run_and_resume_adds_a_budget() {
    let reply = r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#;
    let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
    let mut task = Task::new("go on for ever");
    task.persistence.max_steps = 2;
    let id = agent.start(task, Profile::default());
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    let third = agent.step(&id, look()).unwrap();
    assert_eq!(third.status, Status::Stuck);
    assert_eq!(third.stop.unwrap().reason, StopReason::StepLimit);
    assert!(third.actions.is_empty());
    agent.resume(&id).unwrap();
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
}

/// What a run's calls cost, in dollars: each call of the driving model, what is spent beside it, and what was before the first.
#[derive(Default)]
struct Costs {
    call: f64,
    beside: f64,
    before: f64,
}

/// Answers with a wait, and keeps what each call was told; asked for its last word, it gives an answer. Each call uses 100 tokens.
struct Priced {
    costs: Costs,
    meter: crate::meter::Meter,
    told: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl Model for Priced {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let told = request.messages.last().map(|message| message.text.clone()).unwrap_or_default();
        let last = told.contains("The run is ending now");
        self.told.lock().unwrap().push(told);
        self.meter.add(crate::ports::Usage { cost: self.costs.call + self.costs.beside, ..Default::default() });
        let content = if last {
            r#"{"status":"done","message":"Ended.","answer":"Two of the three are read.","actions":[]}"#
        } else {
            r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#
        };
        let usage = crate::ports::Usage { input_tokens: 90, output_tokens: 10, cost: self.costs.call, ..Default::default() };
        Ok(ModelResponse { content: content.into(), usage, ..Default::default() })
    }
    fn name(&self) -> &str {
        "priced"
    }
}

/// Steps the run until it ends, and says in how many looks it did, how, and what the model was told on the way.
fn until_it_ends(config: Config, costs: Costs, max_steps: u32) -> (usize, Step, Vec<String>) {
    let (told, meter) = (std::sync::Arc::new(std::sync::Mutex::new(Vec::new())), crate::meter::Meter::default());
    meter.add(crate::ports::Usage { cost: costs.before, ..Default::default() });
    let model = Priced { costs, meter: meter.clone(), told: told.clone() };
    let agent = Agent::new(Config { max_stale: 1_000, ..config }, Box::new(model)).with_meter(meter);
    let mut task = Task::new("read the three pages");
    task.persistence.max_steps = max_steps;
    let id = agent.start(task, Profile::default());
    for looks in 1..=60 {
        let step = agent.step(&id, look()).unwrap();
        if step.status != Status::Working {
            let told = told.lock().unwrap().clone();
            // The person may let it go on, with as much again.
            agent.resume(&id).unwrap();
            assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
            return (looks, step, told);
        }
    }
    panic!("the run went on past its limits");
}

#[test]
fn a_run_that_spent_what_it_may_is_told_as_it_nears_and_ends_with_the_best_answer_it_has() {
    // Ten looks at a cent each are what it may spend: the eleventh ends it, with one call more for its last word.
    let beside = || Costs { beside: 0.01, ..Costs::default() };
    let (looks, step, told) = until_it_ends(Config { cost_limit: Some(0.099), ..Config::default() }, beside(), 50);
    let stop = step.stop.expect("it says why");
    assert_eq!((looks, step.status, stop.reason), (11, Status::Stuck, StopReason::CostLimit));
    assert_eq!(step.answer.as_deref(), Some("Two of the three are read."));
    assert!(stop.problem.starts_with("This task cost $0.10, the most it may cost"), "{}", stop.problem);
    let near: Vec<usize> = told.iter().enumerate().filter(|(_, text)| text.contains("Little is left of what this task may use")).map(|(at, _)| at + 1).collect();
    assert_eq!(near, [9], "told once, when 0.08 of it was spent");
    // Its tokens are a limit of the same kind, and a run with neither limit goes on to its last step.
    let (looks, step, _) = until_it_ends(Config { token_limit: Some(1_000), ..Config::default() }, beside(), 50);
    assert_eq!((looks, step.stop.unwrap().reason), (11, StopReason::TokenLimit));
    let (looks, step, _) = until_it_ends(Config::default(), beside(), 20);
    assert_eq!((looks, step.stop.unwrap().reason), (21, StopReason::StepLimit));
}

#[test]
fn what_a_run_may_spend_leaves_room_for_its_steps_and_counts_the_calls_made_beside_them() {
    let config = || Config { cost_limit: Some(0.5), ..Config::default() };
    // The person chose a driving model at a dollar a step: the step limit ends the run, and not the cost of its first step.
    let (looks, step, _) = until_it_ends(config(), Costs { call: 1.0, ..Costs::default() }, 4);
    assert_eq!((looks, step.stop.unwrap().reason), (5, StopReason::StepLimit));
    // What such a run spends beside its steps still counts: as much again on pictures ends it half way.
    let (looks, step, _) = until_it_ends(config(), Costs { call: 1.0, beside: 1.0, ..Costs::default() }, 4);
    assert_eq!((looks, step.stop.unwrap().reason), (3, StopReason::CostLimit));
    // And so does what was spent before its first step.
    let (looks, step, _) = until_it_ends(config(), Costs { call: 0.001, before: 2.0, ..Costs::default() }, 40);
    assert_eq!((looks, step.stop.unwrap().reason), (1, StopReason::CostLimit));
}

struct OverflowOnce {
    calls: std::sync::Mutex<u32>,
}

impl Model for OverflowOnce {
    fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        if *calls == 2 {
            return Err(Error::new(ErrorKind::ContextWindow, "prompt too long"));
        }
        Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "overflow-once"
    }
}

#[test]
fn a_context_overflow_folds_the_history_and_retries() {
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(OverflowOnce { calls: std::sync::Mutex::new(0) }));
    let id = agent.start(Task::new("go on"), Profile::default());
    // First step records a turn; second step overflows, folds, and succeeds on retry.
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
}

#[test]
fn the_same_failure_step_after_step_ends_the_run() {
    let reply = r#"{"status":"working","message":"","actions":[{"kind":"click","x":5,"y":5}]}"#;
    let agent = Agent::new(Config { max_failed_steps: 2, max_stale: 100, ..Config::default() }, Box::new(Fixed(reply)));
    let id = agent.start(Task::new("click"), Profile::default());
    let refused = |id: &str| ActionResult { id: id.into(), ok: false, error: "the page refused the click".into(), ..Default::default() };
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    let mut second = look();
    second.results = vec![refused("s1a1")];
    assert_eq!(agent.step(&id, second).unwrap().status, Status::Working);
    let mut third = look();
    third.results = vec![refused("s2a1")];
    let step = agent.step(&id, third).unwrap();
    assert_eq!(step.status, Status::Stuck);
    assert_eq!(step.stop.unwrap().reason, StopReason::RepeatedFailure);
    assert!(first_failure(&[refused("a"), ActionResult { id: "b".into(), ok: true, ..Default::default() }]).is_none());
}

#[test]
fn the_same_error_from_different_actions_does_not_end_the_run() {
    let first = r#"{"status":"working","message":"","actions":[{"kind":"click","x":5,"y":5}]}"#;
    let second = r#"{"status":"working","message":"","actions":[{"kind":"click","x":15,"y":15}]}"#;
    let (model, seen) = crate::testing::Sequenced::new(&[first, second, second]);
    let agent = Agent::new(Config { max_failed_steps: 2, max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("find a working link"), Profile::default());
    let mut step = agent.step(&id, look()).unwrap();
    for _ in 0..2 {
        let mut obs = look();
        obs.results = vec![ActionResult { id: step.actions[0].id.clone(), error: "covered".into(), ..Default::default() }];
        step = agent.step(&id, obs).unwrap();
        assert_eq!(step.status, Status::Working);
    }
    assert!(seen.lock().unwrap()[1].contains("change approach"));
}

#[test]
fn switching_tabs_is_progress_even_if_the_pages_look_the_same() {
    use crate::observe::{TabInfo, TabState};

    let reply = r#"{"status":"working","actions":[{"kind":"switch_tab","tab":2}]}"#;
    let agent = Agent::new(Config { max_stale: 1, ..Config::default() }, Box::new(Fixed(reply)));
    let mut task = Task::new("Check the other tab");
    task.tabs = true;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    obs.tabs = vec![TabInfo { number: 1, ..Default::default() }, TabInfo { number: 2, state: TabState::Left, ..Default::default() }];
    let step = agent.step(&id, obs.clone()).unwrap();
    assert_eq!(step.status, Status::Working);
    obs.tabs[0].state = TabState::Left;
    obs.tabs[1].state = TabState::Here;
    obs.results = vec![ActionResult { id: step.actions[0].id.clone(), ok: true, ..Default::default() }];
    assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
}

#[test]
fn a_configured_escalation_model_can_replan_before_repeated_failure_ends_the_run() {
    let click = r#"{"status":"working","actions":[{"kind":"click","x":5,"y":5}]}"#;
    let navigate = r#"{"status":"working","actions":[{"kind":"navigate","url":"https://source.example/details"}]}"#;
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Fixed(click)))
        .with_escalation(Box::new(Fixed(navigate)));
    let id = agent.start(Task::new("Open the details"), Profile::default());
    let mut step = agent.step(&id, look()).unwrap();
    for _ in 0..2 {
        let mut obs = look();
        obs.results = vec![ActionResult { id: step.actions[0].id.clone(), error: "covered".into(), ..Default::default() }];
        step = agent.step(&id, obs).unwrap();
        assert_eq!(step.status, Status::Working);
    }
    assert!(matches!(&step.actions[0].kind, Kind::Navigate { .. }));
}

#[test]
fn background_eval_progress_is_independent_of_pixels_but_an_identical_loop_stops() {
    let reply = r#"{"status":"working","message":"Computing.","actions":[{"kind":"eval","origin":null,"source":"return sid.rows.length"}]}"#;
    let agent = Agent::new(Config{max_stale:2, repeat_stop:3,..Default::default()},Box::new(Fixed(reply)));
    let mut task = Task::new("check collected data");
    task.browser.session=true;
    let id=agent.start(task,Profile::default());
    let mut step=agent.step(&id,look()).unwrap();
    for n in [1,2,3,4,5,6,7,7,7] {
        assert_eq!(step.status,Status::Working,"{}",step.message);
        assert!(matches!(step.actions[0].kind,Kind::Eval{..}),"{:?}",step.actions);
        let mut obs=look();
        obs.results.push(crate::observe::ActionResult{id:step.actions[0].id.clone(),ok:true,detail:n.to_string(),..Default::default()});
        step=agent.step(&id,obs).unwrap();
    }
    assert_eq!(step.status,Status::Stuck,"{}",step.message);
}

#[test]
fn forty_link_destinations_survive_an_unchecked_step() {
    use crate::page::{PageMap,PageNode};
    let actions:Vec<_>=(1..=40).map(|id|serde_json::json!({"kind":"read","target":id})).collect();
    let reply=serde_json::json!({"status":"working","message":"Reading.","actions":actions}).to_string();
    let (model,_)=crate::testing::Sequenced::new(&[&reply]);
    let agent=Agent::new(Config{unchecked_actions:6,..Default::default()},model);
    let mut task=Task::new("read these links");
    task.mode=crate::task::Mode::Dom;
    let id=agent.start(task,Profile::default());
    let mut obs=look();
    let page=PageMap{nodes:(1..=40).map(|id|PageNode{id,role:"link".into(),name:format!("Item {id}"),
        href:format!("https://example.org/listing/{id}"),x:1.,y:2.,w:22.,h:10.,..Default::default()}).collect()};
    assert!(page.text(&obs.viewport).contains("href=https://example.org/listing/40"));
    let secret=PageNode{role:"link".into(),href:"https://example.org/?access_token=private".into(),..Default::default()};
    assert!(!secret.plain_line().contains("private"));
    obs.page=Some(page);
    let step=agent.step(&id,obs).unwrap();
    assert_eq!(step.actions.len(),40,"{:?}",step.dropped);
}
