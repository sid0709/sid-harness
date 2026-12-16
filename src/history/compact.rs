//! The compaction of a thread: a model writes the handoff summary of the turns a long conversation
//! can no longer tell word for word, so that what the person decided, what they said of themselves
//! and which messages were read (their ids) are not lost when the oldest turns go.
//!
//! Codex does the same when a session nears its context window (`core/src/compact.rs`: a prompt
//! that asks for a handoff to another model, the person's recent messages kept, the summary put in
//! their place). The prompt is adapted from Codex's (`THIRD_PARTY.md`), as the run history's
//! (`summary.rs`) is, and asks for what a conversation needs: the person's requests and
//! corrections, what they told the agent, the ids of what was read, and what is still open.
//!
//! What to summarize, and where the turns that stay begin, is the thread's to say
//! (`Thread::compaction`); this writes the summary. The summary is appended to the thread as an item
//! (`runner/src/threads.rs`); no line is rewritten.

use std::time::Duration;

use crate::model::{clip_text, parse_json};
use crate::ports::{Error, ErrorKind, Message, Model, ModelRequest, Role, Usage};
use crate::summary;
use crate::thread::{Plan, SUMMARY_CHARS};

/// What the summary is asked for.
pub const PROMPT: &str = include_str!("prompts/thread-summary.md");
/// The name its reply schema is sent under.
pub const SCHEMA_NAME: &str = "thread_summary";

/// A summary a model wrote, and what writing it cost.
#[derive(Clone, Debug)]
pub struct Written {
    pub text: String,
    pub usage: Usage,
    pub latency: Duration,
    pub model: String,
}

/// What the model is shown: the summary written before, and the turns to stand for.
pub fn material(plan: &Plan) -> String {
    let prior = plan.prior.as_deref().map(str::trim).filter(|text| !text.is_empty()).unwrap_or("(none yet)");
    format!("The summary written the last time this conversation was compacted:\n{prior}\n\nThe turns to stand for now, oldest first:\n{}", plan.material.trim_end())
}

/// Has a model write the summary of what `plan` says to stand for.
pub fn write(model: &dyn Model, plan: &Plan) -> Result<Written, Error> {
    let messages = vec![
        Message { role: Role::System, text: PROMPT.to_string(), cache: true, ..Default::default() },
        Message { role: Role::User, text: material(plan), ..Default::default() },
    ];
    let response = model.complete(ModelRequest { messages, schema_name: SCHEMA_NAME.to_string(), schema: summary::schema() })?;
    #[derive(serde::Deserialize)]
    struct Reply {
        summary: String,
    }
    let reply: Reply = parse_json(&response.content).map_err(|why| Error::new(ErrorKind::Server, format!("the summary could not be read: {why}")))?;
    let text = clip_text(reply.summary.trim(), SUMMARY_CHARS);
    if text.is_empty() {
        return Err(Error::new(ErrorKind::Server, "the model wrote an empty summary"));
    }
    Ok(Written { text, usage: response.usage, latency: response.latency, model: response.model })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ModelResponse;
    use std::sync::Mutex;

    /// Answers as scripted and keeps what it was asked.
    struct Writes(&'static str, Mutex<Vec<ModelRequest>>);

    impl Model for Writes {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            self.1.lock().unwrap().push(request);
            Ok(ModelResponse { content: self.0.to_string(), model: "writer".into(), usage: Usage { input_tokens: 900, output_tokens: 80, ..Default::default() }, ..Default::default() })
        }
        fn name(&self) -> &str {
            "writes"
        }
    }

    fn plan(prior: Option<&str>) -> Plan {
        Plan { prior: prior.map(str::to_string), material: "Person: read my mail\nUsed gmail.read: message 19a1\n  - 19a1 says: Hi Jane.\nAgent (apps): From Roberto.\n".into(), keep_from: "2026-10-26T10:00:00.000Z".into(), covered: 8 }
    }

    #[test]
    fn the_model_is_shown_the_prompt_the_last_summary_and_the_turns_and_asked_for_a_json_summary() {
        let model = Writes(r#"{"summary":"  The person is job hunting. Roberto of Atoms (19a1) asked for a phone screen.  "}"#, Mutex::default());
        let written = write(&model, &plan(Some("Earlier: they applied to Atoms."))).unwrap();
        assert_eq!(written.text, "The person is job hunting. Roberto of Atoms (19a1) asked for a phone screen.");
        assert_eq!((written.usage.input_tokens, written.model.as_str()), (900, "writer"));
        let asked = model.1.lock().unwrap();
        assert_eq!(asked[0].schema_name, SCHEMA_NAME);
        assert!(asked[0].messages[0].text.contains("CONTEXT CHECKPOINT COMPACTION") && asked[0].messages[0].text.contains("the id, exactly as it was given"));
        let shown = &asked[0].messages[1].text;
        assert!(shown.starts_with("The summary written the last time this conversation was compacted:\nEarlier: they applied to Atoms."), "{shown}");
        assert!(shown.ends_with("Agent (apps): From Roberto."), "{shown}");
        assert!(shown.contains("19a1 says: Hi Jane."), "what a message said is in the material");
    }

    #[test]
    fn the_first_summary_has_none_before_it() {
        assert!(material(&plan(None)).contains("compacted:\n(none yet)\n\nThe turns"));
        assert!(material(&plan(Some("   "))).contains("(none yet)"));
    }

    #[test]
    fn a_summary_longer_than_a_summary_may_be_is_cut_and_a_reply_that_is_not_one_is_an_error() {
        let long = Writes(&*Box::leak(format!(r#"{{"summary":"{}"}}"#, "z".repeat(SUMMARY_CHARS + 1)).into_boxed_str()), Mutex::default());
        assert_eq!(write(&long, &plan(None)).unwrap().text.chars().count(), SUMMARY_CHARS);
        assert!(write(&Writes(r#"{"summary":"   "}"#, Mutex::default()), &plan(None)).is_err());
        assert!(write(&Writes("I could not.", Mutex::default()), &plan(None)).is_err());
    }
}
