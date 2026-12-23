//! The models of the run, which answer by what they are shown: who reads the request, who drives the run that gives the gardens
//! out, who drives each garden's, and who judges the pages.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use serde_json::{Value, json};
use sid_harness::{
    conduct::options::Clients,
    decisions::Decisions,
    mission::picture::Drawer,
    openrouter::{OpenRouter, UreqTransport},
    ports::{Answer, Decider, Decision, Error, Model, ModelRequest, ModelResponse, QuestionKind, Verdicts},
};

use super::Asked;

pub(super) struct Scripted {
    sheet: Arc<str>,
    order: Arc<Value>,
    thinks: Duration,
}

impl Scripted {
    pub(super) fn new(pages: &str, asked: &Asked) -> Self {
        let parts: Vec<Value> = (1..=asked.gardens)
            .map(|garden| {
                let full = if asked.full.contains(&garden) { "&full=1" } else { "" };
                json!({"title": format!("Garden {garden}"), "task": format!("Send the form of garden {garden}."), "url": format!("{pages}form.html?garden={garden}{full}")})
            })
            .collect();
        let sheet = json!({
            "start_url": format!("{pages}index.html?of={}", asked.gardens), "done_when": format!("{} gardens have the form", asked.enough), "approach": [], "watch_out": [], "allow": {},
            "relentless": false, "show_screen": false, "summary": "Offer help to the gardens",
        });
        let order = json!({
            "title": "Gardens", "together": "Fill in the garden's form for Ada Marsh with letter.pdf, send it, and keep a picture of what the page answers.",
            "parts": parts, "tell": ["number"], "done_when": "the page thanks Ada", "enough": asked.enough,
        });
        Self { sheet: sheet.to_string().into(), order: Arc::new(order), thinks: asked.thinks }
    }
}

impl Clients for Scripted {
    fn client(&self, _model: &str) -> Box<dyn Model + Send + Sync> {
        Box::new(Says(self.sheet.clone()))
    }
    fn driver(&self, _model: &str) -> Box<dyn Model + Send + Sync> {
        Box::new(Drives { order: self.order.clone(), thinks: self.thinks })
    }
    fn summarizer(&self, _model: &str, _timeout: Duration) -> Box<dyn Model + Send + Sync> {
        Box::new(Says("A summary.".into()))
    }
    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        // An address where nobody answers: no model is asked over the network.
        OpenRouter::new("key", model, "http://127.0.0.1:9", effort, Box::new(UreqTransport::default()))
    }
    fn openrouter(&self) -> bool {
        false
    }
    fn decisions(&self, model: &str) -> Decisions {
        Decisions::new(false, zeroize::Zeroizing::new("key".into()), model)
    }
    fn decider(&self, _model: &str) -> Box<dyn Decider + Send + Sync> {
        Box::new(Judges)
    }
    fn router(&self, _model: &str) -> Box<dyn Decider + Send + Sync> {
        Box::new(Judges)
    }
    fn drawer(&self) -> Result<Drawer, String> {
        Err("no model draws here".into())
    }
}

/// A model with one answer.
struct Says(Arc<str>);

impl Model for Says {
    fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
        Ok(ModelResponse { content: self.0.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "says"
    }
}

/// Whoever drives a page: the run that has the list, or one garden's, which is told of its part at the end of its instructions.
struct Drives {
    order: Arc<Value>,
    thinks: Duration,
}

impl Model for Drives {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        std::thread::sleep(self.thinks);
        let is_part = request.messages.iter().any(|message| message.text.contains("\n# Your part\n\n"));
        // The look, with the map of the step it points to when the page has not changed since.
        let texts: Vec<&str> = request.messages.iter().map(|message| message.text.as_str()).collect();
        let last = texts.last().copied().unwrap_or_default();
        let mapped = texts.iter().rev().find(|text| text.contains("VIEW y=")).copied().unwrap_or_default();
        let seen = &if last.contains("The page has not changed since step") { format!("{last}\n{mapped}") } else { last.to_owned() };
        // It is asked too which of the answers given on a form are worth keeping for the next.
        let reply = match (is_part, seen.starts_with("The task was: ")) {
            (_, true) => json!({"answers": []}),
            (true, _) => garden(seen),
            (false, _) => self.lead(seen),
        };
        Ok(ModelResponse { content: reply.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "drives"
    }
}

impl Drives {
    fn lead(&self, seen: &str) -> Value {
        let Some((_, came)) = seen.split_once("Connected tool \"Side by side\"") else {
            assert!(seen.contains("Garden 1") && seen.contains("Gardens that look for helpers"), "the list is read first:\n{seen}");
            return json!({"status": "working", "message": "Sending the forms side by side.", "actions": [], "tool": null, "tools": [{"id": "workers", "argumentsJson": self.order.to_string()}]});
        };
        let count = came.split_once(" parts, ").and_then(|(_, rest)| rest.split_whitespace().next()).unwrap_or("no");
        json!({
            "status": "done", "message": "The forms are sent.", "answer": format!("{count} gardens have your letter."),
            "source": [{"text": "Gardens that look for helpers"}], "actions": [],
        })
    }
}

/// The step of one garden, by what its page shows.
fn garden(seen: &str) -> Value {
    if seen.contains(" is full. Your form was not kept.") {
        return json!({"status": "stuck", "message": "The garden is full.", "stop": {"reason": "unavailable", "problem": "The garden is full, and it did not keep the form.", "action": "Ask another garden."}, "actions": []});
    }
    let Some((_, number)) = seen.split_once("Your number is ") else { return fill(seen) };
    let number: String = number.chars().take_while(char::is_ascii_digit).collect();
    if !seen.contains("answer.png") {
        return json!({"status": "working", "message": "Keeping what the page says.", "actions": [{"kind": "capture", "name": "answer.png", "whole": null, "target": null}]});
    }
    json!({
        "status": "done", "message": "The form was sent.", "answer": format!("The garden has the letter.\nnumber: {number}"),
        "source": [{"text": format!("Your number is {number}.")}], "actions": [],
    })
}

fn fill(seen: &str) -> Value {
    let garden = seen.split_once("Help in Garden ").unwrap_or_else(|| panic!("no garden's page:\n{seen}")).1;
    let garden: String = garden.chars().take_while(char::is_ascii_digit).collect();
    let garden = format!("Garden {garden}");
    let node = |name: &str| -> u32 {
        let line = seen.lines().find(|line| line.contains(&format!("] {name:?}"))).unwrap_or_else(|| panic!("no control {name:?} on the map:\n{seen}"));
        line.split_once('[').unwrap().1.split_once(']').unwrap().0.parse().unwrap()
    };
    let entries: Vec<Value> = [
        ("Full name", json!("Ada Marsh")),
        ("Email", json!("ada@marsh.example")),
        ("Free from", json!("06/05/2027")),
        ("Day", json!("Saturday")),
        ("Why this garden?", json!(format!("I walk past {garden} every day."))),
        ("I can lift a full can", json!(true)),
        ("Your letter", json!("letter.pdf")),
    ]
    .into_iter()
    .map(|(name, value)| json!({"target": node(name), "value": value}))
    .collect();
    json!({"status": "working", "message": "Filling in the form and sending it.", "actions": [
        {"kind": "fill", "entries": entries},
        {"kind": "click", "target": node("Send"), "label": "Send", "commit": "send", "check": "exists \"Thank you, Ada\""},
    ]})
}

/// A decision model for pages that work as they should: the request is work on pages, nothing is loading, in the way or refused, and
/// what a page is to show it shows.
struct Judges;

impl Decider for Judges {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let no = ["loading", "blocked", "contradicted", "outcome"];
        let answers = decision.questions.iter().map(|(key, question)| {
            let answer = match question.kind {
                QuestionKind::Choice => Answer { choice: Some("act".into()), probabilities: BTreeMap::from([("act".into(), 0.97)]), ..Default::default() },
                QuestionKind::YesNo => Answer { probability: Some(if no.contains(&key.as_str()) { 0. } else { 1. }), ..Default::default() },
            };
            (key.clone(), answer)
        });
        Ok(Verdicts { answers: answers.collect(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "judges"
    }
}
