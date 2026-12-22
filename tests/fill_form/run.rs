//! A whole run on a long form: how often the model is asked, from the first look at an empty form to the page's word that it was sent.

use std::sync::{Arc, Mutex};

use sid_harness::ports::{Answer, Decider, Decision, Error, Model, ModelRequest, ModelResponse, Verdicts};
use sid_harness::profile::Profile;
use sid_harness::run::{self, Agent, Config, Status};
use sid_harness::task::{Autonomy, Mode, Task};

use super::whole::ANSWERS;
use super::*;

/// A model that reads the map it is shown: its first answer gives the whole form and the button that sends it, and its next what the
/// page says then. Every look it had is kept.
struct Reads(Arc<Mutex<Vec<String>>>);

impl Model for Reads {
    fn name(&self) -> &str {
        "reads-the-map"
    }

    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let seen = request.messages.last().map(|message| message.text.clone()).unwrap_or_default();
        let number = |name: &str| -> u32 {
            let line = seen.lines().find(|line| line.contains(&format!("] {name:?}")) && !line.trim_start().starts_with("heading[")).unwrap_or_else(|| panic!("no control {name:?} on the map:\n{seen}"));
            line.split_once('[').unwrap().1.split_once(']').unwrap().0.parse().unwrap()
        };
        let content = if seen.contains("Thank you, Ada.") {
            json!({"status": "done", "message": "The survey was sent.", "answer": "The survey was sent.", "source": [{"text": "Thank you, Ada."}], "actions": []})
        } else {
            let value = |given: &Given| match given {
                Text(text) | Pick(text) => json!(text),
                Set(on) => json!(on),
            };
            let entries: Vec<Value> = ANSWERS.iter().map(|(name, given)| json!({"target": number(name), "value": value(given)})).collect();
            json!({"status": "working", "message": "Filling in the survey and sending it.", "actions": [
                {"kind": "fill", "entries": entries},
                {"kind": "click", "target": number("Send"), "label": "Send", "commit": "send", "check": "exists \"Thank you, Ada.\""},
            ]})
        };
        self.0.lock().unwrap().push(seen);
        Ok(ModelResponse { content: content.to_string(), model: self.name().into(), ..Default::default() })
    }
}

/// A decision model for a page that took the form: nothing is loading, in the way or refused, and what the page is to show it shows.
/// What it is asked is kept.
struct Judges(Arc<Mutex<Vec<String>>>);

impl Decider for Judges {
    fn name(&self) -> &str {
        "took-it"
    }

    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        self.0.lock().unwrap().extend(decision.questions.keys().cloned());
        let no = ["loading", "blocked", "contradicted", "outcome"];
        let answers = decision.questions.keys().map(|key| (key.clone(), Answer { probability: Some(if no.contains(&key.as_str()) { 0. } else { 1. }), ..Default::default() })).collect();
        Ok(Verdicts { answers, ..Default::default() })
    }
}

/// Twenty-six controls of every kind are filled and the form is sent on one answer of the model; its next one is the last.
#[test]
fn a_long_form_is_filled_and_sent_on_one_answer() {
    let (looks, asked) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
    let mut browser = browser(SURVEY);
    let agent = Agent::new(Config::default(), Box::new(Reads(looks.clone()))).with_decider(Box::new(Judges(asked.clone())));
    let mut task = Task::new("Fill in the river survey for Ada Marsh and send it.").with_autonomy(Autonomy::Auto);
    task.mode = Mode::Dom;
    task.survey = false;
    let id = agent.start(task, Profile::default());
    let started = Instant::now();
    let step = run::drive(&agent, &id, &mut browser).expect("the run failed");
    let (looks, asked) = (looks.lock().unwrap(), asked.lock().unwrap());
    println!("answers of the model, questions to the decision model, ms: {}, {}, {}", looks.len(), asked.len(), started.elapsed().as_millis());
    assert_eq!(step.status, Status::Done, "{step:?}");
    assert_eq!(looks.len(), 2, "one answer for the form, one for the end:\n{}", looks[1]);
    assert!(looks[1].contains(&format!("filled in: {} controls hold what you gave", ANSWERS.len())), "{}", looks[1]);
    let heard = heard(&mut browser);
    assert_eq!((&heard["state"], &heard["gauge"], &heard["news"]), (&json!("Oregon"), &json!("Gauge 137"), &json!("true")), "{heard}");
}
