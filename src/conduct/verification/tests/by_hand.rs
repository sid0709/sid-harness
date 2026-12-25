//! A person who types their sign-in on the run's page: no model is asked anything meanwhile, none is told what they typed, and in auto mode
//! the run goes on by itself once the page has left the form.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::observe::Focus;
use crate::testing::Asked;

const STOPS_FOR_A_SIGN_IN: &str = r#"{"status":"need_person","message":"The site asks for your sign-in.","stop":{"reason":"credentials","problem":"The site asks for your sign-in.","action":"Sign in on the page."},"actions":[]}"#;
/// What the person types there, which nobody else may read.
const TYPED: [&str; 3] = ["kim.example", "Quiet-Harbour-7", "482913"];

/// A look of the site's form while `value` stands in its field.
fn form(url: &str, field: &str, value: &str, beside: &[(&str, &str)]) -> Observation {
    let mut lines = beside.to_vec();
    lines.extend([("textbox", field), ("button", "Next")]);
    let mut obs = page(&lines);
    obs.url = url.into();
    let node = obs.page.as_mut().unwrap().nodes.iter_mut().find(|node| node.role == "textbox").unwrap();
    node.value = value.into();
    obs.focus = Some(Focus { tag: "input".into(), kind: "text".into(), label: field.into(), value: value.into(), ..Default::default() });
    obs
}

/// The whole way in: a name, a word, a code, and the page behind them.
fn way_in(beside: &[(&str, &str)]) -> Vec<Observation> {
    let first = "https://local.example/enter";
    let mut inside = page(&[("heading", "Your orders"), ("link", "Order 12")]);
    inside.url = "https://local.example/orders".into();
    vec![
        form(first, "Name", "", beside),
        form(first, "Name", "", beside),
        form(first, "Name", "kim.ex", beside),
        form(first, "Name", TYPED[0], beside),
        form("https://local.example/enter/word", "Word", TYPED[1], beside),
        form("https://local.example/enter/code", "Code", TYPED[2], beside),
        inside,
    ]
}

/// The run in auto mode over `frames`, for `most` at the longest and with no word from the person: how it ended, what it told, what the
/// driving model was sent, and what the decision model was shown.
fn signs_in(frames: Vec<Observation>, most: Duration) -> (Result<String, String>, Vec<Told>, Vec<String>, Vec<String>) {
    let (model, calls) = Sequenced::new(&[STOPS_FOR_A_SIGN_IN, DONE]);
    // Asked whether the hand is still needed it would say yes, and that the answer is right.
    let (decider, _, states) = Asked::recording(&[("hand", 0.97), ("r1", 0.97), ("s0", 0.97), ("supported", 0.97), ("matches", 0.97)]);
    let config = Config { answer_waits: true, stop_passes: 0, ..Config::default() };
    let agent = Agent::new(config, model).with_decider(decider);
    let mut task = task();
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let (browser, result) = run_for(most, agent, id, LocalPage { frames: frames.into(), events: Mutex::new(vec![]) });
    let calls = calls.lock().unwrap().clone();
    let states = states.lock().unwrap().iter().map(|(_, text)| text.clone()).collect();
    (result, browser.events.into_inner().unwrap(), calls, states)
}

#[test]
fn no_model_is_asked_or_told_anything_while_the_person_signs_in() {
    // A check of a known provider that stands beside the form changes nothing of it.
    for beside in [&[][..], &[("text", "Cloudflare"), ("checkbox", "Verify you are human")][..]] {
        let (result, told, calls, states) = signs_in(way_in(beside), Duration::from_secs(8));
        assert_eq!(result.unwrap(), "Visible result.", "the run went on by itself");
        let count = |paused: bool| told.iter().filter(|told| if paused { matches!(told, Told::Paused(_)) } else { matches!(told, Told::Resumed) }).count();
        assert_eq!((count(true), count(false)), (1, 1), "one pause for the whole way in: {told:?}");
        assert!(calls[1].contains("the person worked on the page"), "{}", calls[1]);
        assert!(calls[1..].iter().all(|text| text.contains("https://local.example/orders)")), "a call about the form meanwhile: {calls:#?}");
        for typed in TYPED.iter().chain(&["kim.ex"]) {
            assert!(calls.iter().chain(&states).all(|text| !text.contains(typed)), "{typed} was told: {calls:#?} {states:#?}");
        }
    }
}

#[test]
fn a_form_that_stays_is_waited_on_and_never_asked_about() {
    let first = "https://local.example/enter";
    let frames = vec![form(first, "Name", "", &[]), form(first, "Name", TYPED[0], &[])];
    let (result, told, calls, states) = signs_in(frames, Duration::from_secs(1));
    assert!(result.is_err(), "stopped while it waited: {result:?}");
    assert_eq!(told.iter().filter(|told| matches!(told, Told::Paused(_))).count(), 1);
    assert_eq!(calls.len(), 1, "only the stop");
    assert!(states.iter().all(|text| !text.contains(TYPED[0])), "{states:#?}");
}

/// A page that counts how often it was looked at, and how often it was only to keep its password boxes in mind.
struct Minding(LocalPage, Arc<AtomicUsize>, Arc<AtomicUsize>);

impl Browser for Minding {
    fn observe(&mut self, survey: bool) -> Result<Observation, Error> {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0.observe(survey)
    }
    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        self.0.act(actions)
    }
}

impl RunBrowser for Minding {
    fn tell(&self, told: Told) {
        self.0.tell(told);
    }
    fn check(&self) -> Result<(), String> {
        self.0.check()
    }
    fn wait(&self, duration: Duration) -> Result<(), String> {
        self.0.wait(duration)
    }
    fn open(&mut self, url: &str) -> Result<(), Error> {
        self.0.open(url)
    }
    fn shows(&self, url: &str) -> bool {
        self.0.shows(url)
    }
    fn hide_cursor(&self) {}
    fn release_pickers(&mut self) {}
    fn keep_secret(&self, _: &str, _: &str) {}
    fn mind_passwords(&self) {
        self.2.fetch_add(1, Ordering::SeqCst);
    }
    fn focus_survey(&mut self, _: Vec<f64>) {}
}

#[test]
fn outside_auto_mode_nothing_looks_on_until_the_persons_word() {
    for mode in [Autonomy::Ask, Autonomy::Steps] {
        let (model, calls) = Sequenced::new(&[STOPS_FOR_A_SIGN_IN, DONE]);
        let agent = Agent::new(Config { answer_waits: true, stop_passes: 0, ..Config::default() }, model);
        let id = agent.start(task().with_autonomy(mode), Profile::default());
        let (looks, minded) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let mut browser = Minding(LocalPage { frames: way_in(&[]).into(), events: Mutex::new(vec![]) }, looks.clone(), minded.clone());
        let (sender, commands) = mpsc::channel();
        let running = std::thread::spawn(move || execution::run(&agent, &id, &mut browser, &commands, &NoTools, &mut Journey::default()));
        let start = Instant::now();
        while minded.load(Ordering::SeqCst) < 5 && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(looks.load(Ordering::SeqCst), 1, "only the look the model stopped at");
        assert_eq!(calls.lock().unwrap().len(), 1);
        sender.send(RunCommand::Continue).unwrap();
        assert_eq!(running.join().unwrap().unwrap(), "Visible result.");
        assert!(looks.load(Ordering::SeqCst) > 1, "the page is looked at again after their word");
    }
}

#[test]
fn a_wait_with_a_limit_ends_at_it_and_a_word_ends_it_at_once() {
    let minded = Arc::new(AtomicUsize::new(0));
    let browser = Minding(LocalPage { frames: way_in(&[]).into(), events: Mutex::new(vec![]) }, Arc::default(), minded.clone());
    let (sender, commands) = mpsc::channel();
    let inbox = Inbox::new(&commands);
    let start = Instant::now();
    assert!(their_word(&browser, &inbox, Some(Duration::from_millis(90))).unwrap().is_none());
    assert!(start.elapsed() >= Duration::from_millis(90) && minded.load(Ordering::SeqCst) >= 1);
    sender.send(RunCommand::Continue).unwrap();
    assert!(matches!(their_word(&browser, &inbox, Some(Duration::ZERO)), Ok(Some(RunCommand::Continue))));
    drop(sender);
    assert!(their_word(&browser, &inbox, None).is_err(), "the run was stopped");
}
