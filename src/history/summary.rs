//! The handoff summary: what stands in the history for the steps a fold takes away.
//!
//! One line a step (`memory::summary_line`) says what was done and nothing of what was learnt:
//! the value typed in a field, the page that held the answer, the thing that was tried and did not
//! work. After a hundred steps that is the difference between a run that goes on and one that asks
//! the same question twice. So when the history is folded a model is asked to write the handoff
//! summary of what is going away, from the summary it wrote before, the steps themselves and the
//! person's words, with a prompt adapted from OpenAI Codex's context compaction (see
//! `THIRD_PARTY.md`). It is the same model that drives the run unless another was named: the
//! summary is read by the model that goes on, and a model reads its own kind of notes best.
//!
//! The call is made ahead of the fold, on a thread of its own, once the history is near its
//! budget (`fold.rs`), so the step that folds does not wait for it.

use std::time::{Duration, SystemTime};

use serde_json::json;

use crate::memory::Turn;
use crate::model::{clip_text, parse_json};
use crate::ports::{Error, ErrorKind, Message, Model, ModelRequest, Role, Usage};
use crate::trace::{ModelCall, TracedMessage};

/// What the summary is asked for.
pub const HANDOFF_PROMPT: &str = include_str!("prompts/handoff.md");
/// The name its reply schema is sent under.
pub const SCHEMA_NAME: &str = "handoff";
/// The kind a summary call carries in the trace.
pub const CALL_KIND: &str = "summary";

/// The most characters of what a step was told, and of what it answered, a summary is written
/// from.
const TEXT_CHARS: usize = 1500;
const ANSWER_CHARS: usize = 1500;
/// The most characters a summary keeps: a summary longer than this is a log, and would take the
/// room the fold was made to free.
pub const MAX_CHARS: usize = crate::TEXT_CHARS;

/// A summary a model wrote, and what writing it cost.
#[derive(Clone, Debug)]
pub struct Written {
    pub text: String,
    pub usage: Usage,
    pub latency: Duration,
    pub started: SystemTime,
    pub model: String,
    /// What was sent, for the trace.
    sent: Vec<TracedMessage>,
    raw: String,
}

impl Written {
    /// The call, for the trace.
    pub fn call(&self) -> ModelCall {
        ModelCall {
            kind: CALL_KIND.to_string(),
            messages: self.sent.clone(),
            content: self.raw.clone(),
            model: self.model.clone(),
            usage: self.usage,
            latency_ms: self.latency.as_millis() as i64,
            http_attempts: 1,
            started_at: crate::trace::rfc3339(self.started),
            ..Default::default()
        }
    }
}

/// What the model is given: the summary so far, the lines kept for the steps folded since, the
/// person's words, and the steps to fold, oldest first.
pub fn material(prior: Option<&str>, lines: &[String], person: &[String], turns: &[Turn]) -> String {
    let mut out = String::new();
    out.push_str("The summary written when steps were last folded away:\n");
    out.push_str(prior.map(str::trim).filter(|text| !text.is_empty()).unwrap_or("(none yet)"));
    if !lines.is_empty() {
        out.push_str("\n\nOne line each for steps folded since:\n");
        for line in lines {
            out.push_str(&format!("- {line}\n"));
        }
    }
    if !person.is_empty() {
        out.push_str("\nWhat the person wrote to the run, word for word:\n");
        for text in person {
            out.push_str(&format!("- {text}\n"));
        }
    }
    out.push_str("\n\nThe steps to fold away now, oldest first.\n");
    for turn in turns {
        out.push_str(&format!(
            "\n=== Step {} ===\nWhat the model was shown:\n{}\nWhat it answered:\n{}\n",
            turn.number,
            clip_text(turn.text.trim(), TEXT_CHARS),
            clip_text(turn.answer.trim(), ANSWER_CHARS)
        ));
        for text in &turn.person {
            out.push_str(&format!("The person wrote in this step: {text}\n"));
        }
    }
    out
}

/// The schema the summary is asked for under.
pub fn schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary"],
        "properties": {"summary": {"type": "string"}},
    })
}

/// Has a model write the handoff summary of `turns`, over what was folded before them.
pub fn write(model: &dyn Model, prior: Option<&str>, lines: &[String], person: &[String], turns: &[Turn]) -> Result<Written, Error> {
    let started = SystemTime::now();
    let messages = vec![
        Message { role: Role::System, text: HANDOFF_PROMPT.to_string(), cache: true, ..Default::default() },
        Message { role: Role::User, text: material(prior, lines, person, turns), ..Default::default() },
    ];
    let sent = messages.iter().map(|m| TracedMessage { role: if m.role == Role::System { "system" } else { "user" }.to_string(), text: m.text.clone(), images: 0 }).collect();
    let response = model.complete(ModelRequest { messages, schema_name: SCHEMA_NAME.to_string(), schema: schema() })?;
    #[derive(serde::Deserialize)]
    struct Reply {
        summary: String,
    }
    let reply: Reply = parse_json(&response.content).map_err(|why| Error::new(ErrorKind::Server, format!("the summary could not be read: {why}")))?;
    let text = clip_text(reply.summary.trim(), MAX_CHARS);
    if text.is_empty() {
        return Err(Error::new(ErrorKind::Server, "the model wrote an empty summary"));
    }
    Ok(Written { text, usage: response.usage, latency: response.latency, started, model: response.model, sent, raw: response.content })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ModelResponse;

    struct Writes(&'static str);

    impl Model for Writes {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            assert_eq!(request.schema_name, SCHEMA_NAME);
            assert!(request.messages[0].text.contains("CONTEXT CHECKPOINT COMPACTION"));
            Ok(ModelResponse { content: self.0.to_string(), model: "writer".into(), usage: Usage { input_tokens: 900, output_tokens: 80, ..Default::default() }, ..Default::default() })
        }
        fn name(&self) -> &str {
            "writes"
        }
    }

    fn turn(n: u32) -> Turn {
        Turn { number: n, text: format!("Step {n}\nPage: Apply\nNote: x"), answer: format!("{{\"observation\":\"step {n}\"}}"), summary: format!("step {n}"), person: Vec::new(), ..Default::default() }
    }

    #[test]
    fn the_material_holds_what_a_summary_must_not_lose() {
        let mut second = turn(2);
        second.person = vec!["use my work email".to_string()];
        let text = material(Some("Applying to Acme."), &["step 1: opened the form".to_string()], &["only remote jobs".to_string()], &[turn(1), second]);
        for part in ["Applying to Acme.", "- step 1: opened the form", "- only remote jobs", "=== Step 1 ===", "=== Step 2 ===", "The person wrote in this step: use my work email"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(material(None, &[], &[], &[turn(1)]).contains("(none yet)"));
        let mut long = turn(3);
        long.text = "w".repeat(10_000);
        assert!(material(None, &[], &[], &[long]).len() < 3_600);
    }

    #[test]
    fn a_summary_is_read_from_the_models_json_and_its_call_is_traced() {
        let written = write(&Writes(r#"{"summary":"  Filled name and email on Acme's form; next: the résumé.  "}"#), None, &[], &[], &[turn(1)]).unwrap();
        assert_eq!(written.text, "Filled name and email on Acme's form; next: the résumé.");
        let call = written.call();
        assert_eq!(call.kind, CALL_KIND);
        assert_eq!(call.usage.input_tokens, 900);
        assert_eq!(call.messages.len(), 2);
        assert!(call.messages[1].text.contains("=== Step 1 ==="));
        let long = write(&Writes(&*Box::leak(format!(r#"{{"summary":"{}"}}"#, "z".repeat(MAX_CHARS + 1)).into_boxed_str())), None, &[], &[], &[turn(1)]).unwrap();
        assert_eq!(long.text.chars().count(), MAX_CHARS);
    }

    #[test]
    fn a_reply_that_is_not_a_summary_is_an_error() {
        assert!(write(&Writes(r#"{"summary":"   "}"#), None, &[], &[], &[turn(1)]).is_err());
        assert!(write(&Writes("I could not."), None, &[], &[], &[turn(1)]).is_err());
    }
}
