use std::error::Error as StdError;

use sid_harness::action::{Action, Kind};
use sid_harness::observe::{ActionResult, Observation, Viewport};
use sid_harness::page::{PageMap, PageNode};
use sid_harness::ports::{Browser, Error, ErrorKind, Model, ModelRequest, ModelResponse};
use sid_harness::profile::Profile;
use sid_harness::run::{self, Agent, Config, Status};
use sid_harness::task::{Mode, Task};

const HOME_URL: &str = "https://example.test/";
const DOCS_URL: &str = "https://example.test/docs";
const DOCS_TITLE: &str = "Sid Harness Demo";

// Scripted replies make this runnable without a model key. The second reply is
// only available after the harness has passed a new observation to the model.
struct FixtureModel;

impl Model for FixtureModel {
    fn name(&self) -> &str {
        "fixture"
    }

    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let current_page = request
            .messages
            .last()
            .and_then(|message| message.text.lines().find(|line| line.starts_with("Page: ")));
        let content = match current_page {
            Some("Page: Home (https://example.test/)") => {
                r#"{"status":"working","message":"Opening the docs.","actions":[{"kind":"navigate","url":"https://example.test/docs"}]}"#
            }
            Some("Page: Sid Harness Demo (https://example.test/docs)") => {
                r#"{"status":"done","message":"Read the title.","answer":"Sid Harness Demo","source":[{"node":1,"text":"Sid Harness Demo"}],"actions":[]}"#
            }
            _ => return Err(Error::new(ErrorKind::Other, "missing fixture observation")),
        };
        Ok(ModelResponse {
            content: content.into(),
            model: self.name().into(),
            ..Default::default()
        })
    }
}

// The same interface a real browser adapter implements. Only the two local
// fixtures are supported here; the URLs label them and are never fetched.
#[derive(Default)]
struct FixtureBrowser {
    at_docs: bool,
}

impl Browser for FixtureBrowser {
    fn observe(&mut self, _survey: bool) -> Result<Observation, Error> {
        let (url, title, role, name, href) = if self.at_docs {
            (DOCS_URL, DOCS_TITLE, "heading", DOCS_TITLE, "")
        } else {
            (HOME_URL, "Home", "link", "Docs", DOCS_URL)
        };
        Ok(Observation {
            url: url.into(),
            title: title.into(),
            viewport: Viewport {
                width: 800,
                height: 600,
                page_width: 800.0,
                page_height: 600.0,
                ..Default::default()
            },
            page: Some(PageMap {
                nodes: vec![PageNode {
                    id: 1,
                    role: role.into(),
                    name: name.into(),
                    href: href.into(),
                    w: 200.0,
                    h: 24.0,
                    ..Default::default()
                }],
            }),
            ..Default::default()
        })
    }

    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        if let [action] = actions
            && let Kind::Navigate { url } = &action.kind
            && url == DOCS_URL
            && !self.at_docs
        {
            self.at_docs = true;
            return Ok(vec![ActionResult {
                id: action.id.clone(),
                ok: true,
                ..Default::default()
            }]);
        }
        Err(Error::new(ErrorKind::Browser, "unexpected fixture action"))
    }
}

fn main() -> Result<(), Box<dyn StdError>> {
    let agent = Agent::new(Config::default(), Box::new(FixtureModel));
    let mut task = Task::new("Open the Docs link and report the title of the page.");
    task.mode = Mode::Dom;
    task.persistence.max_steps = 4;

    let id = agent.start(task, Profile::default());
    let mut browser = FixtureBrowser::default();
    let result = run::drive(&agent, &id, &mut browser);
    agent.end(&id);

    let step = result?;
    if step.status != Status::Done || step.answer.as_deref() != Some(DOCS_TITLE) || !browser.at_docs
    {
        return Err(format!("expected the docs title after navigation, got {step:?}").into());
    }
    println!("Read from sid-harness: {DOCS_TITLE}");
    Ok(())
}
