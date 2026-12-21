//! Small tasks run through the real harness and a real Chromium window.
//!
//! The scripted model has to read the page map the harness shows it. The run's browser is the
//! harness's own (`browse::Tab`, with its page script); Chromium, through Playwright, is only the
//! platform's page (`chromium.rs`), as CEF is on Sid's desktop. Run with:
//!
//! ```sh
//! cargo test --test browser_tasks -- --nocapture
//! ```

use std::path::PathBuf;
use std::process::Command;

use sid_harness::browse::{Pace, Tab};
use sid_harness::mission::Teller;
use sid_harness::ports::{Error, Model, ModelRequest, ModelResponse};
use sid_harness::profile::Profile;
use sid_harness::run::{self, Agent, Config, Status};
use sid_harness::task::{Mode, Task};

#[path = "chromium.rs"]
mod chromium;

use chromium::Chromium;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn browser_ready() -> bool {
    Command::new("node")
        .arg("-e")
        .arg("import('playwright').then(() => process.exit(0), () => process.exit(1))")
        .current_dir(root().join("tests/browser"))
        .status()
        .is_ok_and(|status| status.success())
}

struct ReadingModel {
    goal: &'static str,
    /// Where the test pages are served.
    base: String,
}

impl Model for ReadingModel {
    fn name(&self) -> &str {
        "reading-fixture"
    }

    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let seen = request
            .messages
            .last()
            .map(|message| message.text.as_str())
            .unwrap_or("");
        let content = match self.goal {
            "price" => price(seen),
            "verification" => {
                if seen.contains("Local checkbox checked.") {
                    done("Local checkbox checked.", "Local checkbox checked.")
                } else {
                    let target = control(seen, "checkbox", "I am human")
                        .expect("the local verification checkbox was not on the page map");
                    working(
                        "Ticking the local checkbox.",
                        format!(r#"{{"kind":"click","target":{target}}}"#),
                    )
                }
            }
            "docs" => docs(seen),
            "order" => order(seen),
            "reads" => reads(seen, &self.base),
            _ => unreachable!("the test names every goal"),
        };
        println!(
            "  goal {}: {}",
            self.goal,
            content.lines().next().unwrap_or("")
        );
        Ok(ModelResponse {
            content,
            model: self.name().into(),
            ..Default::default()
        })
    }
}

fn price(seen: &str) -> String {
    assert!(
        seen.contains("\"The price is 20 euros.\""),
        "the browser did not show the price line:\n{seen}"
    );
    done("The price is 20 euros.", "The price is 20 euros.")
}

fn docs(seen: &str) -> String {
    if let Some(title) = control(seen, "heading", "Sid Harness Demo") {
        assert!(title > 0);
        return done("Sid Harness Demo", "Sid Harness Demo");
    }
    let docs = control(seen, "link", "Docs").expect("the home page did not show its Docs link");
    working(
        "Opening the docs.",
        format!(r#"{{"kind":"click","target":{docs}}}"#),
    )
}

fn order(seen: &str) -> String {
    if seen.contains("\"Thank you, Ada Lovelace.\"") {
        return done(
            "The order was sent for Ada Lovelace.",
            "Thank you, Ada Lovelace.",
        );
    }
    if let Some(name) = empty_field(seen, "Full name") {
        return working(
            "Filling in the name.",
            format!(
                r#"{{"kind":"click","target":{name}}},{{"kind":"type","text":"Ada Lovelace"}}"#
            ),
        );
    }
    if let Some(email) = empty_field(seen, "Email") {
        return working(
            "Filling in the email.",
            format!(
                r#"{{"kind":"click","target":{email}}},{{"kind":"type","text":"ada@example.com"}}"#
            ),
        );
    }
    let send =
        control(seen, "button", "Place order").expect("the order button was not on the page");
    working(
        "Sending the order.",
        format!(r#"{{"kind":"click","target":{send}}}"#),
    )
}

/// Reads the shop and the docs out of sight, from the home page, and answers from both.
fn reads(seen: &str, base: &str) -> String {
    if seen.contains("The price is 20 euros.") && seen.contains("Sid Harness Demo") {
        return done("The kettle is 20 euros.", "The price is 20 euros.");
    }
    working(
        "Reading the shop and the docs out of sight.",
        format!(r#"{{"kind":"read_pages","urls":["{base}shop.html","{base}docs.html"]}}"#),
    )
}

fn control(seen: &str, role: &str, name: &str) -> Option<u32> {
    seen.lines().find_map(|line| {
        let marker = format!("{role}[");
        let start = line.find(&marker)? + marker.len();
        let end = line[start..].find(']')? + start;
        let id = line[start..end].parse().ok()?;
        line.contains(&format!("\"{name}\"")).then_some(id)
    })
}

fn empty_field(seen: &str, name: &str) -> Option<u32> {
    let id = control(seen, "textbox", name)?;
    let line = seen
        .lines()
        .find(|line| line.contains(&format!("textbox[{id}]")))?;
    (!line.contains("value=")).then_some(id)
}

fn working(message: &str, actions: String) -> String {
    format!(r#"{{"status":"working","message":"{message}","actions":[{actions}]}}"#)
}

fn done(answer: &str, source: &str) -> String {
    format!(
        r#"{{"status":"done","message":"{answer}","answer":"{answer}","source":[{{"text":"{source}"}}],"actions":[]}}"#
    )
}

fn run_task(goal: &'static str, start: &str, instruction: &str) -> sid_harness::run::Step {
    run_on(goal, start, instruction, true)
}

/// A task on a page with real input or, as on a phone, without it.
fn run_on(goal: &'static str, start: &str, instruction: &str, real_input: bool) -> sid_harness::run::Step {
    assert!(
        browser_ready(),
        "run npm install in tests/browser before this test"
    );
    let mut task = Task::new(instruction);
    task.mode = Mode::Dom;
    task.survey = false;
    task.persistence.max_steps = 8;
    let chromium = Chromium::launch(&root().join("tests/browser/browser.mjs"))
        .expect("Chromium did not start");
    let chromium = if real_input {
        chromium
    } else {
        chromium.without_real_input()
    };
    // The harness reads web pages only: the test pages are served over HTTP.
    let base = chromium
        .serve(&root().join("tests/pages"))
        .expect("the test pages are not served");
    let model = ReadingModel {
        goal,
        base: base.clone(),
    };
    let agent = Agent::new(Config::default(), Box::new(model));
    let id = agent.start(task, Profile::default());
    // The run may read pages out of sight, as a run in Sid's sidebar does.
    let mut browser =
        Tab::new(Box::new(chromium), Pace::default(), Teller::new(|_| {})).with_tabs(true);
    browser
        .open(&format!("{base}{start}"))
        .expect("the page did not open");
    let step = run::drive(&agent, &id, &mut browser).expect("the harness run failed");
    agent.end(&id);
    println!(
        "{goal}: {:?} — {}",
        step.status,
        step.answer.as_deref().unwrap_or(&step.message)
    );
    step
}

#[test]
fn the_agent_reads_a_price_from_the_open_page() {
    let step = run_task(
        "price",
        "shop.html",
        "Tell me the price of the kettle.",
    );
    assert_eq!(step.status, Status::Done);
    assert_eq!(step.answer.as_deref(), Some("The price is 20 euros."));
}

#[test]
fn the_agent_follows_the_docs_link_and_reads_its_title() {
    let step = run_task(
        "docs",
        "home.html",
        "Open Docs and tell me the title of that page.",
    );
    assert_eq!(step.status, Status::Done);
    assert_eq!(step.answer.as_deref(), Some("Sid Harness Demo"));
}

#[test]
fn the_agent_fills_the_order_form_and_sends_it() {
    let step = run_task(
        "order",
        "order.html",
        "Order a kettle for Ada Lovelace at ada@example.com.",
    );
    assert_eq!(step.status, Status::Done);
    assert_eq!(
        step.answer.as_deref(),
        Some("The order was sent for Ada Lovelace.")
    );
}

#[test]
fn the_agent_reads_two_pages_out_of_sight_and_answers_from_them() {
    let step = run_task(
        "reads",
        "home.html",
        "Read the shop and the docs pages without leaving this one, and tell me the kettle's price.",
    );
    assert_eq!(step.status, Status::Done);
    assert_eq!(step.answer.as_deref(), Some("The kettle is 20 euros."));
}

/// A phone's web view takes no real input: the same form is filled and sent by the page script's events.
#[test]
fn the_agent_fills_the_order_form_by_script_events_with_no_real_input() {
    let step = run_on(
        "order",
        "order.html",
        "Order a kettle for Ada Lovelace at ada@example.com.",
        false,
    );
    assert_eq!(step.status, Status::Done);
    assert_eq!(
        step.answer.as_deref(),
        Some("The order was sent for Ada Lovelace.")
    );
}

/// The agent ticks the local checkbox itself in Auto mode. The fixture simulates the state change;
/// no external service or network credentials are used.
#[test]
fn the_agent_solves_a_local_verification_check_in_auto_mode() {
    use sid_harness::{ports::Browser, skill, task::Autonomy};
    let chromium = Chromium::launch(&root().join("tests/browser/browser.mjs")).unwrap();
    let base = chromium.serve(&root().join("tests/pages")).unwrap();
    let url = format!("{base}verification.html");
    let mut browser = Tab::new(Box::new(chromium), Pace::default(), Teller::new(|_| {}));
    browser.open(&url).unwrap();
    let mut task = Task::new("Report the local test result").with_autonomy(Autonomy::Auto);
    task.mode = Mode::Dom;
    task.survey = false;
    task.skills = vec![skill::built_in(skill::HCAPTCHA).unwrap()];
    let agent = Agent::new(
        Config {
            answer_waits: true,
            ..Config::default()
        },
        Box::new(ReadingModel {
            goal: "verification",
            base,
        }),
    );
    let id = agent.start(task, Profile::default());
    let tick = agent.step(&id, browser.observe(false).unwrap()).unwrap();
    assert!(tick.hand.is_none(), "Auto mode solves the check itself");
    assert_eq!(tick.actions.len(), 1, "{:?}", tick.actions);
    let results = browser.act(&tick.actions).unwrap();
    assert!(results.iter().all(|result| result.ok), "{results:?}");
    let step = agent.step(&id, browser.observe(false).unwrap()).unwrap();
    assert_eq!(step.status, Status::Done);
    assert_eq!(step.answer.as_deref(), Some("Local checkbox checked."));
    agent.end(&id);
}
