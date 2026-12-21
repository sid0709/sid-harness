use super::*;

use crate::observe::{Observation, Viewport};
use crate::page::{PageMap, PageNode};
use crate::ports::{Error, ErrorKind, ModelRequest, ModelResponse};
use crate::task::Autonomy;
use crate::testing::{Recording, Sequenced};

const DONE: &str = r#"{"status":"done","answer":"Visible result.","message":"Done.","actions":[]}"#;
const READ_CAPTCHA: &str = r#"{"status":"working","message":"Reading the image.","actions":[{"kind":"captcha","target":1,"question":null}]}"#;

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

fn picture_look() -> Observation {
    look("img", "Image challenge")
}

fn captcha_look() -> Observation {
    let mut obs = look("text", "hCaptcha");
    let page = obs.page.as_mut().unwrap();
    page.nodes.push(PageNode { id: 2, role: "checkbox".into(), name: "I am human".into(), x: 2., y: 20., w: 20., h: 10., ..Default::default() });
    obs
}

fn captcha_task() -> Task {
    let mut task = Task::new("Read the page").with_autonomy(Autonomy::Auto);
    task.skills = vec![crate::skill::built_in(crate::skill::CAPTCHA).unwrap()];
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
fn a_check_on_the_page_does_not_hand_the_step_to_the_captcha_model() {
    let (driving, seen) = Sequenced::new(&[DONE]);
    let agent = Agent::new(Config::default(), driving).with_captcha_model(Box::new(Never));
    let id = agent.start(captcha_task(), Profile::default());
    assert_eq!(agent.step(&id, captcha_look()).unwrap().status, Status::Done);
    assert_eq!(seen.lock().unwrap().len(), 1, "the driving model still plans the step");
}

#[test]
fn the_captcha_model_reads_the_picture_the_model_names() {
    let (driving, seen) = Sequenced::new(&[READ_CAPTCHA, DONE]);
    let (reader, calls) = Recording::new(r#"{"text":"QJMPX"}"#);
    let agent = Agent::new(Config::default(), driving).with_captcha_model(reader);
    let id = agent.start(captcha_task(), Profile::default());
    let step = agent.step(&id, picture_look()).unwrap();
    assert!(step.actions.is_empty(), "the reading is the harness's, not the browser's: {:?}", step.actions);
    let requests = calls.lock().unwrap();
    assert_eq!(requests.len(), 1, "the CAPTCHA model was asked once");
    assert!(requests[0].iter().any(|message| message.images.len() == 1), "the reader got the cropped picture");
    drop(requests);
    let notes = agent.session(&id).unwrap().lock().unwrap().notes.join("\n");
    assert!(notes.contains("QJMPX"), "{notes}");
    assert_eq!(agent.step(&id, picture_look()).unwrap().status, Status::Done);
    let seen = seen.lock().unwrap();
    assert!(seen.len() >= 2 && seen[1].contains("QJMPX"), "{seen:?}");
}

#[test]
fn a_captcha_model_that_fails_leaves_the_model_to_look_itself() {
    let (driving, _) = Sequenced::new(&[READ_CAPTCHA, DONE]);
    let agent = Agent::new(Config::default(), driving).with_captcha_model(Box::new(Broken));
    let id = agent.start(captcha_task(), Profile::default());
    agent.step(&id, picture_look()).unwrap();
    let notes = agent.session(&id).unwrap().lock().unwrap().notes.join("\n");
    assert!(notes.contains("could not read"), "{notes}");
    assert_eq!(agent.step(&id, picture_look()).unwrap().status, Status::Done);
}
