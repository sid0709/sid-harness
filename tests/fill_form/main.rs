//! A form filled in one go in a real browser (`browse/tab/act/fill.rs`, `see/page_fill.js`): what each kind of control ends up
//! holding, whether the page itself heard of it, and what is told of the ones that do not take their value. The forms are made
//! up. Run with `cargo test --test fill_form`; `-- --nocapture measured` prints what a form costs in calls and time.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Value, json};
use sid_harness::{
    action::{Action, Kind},
    browse::{Pace, Tab},
    handed::RunVault,
    mission::Teller,
    observe::{ActionResult, Observation},
    page::PageNode,
    ports::Browser,
    secrets::Secrets,
    task::Resource,
};

#[path = "../chromium.rs"]
mod chromium;
mod given;
mod run;
mod told;
mod values;
mod whole;

use chromium::Chromium;

const FORM: &str = "https://form.example/";
const SURVEY: &str = include_str!("../pages/forms/survey.html");

fn chromium(body: &str) -> Chromium {
    let script: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/browser/browser.mjs");
    let chromium = Chromium::launch(&script).expect("Chromium did not start: run npm install in tests/browser");
    chromium.fixture("GET", FORM, 200, body, "text/html; charset=utf-8").unwrap();
    chromium
}

fn tab(chromium: Chromium) -> Tab {
    let mut tab = Tab::new(Box::new(chromium), Pace::default(), Teller::new(|_| {}));
    tab.open(FORM).expect("the page did not open");
    tab
}

fn browser(body: &str) -> Tab {
    tab(chromium(body))
}

fn look(browser: &mut Tab) -> Observation {
    browser.observe(false).expect("the page was not read")
}

fn nodes(look: &Observation) -> &[PageNode] {
    &look.page.as_ref().expect("a page map").nodes
}

fn node<'a>(look: &'a Observation, name: &str) -> &'a PageNode {
    let named = || nodes(look).iter().filter(|node| !node.is_text() && !["option", "heading"].contains(&node.role.as_str()) && node.name == name);
    let found = named().find(|node| node.is_control()).or_else(|| named().next());
    found.unwrap_or_else(|| {
        let names: Vec<String> = nodes(look).iter().filter(|node| node.is_control()).map(|node| format!("{} {:?}", node.role, node.name)).collect();
        panic!("no control {name:?} in {}", names.join(", "))
    })
}

/// What a control is to hold: text is typed, `Pick` chosen, a yes or no set.
#[derive(Clone, Copy)]
enum Given<'a> {
    Text(&'a str),
    Pick(&'a str),
    Set(bool),
}
use Given::{Pick, Set, Text};

fn entries(look: &Observation, given: &[(&str, Given)]) -> Vec<Action> {
    given.iter().enumerate().map(|(at, (name, value))| entry(at, node(look, name), value)).collect()
}

fn entry(at: usize, node: &PageNode, value: &Given) -> Action {
    let (kind, key, held, on) = match value {
        Text(text) => ("type", "text", json!(text), Value::Null),
        Pick(option) => ("choose", "option", json!(option), Value::Null),
        Set(on) => ("click", "x", json!(node.x), json!(on)),
    };
    let mut action = json!({
        "id": format!("s1a1e{}", at + 1), "kind": kind, "label": node.name, "y": node.y,
        "target": {"id": node.id, "role": node.role, "name": node.name, "frame": node.frame},
        "entry": {"of": "s1a1"},
    });
    action[key] = held;
    if !on.is_null() {
        action["entry"]["on"] = on;
    }
    serde_json::from_value(action).unwrap()
}

/// Fills the controls and gives what is told of each, by its name.
fn fill(browser: &mut Tab, given: &[(&str, Given)]) -> BTreeMap<String, ActionResult> {
    let seen = look(browser);
    let results = browser.act(&entries(&seen, given)).expect("the form was not filled in");
    assert_eq!(results.len(), given.len());
    given.iter().map(|(name, _)| (*name).to_string()).zip(results).collect()
}

/// What the page itself heard, which it writes into its `heard` text.
fn heard(browser: &mut Tab) -> Value {
    let look = look(browser);
    let text = nodes(&look).iter().rev().find(|node| node.is_text() && node.name.starts_with('{')).map(|node| node.name.clone());
    serde_json::from_str(&text.expect("the page says what it heard")).expect("the page's own words are JSON")
}

fn all_hold(results: &BTreeMap<String, ActionResult>) {
    for (name, result) in results {
        assert!(result.ok && result.proved, "{name}: {result:?}");
    }
}
