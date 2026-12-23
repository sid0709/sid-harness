//! A driving-model client for OpenRouter's OpenAI-compatible chat API: it carries screenshots
//! and asks for a JSON object of a given schema.
//!
//! The request body and the response reading are pure functions, tested without a network. The
//! HTTP itself is a [`Transport`] the client is given, so a test uses a stub and production uses
//! [`UreqTransport`]; transport failures retry with backoff through [`crate::recover`].

mod codec;
mod transport;
pub use codec::{build_body, build_openai_body, parse_response, settles_by_itself};
use codec::{citations, read_usage, error_status, status_error};
pub use transport::UreqTransport;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::meter::Meter;
use crate::ports::{Error, ErrorKind, Model, ModelRequest, ModelResponse, Role, Usage};
use crate::recover;

/// How long one HTTP attempt may take: a screenshot in, a few hundred tokens out.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a call waits for its answer before the same request is sent again beside it, and the
/// first good answer of the two is taken. Of 864 driving calls of 2026-10-29, half answered in 5 s,
/// 95 in a hundred within 10 s and 98 within 18 s; ten waited out the 120 s limit once or twice
/// (125 s to 260 s in all) before an attempt answered in seconds.
pub const HEDGE_AFTER: Duration = Duration::from_secs(20);
/// The most characters of a provider error kept for the message.
const MAX_ERROR_TEXT: usize = 600;
/// The effort asked for in place of `none` once the provider has said the model always reasons (`reasoning_required`):
/// the least it takes, for the quickest answer.
const LOWEST_REQUIRED_EFFORT: &str = "low";

/// One HTTP POST, so the network is swappable. Returns the status, the body, and the server's
/// `Retry-After` header when it sent one. A failure to reach the server at all is a transport
/// error.
pub trait Transport {
    fn post(&self, url: &str, bearer: &str, body: &[u8]) -> Result<HttpResponse, Error>;

    /// A POST whose answer is read line by line as it arrives (server-sent events). A success
    /// hands each line to `on_line` and returns an empty body; any other status returns its
    /// body, as `post` does. A transport that cannot stream hands the lines of the whole answer
    /// at the end.
    fn post_stream(&self, url: &str, bearer: &str, body: &[u8], on_line: &mut dyn FnMut(&str)) -> Result<HttpResponse, Error> {
        let http = self.post(url, bearer, body)?;
        if !(200..300).contains(&http.status) {
            return Ok(http);
        }
        http.body.lines().for_each(&mut *on_line);
        Ok(HttpResponse { body: String::new(), ..http })
    }
}

/// What a transport got back.
#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
    pub retry_after: Option<String>,
}

/// The OpenRouter client. It speaks the chat completions shape, so with `for_openai` the same client
/// talks to OpenAI's own API.
pub struct OpenRouter {
    api_key: String,
    model: String,
    base_url: String,
    /// The reasoning effort sent to the provider (`none`, `low`, `medium`, `high`); empty sends
    /// none.
    reasoning: String,
    /// Set for OpenAI's own API, which takes none of OpenRouter's extras (see `build_openai_body`).
    openai: bool,
    /// Shared with the thread each request is sent from (`post_hedged`).
    transport: Arc<dyn Transport + Send + Sync>,
    /// How long a whole answer is waited for before the request is sent again beside it; none
    /// never sends it twice.
    hedge_after: Option<Duration>,
    /// Set once the provider refused `none` because the model reasons whatever it is asked ("Reasoning is mandatory
    /// for this endpoint and cannot be disabled", which failed every run at its first call): the client's later calls
    /// ask for the lowest effort instead (`effort`).
    reasons_always: AtomicBool,
    /// What the run that made the client counts its calls' cost on; none counts nothing.
    meter: Option<Meter>,
    /// The name the client's calls go under: its own, or the run's (`in_session_of`). None for an endpoint that is not
    /// OpenRouter's own, which may refuse a field it does not know.
    session: Option<Session>,
}

/// The name calls go under at OpenRouter, which sends the calls of one name to one provider, whose cache holds what the
/// call before sent. Without a name the calls are told apart by their first messages, which change with the second step
/// of a run and with every fold of its history, and go to any provider again.
///
/// The clients of one run share a name, and so do those of the helpers it gives parts of its task to: their prompts
/// begin with the same words, which the provider that has them reads back for each.
#[derive(Clone, PartialEq, Eq)]
pub struct Session(String);

impl Session {
    /// A name of random bytes, which says nothing of the person or of what they asked. None when the system has no
    /// random bytes to give.
    pub fn new() -> Option<Session> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).ok()?;
        Some(Session(bytes.iter().map(|byte| format!("{byte:02x}")).collect()))
    }
}

impl OpenRouter {
    /// A client for `model` on `base_url`, using `transport` for the network.
    pub fn new(api_key: impl Into<String>, model: impl Into<String>, base_url: impl Into<String>, reasoning: impl Into<String>, transport: Box<dyn Transport + Send + Sync>) -> Self {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        OpenRouter {
            api_key: api_key.into().trim().to_string(),
            model: model.into(),
            session: is_openrouter(&base_url).then(Session::new).flatten(),
            base_url,
            reasoning: reasoning.into().trim().to_string(),
            openai: false,
            transport: Arc::from(transport),
            hedge_after: Some(HEDGE_AFTER),
            reasons_always: AtomicBool::new(false),
            meter: None,
        }
    }

    /// The same client, each answer's cost added to `meter` (`crate::meter`).
    pub fn metered(mut self, meter: Meter) -> Self {
        self.meter = Some(meter);
        self
    }

    /// An answer's cost, counted on the meter when the client has one.
    fn counted(&self, answered: Result<ModelResponse, Error>) -> Result<ModelResponse, Error> {
        if let (Some(meter), Ok(response)) = (&self.meter, &answered) {
            meter.add(response.usage);
        }
        answered
    }

    /// The same client for OpenAI's own chat API (`https://api.openai.com/v1`, an OpenAI key).
    pub fn for_openai(mut self) -> Self {
        self.openai = true;
        self.session = None;
        self
    }

    /// The same client, its calls under the name of the run it works for. One of another endpoint goes on without a name.
    pub fn in_session_of(mut self, run: &Session) -> Self {
        if self.session.is_some() {
            self.session = Some(run.clone());
        }
        self
    }

    /// The same client with another wait before a request is sent again beside itself (`HEDGE_AFTER`), or none.
    pub fn with_hedge(mut self, after: Option<Duration>) -> Self {
        self.hedge_after = after;
        self
    }

    /// One POST, sent again beside itself when no answer has come within the hedge: the first good answer of the two
    /// is taken, and the other request is let go (its thread ends with its own time limit, unread). An answer that
    /// comes before the hedge, good or not, is the answer, as it was; when both requests fail, the last failure is.
    /// The second request sends `free`, the same body without the session: the provider that has not answered is not
    /// the one to ask again.
    fn post_hedged(&self, url: &str, bearer: &str, body: Vec<u8>, free: impl FnOnce() -> Result<Vec<u8>, Error>) -> Result<HttpResponse, Error> {
        let Some(after) = self.hedge_after else { return self.transport.post(url, bearer, &body) };
        let (sent, got) = mpsc::channel::<Result<HttpResponse, Error>>();
        let send = |sent: mpsc::Sender<Result<HttpResponse, Error>>, body: Vec<u8>| {
            let transport = Arc::clone(&self.transport);
            let (url, bearer) = (url.to_string(), bearer.to_string());
            std::thread::spawn(move || {
                let _ = sent.send(transport.post(&url, &bearer, &body));
            });
        };
        send(sent.clone(), body);
        match got.recv_timeout(after) {
            Ok(answer) => return answer,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::new(ErrorKind::Transport, "call model: the request ended with no answer")),
        }
        // The last sender goes with the second request: the channel closes once both have answered.
        send(sent, free()?);
        let mut last = None;
        for answer in got.iter() {
            if matches!(&answer, Ok(http) if (200..300).contains(&http.status)) {
                return answer;
            }
            last = Some(answer);
        }
        last.unwrap_or_else(|| Err(Error::new(ErrorKind::Transport, "call model: neither request answered")))
    }

    /// The provider request body for one call, at the reasoning effort given.
    fn body(&self, request: &ModelRequest, effort: &str) -> Value {
        if self.openai {
            build_openai_body(&self.model, effort, request)
        } else {
            build_body(&self.model, effort, request)
        }
    }

    /// `body` as it is sent, under the client's session.
    fn in_session(&self, mut body: Value) -> Result<Vec<u8>, Error> {
        if let Some(Session(name)) = &self.session {
            body["session_id"] = json!(name);
        }
        encoded(&body)
    }

    /// The reasoning effort to ask for: the one the client was made with, or the lowest one when the model has
    /// refused to reason less (`reasons_always`).
    fn effort(&self) -> &str {
        if self.reasoning == "none" && self.reasons_always.load(Ordering::Relaxed) { LOWEST_REQUIRED_EFFORT } else { &self.reasoning }
    }

    /// Whether a call that asked for no reasoning was refused because the model always reasons. The client asks for the
    /// lowest effort from then on, and the call is made again once with it.
    fn refused_none(&self, effort: &str, error: &Error) -> bool {
        if effort != "none" || error.kind != ErrorKind::BadRequest || !reasoning_required(&error.message) {
            return false;
        }
        self.reasons_always.store(true, Ordering::Relaxed);
        true
    }

    fn call(&self, request: &ModelRequest, effort: &str) -> Result<ModelResponse, Error> {
        let body = self.in_session(self.body(request, effort))?;
        let url = format!("{}/chat/completions", self.base_url);
        let bearer = format!("Bearer {}", self.api_key);
        let started = Instant::now();
        let mut attempts = 0u32;
        // An attempt that waited `SLOW_ATTEMPT` for nothing is not sent again as it was (`recover::SLOW_ATTEMPT`).
        let got = recover::with_retries_unless_slow(
            recover::SLOW_ATTEMPT,
            || {
                attempts += 1;
                let http = self.post_hedged(&url, &bearer, body.clone(), || encoded(&self.body(request, effort)))?;
                // Carry the server's Retry-After onto a rate-limit error for the backoff.
                parse_response(http.status, &http.body).map_err(|e| with_retry_after(e, http.retry_after.as_deref()))
            },
            |_| None,
            |delay| std::thread::sleep(delay),
        )?;
        Ok(ModelResponse { latency: started.elapsed(), attempts, ..got })
    }

    fn call_streaming(&self, request: &ModelRequest, effort: &str, on_text: &mut dyn FnMut(&str)) -> Result<ModelResponse, Error> {
        let mut body = self.body(request, effort);
        body["stream"] = json!(true);
        if self.openai {
            // OpenAI sends the usage in a last chunk only when asked.
            body["stream_options"] = json!({"include_usage": true});
        }
        let body = self.in_session(body)?;
        let url = format!("{}/chat/completions", self.base_url);
        let bearer = format!("Bearer {}", self.api_key);
        let started = Instant::now();
        let mut attempts = 0u32;
        let got = recover::with_retries_unless_slow(
            recover::SLOW_ATTEMPT,
            || {
                attempts += 1;
                let mut streamed = Streamed::default();
                let http = self.transport.post_stream(&url, &bearer, &body, &mut |line| {
                    if streamed.feed(line) {
                        on_text(&streamed.content);
                    }
                })?;
                if !(200..300).contains(&http.status) {
                    return Err(with_retry_after(status_error(http.status, &error_text(&http.body)), http.retry_after.as_deref()));
                }
                streamed.finish()
            },
            |_| None,
            |delay| std::thread::sleep(delay),
        )?;
        Ok(ModelResponse { latency: started.elapsed(), attempts, ..got })
    }
}

impl Model for OpenRouter {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        if self.api_key.is_empty() {
            return Err(Error::new(ErrorKind::BadRequest, "no OpenRouter API key"));
        }
        let effort = self.effort();
        self.counted(match self.call(&request, effort) {
            Err(error) if self.refused_none(effort, &error) => self.call(&request, LOWEST_REQUIRED_EFFORT),
            answered => answered,
        })
    }

    fn complete_streaming(&self, request: ModelRequest, on_text: &mut dyn FnMut(&str)) -> Result<ModelResponse, Error> {
        if self.api_key.is_empty() {
            return Err(Error::new(ErrorKind::BadRequest, "no OpenRouter API key"));
        }
        let effort = self.effort();
        self.counted(match self.call_streaming(&request, effort, on_text) {
            Err(error) if self.refused_none(effort, &error) => self.call_streaming(&request, LOWEST_REQUIRED_EFFORT, on_text),
            answered => answered,
        })
    }

    fn name(&self) -> &str {
        &self.model
    }
}

fn encoded(body: &Value) -> Result<Vec<u8>, Error> {
    serde_json::to_vec(body).map_err(|e| Error::new(ErrorKind::BadRequest, format!("encode model request: {e}")))
}

/// Whether an endpoint is OpenRouter's own.
fn is_openrouter(base_url: &str) -> bool {
    let host = url::Url::parse(base_url).ok().and_then(|url| url.host_str().map(str::to_owned));
    host.is_some_and(|host| host == "openrouter.ai" || host.ends_with(".openrouter.ai"))
}

/// Whether a provider's refusal says the model reasons whatever it is asked: OpenRouter's "Reasoning is mandatory for
/// this endpoint and cannot be disabled", OpenAI's "'reasoning_effort' does not support 'none' with this model". A
/// model that takes no reasoning setting at all says something else, and is not asked for more.
fn reasoning_required(message: &str) -> bool {
    let message = message.to_lowercase();
    message.contains("reasoning") && (message.contains("mandatory") || message.contains("cannot be disabled") || message.contains("does not support 'none'"))
}

/// An error with the server's `Retry-After` added to a rate limit's message, for the backoff.
fn with_retry_after(mut error: Error, retry_after: Option<&str>) -> Error {
    if error.kind == ErrorKind::RateLimited && let Some(after) = retry_after {
        error.message = format!("{}; retry-after {after}", error.message);
    }
    error
}

/// The message of a provider's error body, empty when it has none.
fn error_text(payload: &str) -> String {
    let decoded: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
    error_reason(decoded.get("error"))
}

/// The words of an error object. When the provider behind OpenRouter refused the request, OpenRouter's own
/// message is a bare "Provider returned error" and the provider's reason is in `metadata.raw` (the provider's
/// error body, as text), with its name in `metadata.provider_name`: the reason is added, or a 400 from Anthropic
/// says nothing of what it did not take.
fn error_reason(error: Option<&Value>) -> String {
    let Some(error) = error else { return String::new() };
    let message = error.get("message").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let metadata = error.get("metadata");
    let raw = match metadata.and_then(|m| m.get("raw")) {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.clone())),
        Some(other) => other.clone(),
        None => Value::Null,
    };
    // Anthropic's {"type":"error","error":{"message":…}}, OpenAI's and Google's {"error":{"message":…}}, or plain text.
    let reason = raw
        .get("error")
        .and_then(|e| e.get("message").or(Some(e)))
        .or_else(|| raw.get("message"))
        .unwrap_or(&raw)
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if reason.is_empty() || message.contains(&reason) {
        return message;
    }
    let provider = metadata.and_then(|m| m.get("provider_name")).and_then(Value::as_str).unwrap_or("provider");
    if message.is_empty() { format!("{provider}: {reason}") } else { format!("{message} ({provider}: {reason})") }
}

/// What a streamed answer (server-sent events of chat-completion chunks) has brought so far.
#[derive(Default)]
struct Streamed {
    content: String,
    model: String,
    provider: String,
    finish_reason: String,
    annotations: Vec<Value>,
    /// The chunk that carried the usage, in the shape `read_usage` reads.
    usage: Value,
    error: Option<Value>,
}

impl Streamed {
    /// Takes one line of the stream. Whether the content grew.
    fn feed(&mut self, line: &str) -> bool {
        let Some(data) = line.trim().strip_prefix("data:") else { return false };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            return false;
        }
        let Ok(chunk) = serde_json::from_str::<Value>(data) else { return false };
        if chunk.get("error").is_some() {
            self.error = Some(chunk);
            return false;
        }
        if let Some(model) = chunk.get("model").and_then(Value::as_str) {
            self.model = model.to_string();
        }
        if let Some(provider) = chunk.get("provider").and_then(Value::as_str) {
            self.provider = provider.to_string();
        }
        if chunk.get("usage").is_some_and(|usage| !usage.is_null()) {
            self.usage = chunk.clone();
        }
        let choice = chunk.get("choices").and_then(|c| c.get(0));
        if let Some(reason) = choice.and_then(|c| c.get("finish_reason")).and_then(Value::as_str) {
            self.finish_reason = reason.to_string();
        }
        let delta = choice.and_then(|c| c.get("delta"));
        if let Some(annotations) = delta.and_then(|d| d.get("annotations")).and_then(Value::as_array) {
            self.annotations.extend(annotations.iter().cloned());
        }
        match delta.and_then(|d| d.get("content")).and_then(Value::as_str) {
            Some(text) if !text.is_empty() => {
                self.content.push_str(text);
                true
            }
            _ => false,
        }
    }

    /// The answer, once the stream has ended: an error the stream carried, or the content.
    fn finish(self) -> Result<ModelResponse, Error> {
        if let Some(error) = self.error {
            let message = error_reason(error.get("error"));
            let status = error.get("error").and_then(|e| e.get("code")).and_then(error_status).unwrap_or(502);
            return Err(status_error(status, &message));
        }
        if self.content.is_empty() && self.finish_reason.is_empty() {
            return Err(Error::new(ErrorKind::Server, "the model returned no choices"));
        }
        Ok(ModelResponse {
            citations: citations(Some(&json!({"annotations": self.annotations}))),
            usage: read_usage(&self.usage),
            content: self.content,
            model: self.model,
            provider: self.provider,
            finish_reason: self.finish_reason,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests;
