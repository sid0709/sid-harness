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
        detect(&page(&[("checkbox", "로봇이 아닙니다")]))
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
fn no_person_present_stops_without_a_model_action_and_settings_are_honored() {
    let (model, calls) = Sequenced::new(&[DONE]);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    let step = agent.step(&id, checkbox()).unwrap();
    assert_eq!(step.status, Status::NeedPerson);
    assert_eq!(step.stop.unwrap().reason, StopReason::Captcha);
    assert!(step.actions.is_empty() && calls.lock().unwrap().is_empty());
    let mut disabled = task();
    disabled.skills.retain(|s| s.name != HCAPTCHA);
    let id = agent.start(disabled, Profile::default());
    assert_eq!(agent.step(&id, checkbox()).unwrap().status, Status::Done);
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
        assert!(a.is_empty(), "the agent must not interact with a check");
        Ok(vec![])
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
fn auto_continues_after_the_local_checkbox_changes_or_a_managed_page_clears() {
    let mut clicked = checkbox();
    clicked.page.as_mut().unwrap().nodes[1]
        .states
        .push("checked".into());
    let managed = page(&[
        ("text", "Cloudflare"),
        (
            "text",
            "Verifying you are human. This may take a few seconds.",
        ),
    ]);
    let ready = page(&[("text", "The result")]);
    for (frames, pauses) in [
        (vec![checkbox(), checkbox(), clicked], 1),
        (vec![managed, ready.clone(), ready], 0),
    ] {
        let (model, calls) = Sequenced::new(&[DONE]);
        let agent = Agent::new(
            Config {
                answer_waits: true,
                ..Config::default()
            },
            model,
        );
        let id = agent.start(task(), Profile::default());
        let mut browser = LocalPage {
            frames: frames.into(),
            events: Mutex::new(vec![]),
        };
        let (sender, commands) = mpsc::channel();
        let mut journey = Journey::default();
        let deadline = std::thread::spawn(move || {
            let result =
                execution::run(&agent, &id, &mut browser, &commands, &NoTools, &mut journey);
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
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, Told::Paused(_)))
                .count(),
            pauses
        );
        assert_eq!(
            events.iter().filter(|e| matches!(e, Told::Resumed)).count(),
            pauses
        );
        assert_eq!(
            calls.lock().unwrap().len(),
            1,
            "no model calls while waiting"
        );
    }
}
