//! The traits the harness is written against: the driving model, the decision model, and the
//! browser. Each is replaceable; nothing in the core knows a provider or a browser by name.
//!
//! The traits are synchronous. A call blocks the thread that makes it, and work that must not
//! wait (a review of the last batch while the next one runs) goes on its own thread. This keeps
//! the port of Sid's design one to one: a goroutine becomes a thread, a channel a channel.

pub use crate::tools::ToolPort;

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::action::Action;
use crate::observe::{ActionResult, Observation};

/// The model that drives the run: it sees the screen and plans what to do. The only model that
/// ever plans or recovers.
pub trait Model {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error>;
    /// `complete`, handing `on_text` the answer as far as it has come, each time it grows. A
    /// model that cannot stream hands it nothing, and the answer comes whole. A call that is
    /// tried again after a failure starts over: the text then handed may be shorter than the
    /// last.
    fn complete_streaming(&self, request: ModelRequest, on_text: &mut dyn FnMut(&str)) -> Result<ModelResponse, Error> {
        let _ = on_text;
        self.complete(request)
    }
    /// The model's id, for the trace.
    fn name(&self) -> &str;
}

/// A boxed model is the model it holds: the platform's clients come boxed (`conduct::options::Clients`).
impl<M: Model + ?Sized> Model for Box<M> {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        (**self).complete(request)
    }
    fn complete_streaming(&self, request: ModelRequest, on_text: &mut dyn FnMut(&str)) -> Result<ModelResponse, Error> {
        (**self).complete_streaming(request, on_text)
    }
    fn name(&self) -> &str {
        (**self).name()
    }
}

/// And so is a shared one: the run's driving model, asked in words when the decision model cannot be (`Agent::decide_surely`).
impl<M: Model + ?Sized> Model for std::sync::Arc<M> {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        (**self).complete(request)
    }
    fn complete_streaming(&self, request: ModelRequest, on_text: &mut dyn FnMut(&str)) -> Result<ModelResponse, Error> {
        (**self).complete_streaming(request, on_text)
    }
    fn name(&self) -> &str {
        (**self).name()
    }
}

/// The model that answers typed questions about a state (a screenshot, or text) with
/// probabilities, and writes no prose. Cheap and quick; it never plans, only says yes or no,
/// or which.
pub trait Decider {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error>;
    /// The model's id, for the trace.
    fn name(&self) -> &str;
}

/// A web search: the public pages that answer a query, ranked, each with text the search
/// extracted from it. The run sends it the person's request and nothing else, never a page's
/// text, and only when the request is about the public web (`route.rs`).
pub trait Search {
    fn search(&self, query: &str) -> Result<Found, Error>;
    /// The search's name, for the trace.
    fn name(&self) -> &str;
}

/// What a search found, and what it cost.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub hits: Vec<Hit>,
    /// In dollars.
    pub cost: f64,
    pub latency: Duration,
}

/// One page a search found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub title: String,
    pub url: String,
    /// Text the search extracted from the page, as it has it (not the page as it is now).
    pub text: String,
    /// When the page was published or last updated, as the search reports it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
}

/// The eyes and hands: takes a look at the page and carries actions out.
pub trait Browser {
    /// The next look at the page. With `survey`, the whole page as screens from top to bottom.
    fn observe(&mut self, survey: bool) -> Result<Observation, Error>;
    /// Carries the actions out in order and says what became of each.
    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error>;
}

/// One message of the conversation sent to the driving model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub role: Role,
    pub text: String,
    /// Data URLs of the images shown with the text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    /// Marks the end of a part of the prompt the next request repeats word for word (the system
    /// prompt, the history so far). A provider that caches only where it is told to is told
    /// here; one that caches every repeated prefix on its own ignores it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cache: bool,
    /// How many bytes at the start of the text the next request repeats word for word, when that is not all of it: of the look of a
    /// step the history keeps the beginning. A provider told where to cache is told there. 0 when nothing is known of it.
    #[serde(default, skip_serializing_if = "none")]
    pub kept: usize,
}

fn none(bytes: &usize) -> bool {
    *bytes == 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    System,
    #[default]
    User,
    Assistant,
}

/// What is asked of the driving model: the conversation, and the JSON schema its reply must fit.
#[derive(Clone, Debug, Default)]
pub struct ModelRequest {
    pub messages: Vec<Message>,
    pub schema_name: String,
    pub schema: serde_json::Value,
}

/// What the driving model answered, and what it cost.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelResponse {
    pub content: String,
    /// The model that answered, as the provider names it.
    pub model: String,
    /// Who ran the model for the answer, where one service stands before many who do (OpenRouter's `provider`): the prices, what is read
    /// back from a cache and what is counted differ between them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub provider: String,
    /// Why the model stopped (`stop`, `length`, ...), as the provider names it.
    pub finish_reason: String,
    pub usage: Usage,
    /// How long the call took, retries included, and how many requests it sent.
    pub latency: Duration,
    pub attempts: u32,
    /// The pages a model that searches the web cited for its answer, as the provider lists
    /// them (OpenRouter's `url_citation` annotations): their address, title, and the text the
    /// provider gives with them, when it gives any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub citations: Vec<Hit>,
}

/// Tokens and money one call cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Input tokens the provider served from its cache.
    #[serde(default)]
    pub cached_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    /// In dollars.
    pub cost: f64,
}

impl Usage {
    pub fn add(&mut self, other: Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cached_tokens += other.cached_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
        self.cost += other.cost;
    }
}

/// Questions asked of the decision model about one state.
#[derive(Clone, Debug, Default)]
pub struct Decision {
    /// The state the questions are about: text, screenshots, or both, in order.
    pub state: Vec<Part>,
    /// The questions, by the key each answer comes back under.
    pub questions: BTreeMap<String, Question>,
    /// Which rule of the harness is asking (`checkpoint`, `label`, `supports`, ...), for the run's log of
    /// questions (`ask.rs`). Not sent to the model.
    pub rule: &'static str,
}

/// One part of a state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Text(String),
    /// A data URL.
    Image(String),
}

/// One typed question about the state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub kind: QuestionKind,
    /// What to decide, in words.
    pub instructions: String,
    /// For a choice: the options by key, each described in words. Empty for yes/no.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

impl Question {
    /// A question answered as the probability of yes.
    pub fn yes_no(instructions: impl Into<String>) -> Self {
        Question { kind: QuestionKind::YesNo, instructions: instructions.into(), options: BTreeMap::new() }
    }

    /// A question answered by picking one option, with a probability for each.
    pub fn choice(instructions: impl Into<String>, options: BTreeMap<String, String>) -> Self {
        Question { kind: QuestionKind::Choice, instructions: instructions.into(), options }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    #[default]
    YesNo,
    Choice,
}

/// The decision model's answers, by question key, and what they cost.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdicts {
    pub model: String,
    pub answers: BTreeMap<String, Answer>,
    pub usage: Usage,
    pub latency: Duration,
    /// How many requests it took (a failed one tried again counts), when the client says.
    #[serde(default)]
    pub attempts: u32,
}

impl Verdicts {
    /// The probability of yes for a yes/no question, when it was answered.
    pub fn yes(&self, key: &str) -> Option<f64> {
        self.answers.get(key).and_then(|a| a.probability)
    }

    /// The option picked for a choice question, when it was answered.
    pub fn choice(&self, key: &str) -> Option<&str> {
        self.answers.get(key).and_then(|a| a.choice.as_deref())
    }
}

/// One answer. A yes/no question fills `probability`; a choice fills `choice` and
/// `probabilities`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    /// The probability of yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probability: Option<f64>,
    /// The option picked, by key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<String>,
    /// The probability of each option, by key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub probabilities: BTreeMap<String, f64>,
}

impl Answer {
    /// How likely an option of a choice is. A provider that gives no probabilities is taken at its pick.
    pub(crate) fn likely(&self, option: &str) -> Option<f64> {
        if self.probabilities.is_empty() {
            return (self.choice.as_deref() == Some(option)).then_some(1.0);
        }
        self.probabilities.get(option).copied()
    }
}

/// Why a call to a model or a browser failed. The kind says whether trying again can help.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The request did not get through or the answer did not come back: a retry may help.
    Transport,
    /// The provider asked to slow down: a retry after a wait may help.
    RateLimited,
    /// The provider failed on its side: a retry may help.
    Server,
    /// The prompt is too long for the model: only a shorter prompt helps.
    ContextWindow,
    /// The request was wrong: a retry with the same request cannot help.
    BadRequest,
    /// The browser could not do what was asked.
    Browser,
    Other,
}

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Error { kind, message: message.into() }
    }

    /// Whether the same request may succeed if sent again.
    pub fn is_retryable(&self) -> bool {
        matches!(self.kind, ErrorKind::Transport | ErrorKind::RateLimited | ErrorKind::Server)
    }

    /// Whether a provider's refusal says the prompt is too long for the model, in the words the providers use (Anthropic's "prompt is too
    /// long", OpenAI's and OpenRouter's "maximum context length" and `context_length_exceeded`, Gemini's "exceeds the maximum number of
    /// tokens", the context window of Claude Code and Codex). A client that reads one of them gives the error the kind `ContextWindow`,
    /// which is what lets a run shorten its prompt (`run::model_step`); without it a refusal for length was a failed request.
    pub fn says_prompt_too_long(message: &str) -> bool {
        let message = message.to_ascii_lowercase();
        ["prompt is too long", "input is too long", "context length", "context_length", "context window", "too many tokens", "maximum number of tokens", "request_too_large", "request too large", "exceeds the maximum allowed number of bytes"]
            .iter()
            .any(|words| message.contains(words))
    }

    /// Whether the call failed for want of an answer in the time it was given (a request that timed out here or at the
    /// provider, a pair of requests of which neither answered), not for a connection that could not be made or was dropped. The words are
    /// those the clients of this crate write, and are read here, beside them, so that no caller reads them for itself.
    pub fn timed_out(&self) -> bool {
        if self.kind != ErrorKind::Transport {
            return false;
        }
        let message = self.message.to_ascii_lowercase();
        ["timeout", "timed out", "no answer", "neither request answered", "failed (408)"].iter().any(|words| message.contains(words))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_for_the_length_of_the_prompt_is_read_in_the_providers_words() {
        for said in [
            "invalid_request_error: prompt is too long: 215000 tokens > 200000 maximum",
            "Prompt is too long",
            "This model's maximum context length is 128000 tokens. However, your messages resulted in 150000 tokens.",
            "context_length_exceeded",
            "The input token count (1100000) exceeds the maximum number of tokens allowed (1048576).",
            "Your input exceeds the context window of this model.",
            "Request exceeds the maximum allowed number of bytes.",
        ] {
            assert!(Error::says_prompt_too_long(said), "{said}");
        }
        for said in ["Invalid API key", "rate limit reached for requests", "Your credit balance is too low", "model not found"] {
            assert!(!Error::says_prompt_too_long(said), "{said}");
        }
    }

    #[test]
    fn an_error_says_whether_no_answer_came_in_time() {
        // What the clients of this crate write when a request is given up at its limit.
        for said in [
            "read model response: timeout: global",
            "call model: timeout: connect",
            "call model: the request ended with no answer",
            "call model: neither request answered",
            "model request failed (408): Upstream gave up",
        ] {
            assert!(Error::new(ErrorKind::Transport, said).timed_out(), "{said}");
        }
        // A connection that could not be made or was dropped did get an answer, of a kind.
        assert!(!Error::new(ErrorKind::Transport, "call model: connection reset by peer").timed_out());
        // Only a failure of the transport is a time out: a provider's own words are not read for it.
        assert!(!Error::new(ErrorKind::BadRequest, "the provider says the request timed out upstream").timed_out());
        assert!(!Error::new(ErrorKind::Server, "gateway timeout").timed_out());
    }
}
