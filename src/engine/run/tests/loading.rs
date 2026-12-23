use super::questions::LoadingWhile;
use super::*;

#[test]
fn a_page_the_decision_model_says_is_still_loading_is_waited_for_with_no_model_call_and_then_told_to_the_model_with_a_picture() {
    use crate::page::{PageMap, PageNode};
    struct Counting(std::sync::Arc<std::sync::Mutex<Vec<(usize, String)>>>);
    impl Model for Counting {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            let last = request.messages.last().unwrap();
            self.0.lock().unwrap().push((last.images.len(), last.text.clone()));
            Ok(ModelResponse { content: r#"{"status":"working","message":"Looking.","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "counting"
        }
    }
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let loading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let agent = Agent::new(Config { hollow_waits: 2, hollow_wait_ms: 100, max_stale: 100, ..Config::default() }, Box::new(Counting(calls.clone()))).with_decider(Box::new(LoadingWhile(loading.clone())));
    let mut task = Task::new("go");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() };
    let page = || {
        let mut obs = look();
        obs.url = "https://example.test/".to_string();
        obs.page = Some(PageMap { nodes: vec![node(1, "banner", "", 0), node(2, "link", "home", 1), node(3, "button", "Sign In", 1)] });
        obs
    };
    // The decision model says it is loading, twice: waited for, longer each time, and the model is not asked.
    assert_eq!(agent.step(&id, page()).unwrap().actions[0].kind, Kind::Wait { ms: 100 });
    assert_eq!(agent.step(&id, page()).unwrap().actions[0].kind, Kind::Wait { ms: 200 });
    assert!(calls.lock().unwrap().is_empty());
    // Still loading: the model is told, and in hybrid mode shown the screen.
    agent.step(&id, page()).unwrap();
    {
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, 1, "a picture comes with it");
        assert!(calls[0].1.contains("looked unfinished") && calls[0].1.contains("Look at the picture of the screen closely this time, since the page has looked unfinished"), "{}", calls[0].1);
    }
    // The decision model says it is ready: the count ends, and the model is asked as usual. The same map is not what decided it.
    loading.store(false, std::sync::atomic::Ordering::SeqCst);
    agent.step(&id, page()).unwrap();
    assert_eq!(agent.session(&id).unwrap().lock().unwrap().hollow_waits, 0);
    assert_eq!(calls.lock().unwrap().len(), 2);
}

/// The browser let a look go with nothing drawn. Blank to the decision model, the page is loaded once more with no model call, and then
/// the model is told, with the browser's reason. A page the decision model sees something on is not asked about again.
#[test]
fn a_page_the_browser_says_drew_nothing_is_loaded_once_more_and_then_told_to_the_model_with_the_reason() {
    use crate::observe::PageLoad;
    use crate::page::PageMap;
    struct Counting(std::sync::Arc<std::sync::Mutex<Vec<(usize, String)>>>);
    impl Model for Counting {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            let last = request.messages.last().unwrap();
            self.0.lock().unwrap().push((last.images.len(), last.text.clone()));
            Ok(ModelResponse { content: r#"{"status":"working","message":"Looking.","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "counting"
        }
    }
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let loading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Counting(calls.clone()))).with_decider(Box::new(LoadingWhile(loading.clone())));
    let mut task = Task::new("go");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let page = |url: &str| {
        let mut obs = look();
        obs.url = url.to_string();
        obs.page = Some(PageMap::default());
        obs.load = Some(PageLoad { held_ms: 3_000, stalled: true, why: "its main script failed".to_string(), ..Default::default() });
        obs
    };
    let url = "https://example.test/one";
    assert_eq!(agent.step(&id, page(url)).unwrap().actions[0].kind, Kind::Navigate { url: url.to_string() });
    assert!(calls.lock().unwrap().is_empty());
    agent.step(&id, page(url)).unwrap();
    {
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, 1, "a picture comes with it");
        assert!(calls[0].1.contains("drew no text or picture") && calls[0].1.contains("its main script failed") && calls[0].1.contains("loaded once more"), "{}", calls[0].1);
    }
    // Something shows, in what the browser's word does not cover: the look goes on, and the page is not asked about again.
    loading.store(false, std::sync::atomic::Ordering::SeqCst);
    let other = "https://example.test/two";
    agent.step(&id, page(other)).unwrap();
    assert_eq!(agent.session(&id).unwrap().lock().unwrap().seen_drawn.as_deref(), Some(other));
    assert!(calls.lock().unwrap()[1].1.contains("Go by the picture"));
}

/// A page with next to nothing outside its header is not taken for one still loading by the look of what it holds: the decision model
/// says it is ready (a search page, whose form sits in its header), and the model is asked at once.
#[test]
fn a_page_whose_form_sits_in_its_header_is_not_waited_for_when_the_decision_model_says_it_is_ready() {
    use crate::page::{PageMap, PageNode};
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let plan = r#"{"status":"working","message":"Searching.","actions":[{"kind":"wait","ms":100}]}"#;
    let loading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone()))).with_decider(Box::new(LoadingWhile(loading)));
    let id = agent.start(Task::new("search"), Profile::default());
    let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() };
    let mut obs = look();
    obs.url = "https://example.test/".to_string();
    obs.page = Some(PageMap { nodes: vec![node(1, "banner", "", 0), node(2, "textbox", "Search", 1), node(3, "button", "Search", 1), node(4, "text", "Find what you need", 0)] });
    let step = agent.step(&id, obs).unwrap();
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "the model looked at once");
    assert_eq!(step.status, Status::Working);
}

/// A page the browser knows to be at rest is not asked about: only one that may still bring something, that shows next to nothing, or
/// that says it is at work is.
#[test]
fn the_decision_model_is_asked_whether_a_page_loads_only_when_the_browser_does_not_know() {
    use crate::observe::PageLoad;
    use crate::page::{PageMap, PageNode};
    let asked_of = |load: PageLoad, change: &dyn Fn(&mut Vec<PageNode>)| {
        let model = Planning(r#"{"status":"working","message":"Looking.","actions":[{"kind":"click","target":2}]}"#, Default::default());
        let (decider, questions) = crate::testing::Asked::of(&[]);
        let agent = Agent::new(Config::default(), Box::new(model)).with_decider(decider);
        let mut task = Task::new("open the first one");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.url = "https://example.test/".to_string();
        let mut page = buttons(1, &["Open", "Share", "Remove"]);
        change(&mut page.nodes);
        obs.page = Some(PageMap { nodes: page.nodes });
        obs.load = Some(load);
        agent.step(&id, obs).unwrap();
        let questions = questions.lock().unwrap();
        questions.iter().filter(|question| question.contains("loading")).count()
    };
    let known = PageLoad { drawn: true, idle: true, at_rest: true, ..Default::default() };
    let as_it_is = |_: &mut Vec<PageNode>| {};
    assert_eq!(asked_of(known.clone(), &as_it_is), 0);
    assert_eq!(asked_of(PageLoad { at_rest: false, ..known.clone() }, &as_it_is), 1, "something may still come");
    assert_eq!(asked_of(known.clone(), &|nodes| nodes.truncate(3)), 1, "a page with next to nothing on it may be one that has yet to begin");
    assert_eq!(asked_of(known.clone(), &|nodes| nodes[0].role = "progressbar".into()), 1, "it says it is at work");
    assert_eq!(asked_of(known, &|nodes| nodes[1].states.push("busy".into())), 1, "a part of it says so");
}

/// A model that plans the same thing every time and counts how often it was asked.
pub(super) struct Planning(pub(super) &'static str, pub(super) std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Model for Planning {
    fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(ModelResponse { content: self.0.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "planning"
    }
}

pub(super) fn buttons(first: u32, names: &[&str]) -> crate::page::PageMap {
    use crate::page::{PageMap, PageNode};
    let mut nodes = vec![PageNode { id: first, role: "heading".into(), name: "Application".into(), x: 10.0, y: 5.0, w: 100.0, h: 10.0, ..Default::default() }];
    nodes.extend(names.iter().enumerate().map(|(i, name)| PageNode { id: first + 1 + i as u32, role: "button".into(), name: name.to_string(), x: 10.0, y: 20.0 + 15.0 * i as f64, w: 30.0, h: 10.0, ..Default::default() }));
    PageMap { nodes }
}

#[test]
fn what_the_browser_held_back_when_the_page_changed_goes_on_found_again_with_no_model_call() {
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let plan = r#"{"status":"working","message":"Clicking.","actions":[{"kind":"click","target":2,"label":"A"},{"kind":"click","target":3,"label":"B"},{"kind":"click","target":4,"label":"C"}]}"#;
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone())));
    let id = agent.start(Task::new("click them"), Profile::default());
    let mut obs = look();
    obs.page = Some(buttons(1, &["A", "B", "C"]));
    let first = agent.step(&id, obs).unwrap();
    // The browser is told to hold the rest when the page changes under an action; the first has nothing before it.
    assert_eq!(first.actions.iter().map(|a| (a.id.as_str(), a.hold_on_change)).collect::<Vec<_>>(), vec![("s1a1", false), ("s1a2", true), ("s1a3", true)]);
    // A redraw after the first click: the page is numbered afresh, ten higher, and the other two did not run.
    let mut obs = look();
    obs.page = Some(buttons(11, &["A", "B", "C"]));
    obs.results = vec![
        ActionResult { id: "s1a1".into(), ok: true, effect: "the page changed: 9 added (heading \"Work Experience 2\"), 0 removed".into(), ..Default::default() },
        ActionResult { id: "s1a2".into(), ok: false, held: true, error: "not run: the page changed after s1a1".into(), ..Default::default() },
        ActionResult { id: "s1a3".into(), ok: false, held: true, error: "not run: the page changed after s1a1".into(), ..Default::default() },
    ];
    let second = agent.step(&id, obs).unwrap();
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "no model call for what the browser held");
    assert_eq!(second.status, Status::Working);
    assert_eq!(second.actions.iter().map(|a| (a.id.as_str(), a.target.as_ref().map(|t| t.id), a.hold_on_change)).collect::<Vec<_>>(), vec![("s1a2", Some(13), false), ("s1a3", Some(14), true)]);
    // The look after those is the plan's last: the model is asked, and told what the redraw did.
    let mut obs = look();
    obs.page = Some(buttons(11, &["A", "B", "C"]));
    obs.results = vec![ActionResult { id: "s1a2".into(), ok: true, ..Default::default() }, ActionResult { id: "s1a3".into(), ok: true, ..Default::default() }];
    agent.step(&id, obs).unwrap();
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn what_the_browser_held_is_not_lost_to_a_page_still_loading_or_to_a_click_that_waits_behind_it() {
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let loading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let plan = r#"{"status":"working","message":"Clicking.","actions":[{"kind":"click","target":2,"label":"A"},{"kind":"click","target":3,"label":"B"},{"kind":"click","target":null,"x":null,"y":null,"label":"Mobile"}]}"#;
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone()))).with_decider(Box::new(LoadingWhile(loading.clone())));
    let mut task = Task::new("click them");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let here = || Observation { url: "https://example.test/apply".into(), ..look() };
    let mut obs = here();
    obs.page = Some(buttons(1, &["A", "B"]));
    // A and B go out; the click named by words waits behind them for the look after.
    let first = agent.step(&id, obs).unwrap();
    assert_eq!(first.actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["s1a1", "s1a2"]);
    let held = |ids: &[&str]| -> Vec<ActionResult> {
        let mut results = vec![ActionResult { id: "s1a1".into(), ok: true, effect: "the page changed: 3 added, 0 removed".into(), ..Default::default() }];
        results.extend(ids.iter().map(|id| ActionResult { id: id.to_string(), ok: false, held: true, error: "not run: the page changed after s1a1".into(), ..Default::default() }));
        results
    };
    // B was held, and the page is still loading (only its frame), as the decision model says: it is waited for, and B is not lost.
    loading.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut obs = here();
    obs.page = Some(crate::page::PageMap { nodes: vec![crate::page::PageNode { id: 1, role: "banner".into(), x: 0.0, y: 0.0, w: 100.0, h: 10.0, ..Default::default() }] });
    obs.results = held(&["s1a2"]);
    let waiting = agent.step(&id, obs).unwrap();
    assert!(matches!(waiting.actions[0].kind, Kind::Wait { .. }), "{:?}", waiting.actions);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    loading.store(false, std::sync::atomic::Ordering::SeqCst);
    // The page is there: B goes out found again, with the click named by words still behind it, and the model is not asked.
    let mut obs = here();
    obs.page = Some(buttons(11, &["A", "B"]));
    let resumed = agent.step(&id, obs).unwrap();
    assert_eq!(resumed.actions.iter().map(|a| (a.id.as_str(), a.target.as_ref().map(|t| t.id))).collect::<Vec<_>>(), vec![("s1a2", Some(13))]);
    assert!(agent.session(&id).unwrap().lock().unwrap().continuation, "the click that waits is still to come");
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    // With the option on the map the click goes out bound to it, in the same plan, with no model call.
    let mut obs = here();
    let node = |id: u32, role: &str, name: &str, y: f64| crate::page::PageNode { id, role: role.into(), name: name.into(), x: 10.0, y, w: 30.0, h: 10.0, ..Default::default() };
    obs.page = Some(crate::page::PageMap { nodes: vec![node(11, "heading", "Application", 5.0), node(12, "button", "A", 20.0), node(13, "button", "B", 35.0), node(14, "option", "Mobile", 50.0)] });
    obs.results = vec![ActionResult { id: "s1a2".into(), ok: true, ..Default::default() }];
    let last = agent.step(&id, obs).unwrap();
    assert_eq!(last.actions.iter().map(|a| (a.id.as_str(), a.target.as_ref().map(|t| t.id))).collect::<Vec<_>>(), vec![("s1a3", Some(14))]);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn a_click_named_by_words_is_never_sent_without_a_map_to_find_its_control_on() {
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let plan = r#"{"status":"working","message":"Choosing.","actions":[{"kind":"click","target":2,"label":"Phone Device Type"},{"kind":"click","target":null,"x":null,"y":null,"label":"Mobile"}]}"#;
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone())));
    let mut task = Task::new("fill the form");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    obs.page = Some(buttons(1, &["Phone Device Type"]));
    agent.step(&id, obs).unwrap();
    // The look after the click carries no map: nothing is sent in place of the control, and the model looks.
    let mut obs = look();
    obs.results = vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }];
    let second = agent.step(&id, obs).unwrap();
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2, "the model is asked");
    assert!(second.actions.iter().all(|action| !matches!(action.kind, Kind::Click { x, y, .. } if x == 0.0 && y == 0.0)), "{:?}", second.actions);
}

/// A look after a step that did nothing to the page (a connected tool, a wait, or nothing), of the page last found loaded, is not
/// asked whether it is still loading: nothing began to load it. A look after a step that acted on the page is asked again
/// (`a_page_found_loaded_is_not_asked_again_after_a_wait_and_is_after_a_click`).
#[test]
fn a_page_found_loaded_is_not_asked_about_again_after_a_step_that_did_nothing_to_it() {
    use crate::page::{PageMap, PageNode};
    let (decider, questions) = crate::testing::Asked::of(&[]);
    let model = Box::new(Fixed(r#"{"status":"working","message":"Thinking.","actions":[]}"#));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let mut task = Task::new("go");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let page = |done: &[&str]| {
        let mut obs = look();
        obs.url = "https://example.test/".to_string();
        obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "button".into(), name: "Go".into(), x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() }] });
        obs.results = done.iter().map(|id| ActionResult { id: id.to_string(), ok: true, ..Default::default() }).collect();
        obs
    };
    let loading = crate::verify::loading_question().instructions;
    let asked = || questions.lock().unwrap().iter().filter(|question| **question == loading).count();
    for _ in 0..3 {
        agent.step(&id, page(&[])).unwrap();
    }
    assert_eq!(asked(), 1, "asked at the first look only");
    agent.step(&id, page(&["s3a1"])).unwrap();
    assert_eq!(asked(), 1, "nor after the wait the harness put in for an answer with no action");
}

/// A run waited seventeen times on a page found loaded, and the page was asked about at each look (2026-12-10). A page found loaded
/// is not asked about again after a step that did nothing to it (a wait), and is again after one that may have (a click).
#[test]
fn a_page_found_loaded_is_not_asked_again_after_a_wait_and_is_after_a_click() {
    use crate::page::{PageMap, PageNode};
    let wait = r#"{"status":"working","message":"Waiting.","actions":[{"kind":"wait","ms":100}]}"#;
    let click = r#"{"status":"working","message":"Opening.","actions":[{"kind":"click","x":15,"y":15,"label":"Sign In"}]}"#;
    let (model, _) = crate::testing::Sequenced::new(&[wait, wait, wait, click, wait]);
    let loading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let asked = std::sync::Arc::new(std::sync::Mutex::new(0usize));
    struct Counted(LoadingWhile, std::sync::Arc<std::sync::Mutex<usize>>);
    impl crate::ports::Decider for Counted {
        fn decide(&self, decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, Error> {
            if decision.questions.contains_key(crate::verify::ASK_LOADING) {
                *self.1.lock().unwrap() += 1;
            }
            self.0.decide(decision)
        }
        fn name(&self) -> &str {
            "counted"
        }
    }
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(Box::new(Counted(LoadingWhile(loading), asked.clone())));
    let mut task = Task::new("go");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let node = |id: u32, role: &str, name: &str| PageNode { id, role: role.into(), name: name.into(), depth: 1, x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() };
    let page = |done: &[&str]| {
        let mut obs = crate::testing::look(false, done);
        obs.url = "https://example.test/".to_string();
        obs.page = Some(PageMap { nodes: vec![node(1, "heading", "Welcome"), node(2, "button", "Sign In")] });
        obs
    };
    agent.step(&id, page(&[])).unwrap();
    assert_eq!(*asked.lock().unwrap(), 1, "the first look is asked about");
    agent.step(&id, page(&["s1a1"])).unwrap();
    agent.step(&id, page(&["s2a1"])).unwrap();
    agent.step(&id, page(&["s3a1"])).unwrap();
    assert_eq!(*asked.lock().unwrap(), 1, "the looks after waits are not");
    agent.step(&id, page(&["s4a1"])).unwrap();
    assert_eq!(*asked.lock().unwrap(), 2, "the look after a click is");
}
