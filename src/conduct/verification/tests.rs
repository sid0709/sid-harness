use super::*;
use crate::{
    action::Action,
    conduct::{Journey, execution},
    observe::{ActionResult, TabInfo},
    page::{PageMap, PageNode},
    ports::{Browser, Error, ToolPort},
    profile::Profile,
    run::{Config, Status},
    skill::{self, HCAPTCHA, TURNSTILE},
    task::Task,
    testing::{self, Sequenced},
    tools::Tool,
};
use serde_json::Value;
mod by_hand;
mod languages;

use std::{
    collections::VecDeque,
    sync::{Mutex, mpsc},
};

fn page(lines: &[(&str, &str)]) -> Observation {
    let mut obs = testing::look(false, &[]);
    obs.url = "https://local.example/form".into();
    obs.page = Some(PageMap {
        nodes: lines
            .iter()
            .enumerate()
            .map(|(i, (role, text))| PageNode {
                id: i as u32 + 1,
                role: role.to_string(),
                name: text.to_string(),
                w: 55.,
                h: 14.,
                ..Default::default()
            })
            .collect(),
    });
    obs
}
fn checkbox() -> Observation {
    page(&[("text", "hCaptcha"), ("checkbox", "I am human")])
}
fn task() -> Task {
    let mut task = Task::new("Read the page").with_autonomy(Autonomy::Auto);
    task.skills = vec![
        skill::built_in(HCAPTCHA).unwrap(),
        skill::built_in(TURNSTILE).unwrap(),
    ];
    task
}

#[test]
fn visible_widgets_are_distinct_from_badges_and_codes() {
    assert_eq!(detect(&checkbox()).unwrap().skill, HCAPTCHA);
    assert_eq!(
        detect(&page(&[("checkbox", "I'm not a robot")]))
            .unwrap()
            .skill,
        skill::CAPTCHA
    );
    let cloud = page(&[("text", "Cloudflare"), ("checkbox", "Verify you are human")]);
    assert_eq!(detect(&cloud).unwrap().skill, TURNSTILE);
    let mut hidden = checkbox();
    hidden.page.as_mut().unwrap().nodes[1].w = 0.;
    for ordinary in [
        hidden,
        page(&[("text", "Protected by hCaptcha"), ("button", "Submit")]),
        page(&[
            ("text", "hCaptcha"),
            ("textbox", "Enter your verification code"),
        ]),
        page(&[("text", "Cloudflare"), ("checkbox", "Accept terms")]),
        page(&[(
            "frame",
            "Widget containing checkbox for hCaptcha security challenge",
        )]),
    ] {
        assert!(detect(&ordinary).is_none())
    }
}

#[test]
fn a_picture_challenge_or_a_pages_own_image_field_is_detected() {
    // A page's own picture and box for the characters, as an account form has.
    let inline = page(&[("img", "Image challenge"), ("textbox", "Type the characters in the image")]);
    let found = detect(&inline).unwrap();
    assert_eq!((found.skill, found.check, found.generic), (skill::CAPTCHA, Check::Interactive, true));
    // A provider's picture challenge opened inside its frame, after its checkbox is ticked or gone.
    let mut recap = page(&[("frame", "reCAPTCHA challenge"), ("text", "Select all images with traffic lights"), ("button", "Verify")]);
    recap.page.as_mut().unwrap().nodes[1].frame = 1;
    let found = detect(&recap).unwrap();
    assert_eq!((found.skill, found.check), (skill::CAPTCHA, Check::Interactive));
    let mut hcap = page(&[("frame", "hCaptcha"), ("text", "Please click each image containing a bus")]);
    hcap.page.as_mut().unwrap().nodes[1].frame = 1;
    assert_eq!(detect(&hcap).unwrap().skill, HCAPTCHA);
    // The same words on the page itself, away from a provider's frame, are not a check.
    assert!(detect(&page(&[("frame", "hCaptcha"), ("text", "Select all images with cars")])).is_none());
}

#[test]
fn no_automatic_resume_from_a_blank_wrong_tab_or_a_disappearing_frame() {
    let mut watch = Watch::new(&checkbox());
    let ready = page(&[("text", "The result")]);
    let mut other = ready.clone();
    other.tabs.push(TabInfo {
        number: 4,
        ..Default::default()
    });
    assert!(!watch.cleared(&other));
    assert!(!watch.cleared(&ready));
    assert!(!watch.cleared(&page(&[])));
    assert!(!watch.cleared(&ready));
    assert!(!watch.cleared(&checkbox()));
    assert!(!watch.cleared(&ready));
    assert!(watch.cleared(&ready));
    let opaque = page(&[("text", "Contact us"), ("frame", "hCaptcha challenge")]);
    assert!(!watch.cleared(&opaque) && !watch.cleared(&opaque));
    let mut unknown = Watch::new(&page(&[("frame", "hCaptcha")]));
    assert!(!unknown.cleared(&ready) && !unknown.cleared(&ready));
}

#[test]
fn ask_mode_or_a_skill_that_is_off_stops_for_the_check_and_settings_are_honored() {
    // Outside Auto mode the person handles the interactive check; the model is not asked to act.
    let (model, calls) = Sequenced::new(&[DONE]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task().with_autonomy(Autonomy::Ask), Profile::default());
    let step = agent.step(&id, checkbox()).unwrap();
    assert_eq!(step.status, Status::NeedPerson);
    assert_eq!(step.stop.unwrap().reason, StopReason::Captcha);
    assert!(step.actions.is_empty() && calls.lock().unwrap().is_empty());
    // With the skill off, no watcher claims the check either; the model is asked and decides.
    let mut disabled = task();
    disabled.skills.retain(|s| s.name != HCAPTCHA);
    let id = agent.start(disabled, Profile::default());
    assert_eq!(agent.step(&id, checkbox()).unwrap().status, Status::Done);
}

#[test]
fn auto_mode_with_the_skill_on_lets_the_model_solve_an_interactive_check() {
    let (model, calls) = Sequenced::new(&[DONE]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    let step = agent.step(&id, checkbox()).unwrap();
    assert_eq!(step.status, Status::Done);
    assert!(step.hand.is_none(), "not handed to the person");
    assert_eq!(calls.lock().unwrap().len(), 1, "the model was asked to solve the check");
}

#[test]
fn auto_mode_still_waits_for_a_site_managed_check_without_calling_the_model() {
    let managed = page(&[("text", "hCaptcha"), ("text", "Verifying you are human")]);
    let (model, calls) = Sequenced::new(&[DONE]);
    let agent = Agent::new(Config { answer_waits: true, ..Config::default() }, model);
    let id = agent.start(task(), Profile::default());
    let step = agent.step(&id, managed).unwrap();
    assert_eq!(step.status, Status::Working);
    assert_eq!(step.hand.unwrap().reason, StopReason::Captcha);
    assert!(calls.lock().unwrap().is_empty(), "the site's own check is waited on");
}

const DONE: &str = r#"{"status":"done","answer":"Visible result.","message":"Done.","actions":[]}"#;

// An offline, scripted browser. The only state transition here comes from
// the fixture. No selectors, input port, credentials or network are used.
struct LocalPage {
    frames: VecDeque<Observation>,
    events: Mutex<Vec<Told>>,
}
impl Browser for LocalPage {
    fn observe(&mut self, _: bool) -> Result<Observation, Error> {
        if self.frames.len() > 1 {
            return Ok(self.frames.pop_front().unwrap());
        }
        Ok(self.frames[0].clone())
    }
    fn act(&mut self, a: &[Action]) -> Result<Vec<ActionResult>, Error> {
        // A pause, and a scroll that brings what the person must do into view, are all that go out while the run waits.
        assert!(
            a.iter().all(|a| matches!(
                a.kind,
                crate::action::Kind::Scroll { .. } | crate::action::Kind::Wait { .. }
            )),
            "the agent must not interact with a check: {:?}",
            a.iter().map(|a| &a.kind).collect::<Vec<_>>()
        );
        Ok(a.iter()
            .map(|a| ActionResult {
                id: a.id.clone(),
                ok: true,
                ..Default::default()
            })
            .collect())
    }
}
impl RunBrowser for LocalPage {
    fn tell(&self, msg: Told) {
        self.events.lock().unwrap().push(msg)
    }
    fn check(&self) -> Result<(), String> {
        Ok(())
    }
    fn wait(&self, _: Duration) -> Result<(), String> {
        Ok(())
    }
    fn open(&mut self, _: &str) -> Result<(), Error> {
        panic!("unexpected navigation")
    }
    fn shows(&self, _: &str) -> bool {
        true
    }
    fn hide_cursor(&self) {}
    fn release_pickers(&mut self) {}
    fn keep_secret(&self, _: &str, _: &str) {}
    fn focus_survey(&mut self, _: Vec<f64>) {}
}
struct NoTools;
impl ToolPort for NoTools {
    fn call(&self, _: &Tool, _: Value) -> Result<String, String> {
        panic!("unexpected tool")
    }
}

#[test]
fn auto_continues_after_a_managed_page_clears() {
    let ready = page(&[("text", "The result")]);
    let managed = page(&[
        ("text", "Cloudflare"),
        ("text", "Verifying you are human. This may take a few seconds."),
    ]);
    for frames in [
        vec![managed, ready.clone(), ready.clone()],
        vec![page(&[("text", "hCaptcha"), ("text", "Verifying you are human")]), ready.clone(), ready],
    ] {
        let (model, calls) = Sequenced::new(&[DONE]);
        let agent = Agent::new(Config { answer_waits: true, ..Config::default() }, model);
        let id = agent.start(task(), Profile::default());
        let mut browser = LocalPage { frames: frames.into(), events: Mutex::new(vec![]) };
        let (sender, commands) = mpsc::channel();
        let mut journey = Journey::default();
        let deadline = std::thread::spawn(move || {
            let result = execution::run(&agent, &id, &mut browser, &commands, &NoTools, &mut journey);
            (browser, result)
        });
        let start = Instant::now();
        while !deadline.is_finished() && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(sender);
        let (browser, result) = deadline.join().unwrap();
        assert_eq!(result.unwrap(), "Visible result.");
        let events = browser.events.lock().unwrap();
        assert_eq!(events.iter().filter(|e| matches!(e, Told::Paused(_))).count(), 0);
        assert_eq!(events.iter().filter(|e| matches!(e, Told::Resumed)).count(), 0);
        assert_eq!(calls.lock().unwrap().len(), 1, "no model calls while waiting");
    }
}

#[test]
fn a_managed_check_that_turns_interactive_is_handed_back_to_the_model() {
    let managed = page(&[("text", "hCaptcha"), ("text", "Verifying you are human")]);
    let (model, calls) = Sequenced::new(&[DONE]);
    let agent = Agent::new(Config { answer_waits: true, ..Config::default() }, model);
    let id = agent.start(task(), Profile::default());
    let mut browser = LocalPage { frames: vec![managed, checkbox()].into(), events: Mutex::new(vec![]) };
    let (sender, commands) = mpsc::channel();
    let mut journey = Journey::default();
    let running = std::thread::spawn(move || {
        let result = execution::run(&agent, &id, &mut browser, &commands, &NoTools, &mut journey);
        (browser, result)
    });
    let start = Instant::now();
    while !running.is_finished() && start.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(sender);
    let (browser, result) = running.join().unwrap();
    assert_eq!(result.unwrap(), "Visible result.");
    let events = browser.events.lock().unwrap();
    assert_eq!(events.iter().filter(|e| matches!(e, Told::Paused(_))).count(), 0, "{events:?}");
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1, "the model was given the interactive check");
    assert!(calls[0].contains("The site's verification now asks to be solved"), "{}", calls[0]);
}

#[test]
fn a_check_the_model_handed_over_clears_and_the_run_goes_on() {
    let mut clicked = checkbox();
    clicked.page.as_mut().unwrap().nodes[1].states.push("checked".into());
    let (model, calls) = Sequenced::new(&[STOPS_FOR_A_CHECK, DONE]);
    let agent = Agent::new(Config { answer_waits: true, ..Config::default() }, model);
    let id = agent.start(task(), Profile::default());
    let mut browser = LocalPage { frames: vec![checkbox(), checkbox(), clicked].into(), events: Mutex::new(vec![]) };
    let (sender, commands) = mpsc::channel();
    let mut journey = Journey::default();
    let deadline = std::thread::spawn(move || {
        let result = execution::run(&agent, &id, &mut browser, &commands, &NoTools, &mut journey);
        (browser, result)
    });
    let start = Instant::now();
    while !deadline.is_finished() && start.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(sender);
    let (browser, result) = deadline.join().unwrap();
    assert_eq!(result.unwrap(), "Visible result.");
    let events = browser.events.lock().unwrap();
    assert_eq!(events.iter().filter(|e| matches!(e, Told::Paused(_))).count(), 1);
    assert_eq!(events.iter().filter(|e| matches!(e, Told::Resumed)).count(), 1);
    assert_eq!(calls.lock().unwrap().len(), 2, "the stop, then the run after the page cleared");
}

const STOPS_FOR_A_CHECK: &str = r#"{"status":"need_person","message":"A box to tick.","stop":{"reason":"captcha","problem":"A box to tick.","action":"Tick it."},"actions":[]}"#;
const STOPS_FOR_A_CHALLENGE: &str = r#"{"status":"need_person","message":"The form has an image challenge.","stop":{"reason":"captcha","problem":"The form has an image challenge only a person can read.","action":"Type the characters in the image and press Continue."},"actions":[]}"#;

/// Runs `agent` on `browser` until it ends or eight seconds pass, with no word from the person.
fn run_alone(
    agent: Agent,
    id: String,
    browser: LocalPage,
) -> (LocalPage, Result<String, String>) {
    run_for(Duration::from_secs(8), agent, id, browser)
}

/// Runs `agent` on `browser` until it ends or `most` passes, with no word from the person.
fn run_for(most: Duration, agent: Agent, id: String, mut browser: LocalPage) -> (LocalPage, Result<String, String>) {
    let (sender, commands) = mpsc::channel();
    let mut journey = Journey::default();
    let running = std::thread::spawn(move || {
        let result = execution::run(&agent, &id, &mut browser, &commands, &NoTools, &mut journey);
        (browser, result)
    });
    let start = Instant::now();
    while !running.is_finished() && start.elapsed() < most {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(sender);
    running.join().unwrap()
}

#[test]
fn an_unidentified_challenge_is_watched_with_the_generic_skill_enabled() {
    // A form's own image challenge, no provider's widget: the run of 2026-12-21 waited for the person's word after they
    // had passed it, and went on only when they told it to.
    let challenge = page(&[
        ("textbox", "First Name"),
        ("img", "Image challenge"),
        ("textbox", "Type the characters in the image"),
        ("button", "Continue"),
    ]);
    let found = detect(&challenge).expect("the page's own image field is a challenge");
    assert_eq!((found.skill, found.generic), (skill::CAPTCHA, true), "no provider's widget");
    // The next step of the form, once the person typed the characters and pressed Continue: the screen changed too.
    let mut next = page(&[
        ("heading", "Verify your email address"),
        ("textbox", "Code"),
    ]);
    next.screenshot = crate::change::test_screenshot(80, 60, true);
    let (model, calls) = Sequenced::new(&[STOPS_FOR_A_CHALLENGE, DONE]);
    let config = Config {
        answer_waits: true,
        stop_passes: 0,
        ..Config::default()
    };
    let agent = Agent::new(config, model);
    // The page map and the picture, as the app runs: what changed is read off the map.
    let mut hybrid = task();
    hybrid.skills.push(skill::built_in(skill::CAPTCHA).unwrap());
    hybrid.mode = crate::task::Mode::Hybrid;
    let id = agent.start(hybrid, Profile::default());
    let browser = LocalPage {
        frames: vec![challenge.clone(), challenge.clone(), challenge, next].into(),
        events: Mutex::new(vec![]),
    };
    let (browser, result) = run_alone(agent, id, browser);
    assert_eq!(
        result.unwrap(),
        "Visible result.",
        "the run went on by itself"
    );
    let events = browser.events.lock().unwrap();
    let count = |paused: bool| {
        events
            .iter()
            .filter(|e| {
                if paused {
                    matches!(e, Told::Paused(_))
                } else {
                    matches!(e, Told::Resumed)
                }
            })
            .count()
    };
    assert_eq!(
        (count(true), count(false)),
        (1, 1),
        "one pause for the whole wait: {events:?}"
    );
    // The model stopped on the challenge, and was asked nothing more until the page had moved on.
    let calls = calls.lock().unwrap();
    assert!(calls[0].contains("Image challenge"), "{}", calls[0]);
    assert!(
        calls.len() >= 2
            && calls[1..]
                .iter()
                .all(|text| !text.contains("Image challenge")),
        "a model call while waiting: {calls:#?}"
    );
}

#[test]
fn a_hand_the_page_never_shows_done_keeps_the_run_waiting() {
    let challenge = page(&[
        ("img", "Image challenge"),
        ("textbox", "Type the characters in the image"),
    ]);
    let (model, calls) = Sequenced::new(&[STOPS_FOR_A_CHALLENGE, DONE]);
    let config = Config {
        answer_waits: true,
        stop_passes: 0,
        ..Config::default()
    };
    let agent = Agent::new(config, model);
    let id = agent.start(task(), Profile::default());
    let browser = LocalPage {
        frames: vec![challenge].into(),
        events: Mutex::new(vec![]),
    };
    let (browser, result) = run_alone(agent, id, browser);
    assert!(result.is_err(), "stopped while it waited: {result:?}");
    let events = browser.events.lock().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, Told::Paused(_)))
            .count(),
        1
    );
    assert_eq!(calls.lock().unwrap().len(), 1, "only the stop");
}

#[test]
fn managed_checks_defer_to_the_person_outside_auto() {
    for mode in [Autonomy::Ask, Autonomy::Steps] {
        let (model, calls) = Sequenced::new(&[DONE]);
        let agent = Agent::new(Config {answer_waits:true,..Config::default()},model);
        let id = agent.start(task().with_autonomy(mode), Profile::default());
        let check = page(&[("text", "hCaptcha"), ("text", "Verifying you are human")]);
        let mut browser = LocalPage {frames:vec![check.clone()].into(),events:Mutex::new(vec![])};
        let (sender, commands) = mpsc::channel();
        drop(sender);
        assert!(Watch::new(&check).wait(&agent, &id, &mut browser, &Inbox::new(&commands), "verification", &mut Journey::default()).is_err());
        assert!(matches!(browser.events.lock().unwrap().as_slice(), [Told::Paused(_)]));
        assert!(calls.lock().unwrap().is_empty());
    }
}

#[test]
fn verification_watchers_only_use_their_own_enabled_skill() {
    let widgets = [
        (skill::CAPTCHA, page(&[("checkbox", "I'm not a robot")])),
        (HCAPTCHA, checkbox()),
        (TURNSTILE, page(&[("text", "Cloudflare"), ("text", "Checking your browser")])),
    ];
    let unknown = Watch::new(&page(&[("img", "Image challenge")]));
    for enabled in [None, Some(skill::CAPTCHA), Some(HCAPTCHA), Some(TURNSTILE)] {
        let mut task = task();
        task.skills = enabled.into_iter().filter_map(skill::built_in).collect();
        for (name, obs) in &widgets {
            let watch = Watch::new(obs);
            assert_eq!(watch.initial.unwrap().skill, *name);
            assert_eq!(watch.disabled(&task, true), enabled != Some(*name));
        }
        assert_eq!(unknown.disabled(&task, true), enabled != Some(skill::CAPTCHA));
        assert!(!unknown.disabled(&task, false), "unrelated handoffs keep their own policy");
    }
}
