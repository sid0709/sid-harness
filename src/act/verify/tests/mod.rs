use super::*;

use crate::profile::Profile;
use crate::run::Config;
use crate::task::{Allowance, Irreversible, Task};
use crate::testing::{Asked, Replying, Sure, look as look_at};
use std::sync::{Arc, Mutex};

/// A task whose send the run may press on its own.
fn task() -> Task {
    Task::new("fill the form").allow(Irreversible::Send, Allowance::Auto)
}

/// An agent whose model always plans the same two batches and whose checker is this sure of
/// a match, with the texts the model is sent.
const PLAN: &str = r#"{"status":"working","message":"Filling.","actions":[
        {"kind":"click","x":10,"y":10,"label":"Name","check":"the Name field is focused"},
        {"kind":"type","text":"A. Person","check":"the Name field shows A. Person"},
        {"kind":"click","x":10,"y":50,"label":"Send","commit":"send","check":"a thank-you"}]}"#;

fn agent(matches: f64) -> (Agent, Arc<Mutex<Vec<String>>>) {
    agent_sure(matches, 0.0)
}

/// An agent whose checker is this sure of a match and this sure of the opposite.
fn agent_sure(matches: f64, contradicted: f64) -> (Agent, Arc<Mutex<Vec<String>>>) {
    let (model, seen) = Replying::new(PLAN);
    (Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, matches), (ASK_CONTRADICTED, contradicted)])), seen)
}

/// A model that answers each call with the next of its replies, then repeats the last.
struct Sequenced(Vec<&'static str>, Mutex<usize>, Arc<Mutex<Vec<String>>>);

impl crate::ports::Model for Sequenced {
    fn complete(&self, request: crate::ports::ModelRequest) -> Result<crate::ports::ModelResponse, crate::ports::Error> {
        self.2.lock().unwrap().push(request.messages.last().map(|m| m.text.clone()).unwrap_or_default());
        let mut n = self.1.lock().unwrap();
        let reply = self.0[(*n).min(self.0.len() - 1)];
        *n += 1;
        Ok(crate::ports::ModelResponse { content: reply.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "sequenced"
    }
}

fn ids(step: &Step) -> Vec<&str> {
    step.actions.iter().map(|a| a.id.as_str()).collect()
}


mod batches;
mod decisions;
