//! The benchmark's runner (`examples/benchmark/run.rs`) on a page of its own, with models that are told what to say: no key,
//! no site and nothing to pay. Run with `cargo test --test benchmark`.

#[path = "chromium.rs"]
mod chromium;
#[path = "../examples/benchmark/run.rs"]
mod run;

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use sid_harness::{
    conduct::options::{Clients, Models},
    decisions::Decisions,
    mission::picture::Drawer,
    openrouter::{OpenRouter, UreqTransport},
    ports::{Answer, Decider, Decision, Error, Model, ModelRequest, ModelResponse, QuestionKind, Usage, Verdicts},
};

use chromium::Chromium;
use run::{Given, Outcome, carry_out};

const DONE: &str = r#"{"status":"done","message":"Found it.","answer":"The kettle costs 20 euros.","source":[{"text":"The price is 20 euros."}],"actions":[]}"#;
const HANDS_OVER: &str = r#"{"status":"need_person","message":"The shop asks to sign in.","stop":{"reason":"credentials","problem":"The shop asks for a password.","action":"Sign in."},"actions":[]}"#;
/// What each scripted answer costs, in dollars.
const PRICE: f64 = 0.001;

/// Says what the page is driven by, and keeps what it was shown.
struct Script {
    steps: Vec<&'static str>,
    seen: Mutex<Vec<String>>,
}

/// The models of a run on the page at `start`: the router picks the browser, the sheet starts it there, and `script` drives it.
struct Scripted {
    start: String,
    script: Arc<Script>,
}

enum Says {
    Sheet(String),
    Steps(Arc<Script>),
}

impl Model for Says {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let content = match self {
            Says::Sheet(start) => format!(
                r#"{{"start_url":"{start}","done_when":"the price is read","approach":[],"watch_out":[],"allow":{{}},"relentless":false,"show_screen":false,"summary":"Find the price"}}"#
            ),
            Says::Steps(script) => {
                let mut seen = script.seen.lock().unwrap();
                seen.push(request.messages.last().map(|message| message.text.clone()).unwrap_or_default());
                script.steps[(seen.len() - 1).min(script.steps.len() - 1)].into()
            }
        };
        Ok(ModelResponse { content, usage: Usage { cost: PRICE, ..Default::default() }, ..Default::default() })
    }

    fn name(&self) -> &str {
        "scripted"
    }
}

/// Picks the browser for the request, and says no to everything else.
struct Browses;

impl Decider for Browses {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let answer = |kind| match kind {
            QuestionKind::Choice => Answer { choice: Some("act".into()), probabilities: [("act".to_owned(), 0.97)].into(), ..Default::default() },
            QuestionKind::YesNo => Answer { probability: Some(0.), ..Default::default() },
        };
        Ok(Verdicts { answers: decision.questions.into_iter().map(|(key, question)| (key, answer(question.kind))).collect(), ..Default::default() })
    }

    fn name(&self) -> &str {
        "browses"
    }
}

impl Clients for Scripted {
    fn client(&self, _model: &str) -> Box<dyn Model + Send + Sync> {
        Box::new(Says::Sheet(self.start.clone()))
    }
    fn driver(&self, _model: &str) -> Box<dyn Model + Send + Sync> {
        Box::new(Says::Steps(self.script.clone()))
    }
    fn summarizer(&self, model: &str, _timeout: Duration) -> Box<dyn Model + Send + Sync> {
        self.client(model)
    }
    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        OpenRouter::new("none", model, "http://127.0.0.1:9", effort, Box::new(UreqTransport::default()))
    }
    fn openrouter(&self) -> bool {
        false
    }
    fn decisions(&self, model: &str) -> Decisions {
        Decisions::new(false, "none".to_owned().into(), model)
    }
    fn decider(&self, _model: &str) -> Box<dyn Decider + Send + Sync> {
        Box::new(Browses)
    }
    fn router(&self, _model: &str) -> Box<dyn Decider + Send + Sync> {
        Box::new(Browses)
    }
    fn drawer(&self) -> Result<Drawer, String> {
        Err("no model draws here".into())
    }
}

/// Carries out a task on the test shop with these steps, and gives how it went and what the driving model was shown.
fn carried(steps: &[&'static str], limit: Option<Duration>) -> (Outcome, Vec<String>, tempfile::TempDir) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let chromium = Chromium::launch(&root.join("tests/browser/browser.mjs")).expect("Chromium did not start: run npm install in tests/browser");
    let base = chromium.serve(&root.join("tests/pages")).unwrap();
    let script = Arc::new(Script { steps: steps.to_vec(), seen: Mutex::default() });
    let runs = tempfile::tempdir().unwrap();
    let given = Given {
        task: "What does the kettle cost?".into(),
        models: Models { driving: "driving".into(), decider: "decider".into(), ..Models::default() },
        runs: runs.path().into(),
        limit,
    };
    let outcome = carry_out(given, Arc::new(Scripted { start: format!("{base}shop.html"), script: script.clone() }), chromium);
    let seen = script.seen.lock().unwrap().clone();
    (outcome, seen, runs)
}

#[test]
fn a_task_comes_back_with_its_answer_its_cost_and_the_record_of_its_steps() {
    let (outcome, seen, _runs) = carried(&[DONE], None);
    assert!(outcome.done && outcome.cut.is_empty(), "{outcome:?}");
    assert!(outcome.answer.contains("20 euros"), "{outcome:?}");
    assert!(seen[0].contains("The price is 20 euros."), "the page was not read:\n{}", seen[0]);
    assert!(outcome.cost >= PRICE && outcome.seconds > 0., "{outcome:?}");
    let folder = outcome.folder.unwrap();
    assert!(folder.join("ending.json").exists());
    let leg = std::fs::read_dir(&folder).unwrap().flatten().map(|entry| entry.path()).find(|path| path.is_dir()).expect("the record of the steps");
    assert!(leg.join("001.json").exists() && leg.join("001.jpg").exists(), "{leg:?}");
}

#[test]
fn a_page_that_waits_for_a_person_is_left_since_nobody_comes() {
    // The harness has the run look the page over before it takes a first word that a person is needed.
    let (outcome, seen, _runs) = carried(&[HANDS_OVER, HANDS_OVER, DONE], None);
    assert!(outcome.done, "{outcome:?}");
    assert!(seen.iter().any(|shown| shown.contains("I am away")), "the run was not told that nobody comes:\n{}", seen.join("\n=====\n"));
}

#[test]
fn a_run_that_only_hands_the_page_over_is_stopped() {
    let (outcome, seen, _runs) = carried(&[HANDS_OVER], None);
    assert_eq!((outcome.done, outcome.cut), (false, "hands"), "{outcome:?}");
    assert!(seen.len() >= 3, "it was told each time that nobody comes: {} calls", seen.len());
}

#[test]
fn a_task_ends_at_the_benchmarks_time() {
    let waits = r#"{"status":"working","message":"Waiting.","actions":[{"kind":"wait","ms":900}]}"#;
    let (outcome, ..) = carried(&[waits], Some(Duration::from_secs(4)));
    assert_eq!((outcome.done, outcome.cut), (false, "time"), "{outcome:?}");
    assert!(outcome.seconds < 30., "{outcome:?}");
}
