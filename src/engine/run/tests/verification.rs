use super::*;

use crate::observe::{Observation, Viewport};
use crate::page::{PageMap, PageNode};
use crate::ports::{Error, ErrorKind, ModelRequest, ModelResponse};
use crate::task::Autonomy;
use crate::testing::Sequenced;

const DONE: &str = r#"{"status":"done","answer":"Visible result.","message":"Done.","actions":[]}"#;

fn look(role: &str, name: &str) -> Observation {
    Observation {
        screenshot: crate::change::test_screenshot(80, 60, false),
        viewport: Viewport { width: 80, height: 60, ..Default::default() },
        page: Some(PageMap {
            nodes: vec![PageNode { id: 1, role: role.into(), name: name.into(), x: 2., y: 2., w: 20., h: 10., ..Default::default() }],
        }),
        ..Default::default()
    }
}

fn captcha_look() -> Observation {
    let mut obs = look("text", "hCaptcha");
    let page = obs.page.as_mut().unwrap();
    page.nodes.push(PageNode { id: 2, role: "checkbox".into(), name: "I am human".into(), x: 2., y: 20., w: 20., h: 10., ..Default::default() });
    obs
}

fn captcha_task() -> Task {
    let mut task = Task::new("Read the page").with_autonomy(Autonomy::Auto);
    task.skills = vec![crate::skill::built_in(crate::skill::HCAPTCHA).unwrap()];
    task
}

struct Never;
impl Model for Never {
    fn complete(&self, _: ModelRequest) -> Result<ModelResponse, Error> {
        panic!("the wrong model was asked")
    }
    fn name(&self) -> &str {
        "never"
    }
}

struct Broken;
impl Model for Broken {
    fn complete(&self, _: ModelRequest) -> Result<ModelResponse, Error> {
        Err(Error::new(ErrorKind::Other, "captcha route down"))
    }
    fn name(&self) -> &str {
        "captcha"
    }
}

#[test]
fn an_interactive_check_in_auto_mode_is_planned_by_the_captcha_model() {
    let (captcha, calls) = Sequenced::new(&[DONE]);
    let agent = Agent::new(Config::default(), Box::new(Never)).with_captcha_model(captcha);
    let id = agent.start(captcha_task(), Profile::default());
    assert_eq!(agent.step(&id, captcha_look()).unwrap().status, Status::Done);
    assert_eq!(calls.lock().unwrap().len(), 1, "the CAPTCHA model planned the check");
}

fn image_challenge_look() -> Observation {
    let mut obs = look("frame", "reCAPTCHA challenge");
    let page = obs.page.as_mut().unwrap();
    page.nodes.push(PageNode { id: 2, role: "text".into(), name: "Select all images with traffic lights".into(), x: 2., y: 20., w: 40., h: 10., frame: 1, ..Default::default() });
    page.nodes.push(PageNode { id: 3, role: "button".into(), name: "Verify".into(), x: 2., y: 40., w: 20., h: 10., frame: 1, ..Default::default() });
    obs
}

#[test]
fn an_image_selection_challenge_is_planned_and_acted_on_by_the_captcha_model() {
    let (captcha, calls) = Sequenced::new(&[r#"{"status":"working","message":"Choosing the traffic lights.","actions":[{"kind":"click","x":10,"y":10,"label":"traffic light"}]}"#]);
    let agent = Agent::new(Config::default(), Box::new(Never)).with_captcha_model(captcha);
    let mut task = captcha_task();
    task.skills = vec![crate::skill::built_in(crate::skill::CAPTCHA).unwrap()];
    let id = agent.start(task, Profile::default());
    let step = agent.step(&id, image_challenge_look()).unwrap();
    assert_eq!(step.status, Status::Working);
    assert!(matches!(step.actions.first().map(|a| &a.kind), Some(Kind::Click { .. })), "{:?}", step.actions);
    assert_eq!(calls.lock().unwrap().len(), 1, "the CAPTCHA model planned the picture selection");
}

#[test]
fn a_captcha_model_that_fails_leaves_the_step_to_the_driving_model() {
    let (driving, calls) = Sequenced::new(&[DONE]);
    let agent = Agent::new(Config::default(), driving).with_captcha_model(Box::new(Broken));
    let id = agent.start(captcha_task(), Profile::default());
    assert_eq!(agent.step(&id, captcha_look()).unwrap().status, Status::Done);
    assert_eq!(calls.lock().unwrap().len(), 1, "the driving model took the step");
}

#[test]
fn a_look_with_no_check_keeps_the_driving_model() {
    let (driving, calls) = Sequenced::new(&[DONE]);
    let agent = Agent::new(Config::default(), driving).with_captcha_model(Box::new(Never));
    let id = agent.start(captcha_task(), Profile::default());
    assert_eq!(agent.step(&id, look("text", "The result")).unwrap().status, Status::Done);
    assert_eq!(calls.lock().unwrap().len(), 1, "the driving model planned the ordinary step");
}
