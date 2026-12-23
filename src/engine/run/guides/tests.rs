use std::sync::{Arc, Mutex};

use super::*;
use crate::page::PageNode;
use crate::ports::{ModelRequest, ModelResponse};

fn node(id: u32, role: &str, name: &str) -> PageNode {
    PageNode { id, role: role.into(), name: name.into(), x: 10.0, y: 20.0 * id as f64, w: 60.0, h: 12.0, ..Default::default() }
}

fn page(url: &str, nodes: Vec<PageNode>) -> Observation {
    Observation {
        url: url.into(),
        screenshot: change::test_screenshot(80, 60, false),
        viewport: crate::observe::Viewport { width: 80, height: 60, ..Default::default() },
        page: Some(PageMap { nodes }),
        ..Default::default()
    }
}

/// Reads on, one scroll a step, and keeps what each call was told, the look last.
struct Reading(Arc<Mutex<Vec<Vec<String>>>>);

impl Model for Reading {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        if request.schema_name == crate::summary::SCHEMA_NAME {
            return Ok(ModelResponse { content: r#"{"summary":"The first pages were read."}"#.into(), ..Default::default() });
        }
        self.0.lock().unwrap().push(request.messages.iter().map(|message| message.text.clone()).collect());
        Ok(ModelResponse { content: r#"{"status":"working","message":"Reading.","actions":[{"kind":"wait","ms":10}]}"#.into(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "reading"
    }
}

fn task(mode: crate::task::Mode) -> Task {
    let mut task = Task::new("order the parts");
    task.mode = mode;
    task
}

fn called(obs: &Observation) -> Vec<String> {
    let agent = Agent::new(Config::default(), Box::new(Reading(Arc::default())));
    let id = agent.start(task(crate::task::Mode::Dom), Profile::default());
    let handle = agent.session(&id).unwrap();
    let session = handle.lock().unwrap();
    agent.guides_due(&session, obs).into_iter().map(|guide| guide.name).collect()
}

#[test]
fn a_page_calls_for_what_it_holds_and_for_nothing_else() {
    let shop = "https://shop.example/parts";
    let with = |role: &str, set: fn(&mut PageNode)| {
        let mut at = node(3, role, "Name");
        set(&mut at);
        page(shop, vec![node(1, "heading", "Parts"), node(2, "link", "Sign in"), at])
    };
    // A site's own search, one box and a way to sign in are on nearly every page.
    assert!(called(&with("searchbox", |_| {})).is_empty());
    assert!(called(&with("textbox", |_| {})).is_empty());
    assert_eq!(called(&with("textbox", |node| node.states = vec!["required".into()])), ["form"]);
    assert_eq!(called(&page(shop, vec![node(1, "textbox", "Name"), node(2, "combobox", "Country")])), ["form"]);
    assert_eq!(called(&with("textbox", |node| node.kind = "password".into())), ["sign-in"]);
    assert_eq!(called(&with(crate::page::SEEN, |_| {})), ["seen"]);
    assert_eq!(called(&with("clickable", |node| node.opaque = true)), ["unreadable"]);
}

#[test]
fn an_address_tells_a_sign_in_by_the_words_such_addresses_are_made_of() {
    for url in ["https://login.shop.example/", "https://shop.example/sign-in?next=1", "https://shop.example/users/sign_up", "https://accounts.example.com/v3/identifier", "https://shop.example/login.php", "https://shop.example/#/login"] {
        assert!(is_a_sign_in(url), "{url}");
    }
    for url in ["https://shop.example/", "https://shop.example/account/orders", "https://blog.example/how-we-login-at-work", "https://shop.example/authors", "about:blank", ""] {
        assert!(!is_a_sign_in(url), "{url}");
    }
}

/// What a page calls for is told once, stands where it was told while the run goes on, and is there still when that step is folded away.
#[test]
fn a_guide_is_told_once_and_outlives_the_fold_of_its_step() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let config = Config { history_tokens: 1_200, keep_turns: 2, max_stale: 100, ..Config::default() };
    let agent = Agent::new(config, Box::new(Reading(calls.clone())));
    let id = agent.start(task(crate::task::Mode::Dom), Profile::default());
    let form = |n: u32| page(&format!("https://shop.example/{n}"), (1..=30).map(|at| node(at, "textbox", &format!("Part {at} of order {n}"))).collect());
    for n in 1..=14 {
        let obs = if n == 1 { page("https://shop.example/", vec![node(1, "heading", "Parts")]) } else { form(n) };
        agent.step(&id, obs).unwrap();
    }
    let calls = calls.lock().unwrap();
    let rule = "FORMS, for the rest of the run:";
    assert!(calls[0].iter().all(|text| !text.contains(rule)), "the first page has no form");
    for (at, call) in calls.iter().enumerate().skip(1) {
        let told = call.iter().filter(|text| text.contains(rule)).count();
        assert_eq!((told, call.last().unwrap().contains(rule)), (1, at == 1), "call {}", at + 1);
    }
    assert!(calls.last().unwrap()[1].contains("Your instructions that came with earlier looks, which still hold:"), "its step was folded away");
}

/// A run that sees pictures alone has no map to tell a form by.
#[test]
fn a_run_that_sees_only_pictures_is_told_of_forms_and_sign_ins_at_its_first_look() {
    let agent = Agent::new(Config::default(), Box::new(Reading(Arc::default())));
    let id = agent.start(task(crate::task::Mode::Image), Profile::default());
    let handle = agent.session(&id).unwrap();
    let names: Vec<String> = agent.guides_due(&handle.lock().unwrap(), &Observation::default()).into_iter().map(|guide| guide.name).collect();
    assert_eq!(names, ["form", "sign-in"]);
}
