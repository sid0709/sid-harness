//! A driving-model client for OpenRouter's OpenAI-compatible chat API: it carries screenshots
//! and asks for a JSON object of a given schema.
//!
//! The request body and the response reading are pure functions, tested without a network. The
//! HTTP itself is a [`Transport`] the client is given, so a test uses a stub and production uses
//! [`UreqTransport`]; transport failures retry with backoff through [`crate::recover`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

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
}

impl OpenRouter {
    /// A client for `model` on `base_url`, using `transport` for the network.
    pub fn new(api_key: impl Into<String>, model: impl Into<String>, base_url: impl Into<String>, reasoning: impl Into<String>, transport: Box<dyn Transport + Send + Sync>) -> Self {
        OpenRouter {
            api_key: api_key.into().trim().to_string(),
            model: model.into(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            reasoning: reasoning.into().trim().to_string(),
            openai: false,
            transport: Arc::from(transport),
            hedge_after: Some(HEDGE_AFTER),
            reasons_always: AtomicBool::new(false),
        }
    }

    /// The same client for OpenAI's own chat API (`https://api.openai.com/v1`, an OpenAI key).
    pub fn for_openai(mut self) -> Self {
        self.openai = true;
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
    fn post_hedged(&self, url: &str, bearer: &str, body: &[u8]) -> Result<HttpResponse, Error> {
        let Some(after) = self.hedge_after else { return self.transport.post(url, bearer, body) };
        let (sent, got) = mpsc::channel::<Result<HttpResponse, Error>>();
        let send = |sent: mpsc::Sender<Result<HttpResponse, Error>>| {
            let transport = Arc::clone(&self.transport);
            let (url, bearer, body) = (url.to_string(), bearer.to_string(), body.to_vec());
            std::thread::spawn(move || {
                let _ = sent.send(transport.post(&url, &bearer, &body));
            });
        };
        send(sent.clone());
        match got.recv_timeout(after) {
            Ok(answer) => return answer,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::new(ErrorKind::Transport, "call model: the request ended with no answer")),
        }
        // The last sender goes with the second request: the channel closes once both have answered.
        send(sent);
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
        let body = serde_json::to_vec(&self.body(request, effort)).map_err(|e| Error::new(ErrorKind::BadRequest, format!("encode model request: {e}")))?;
        let url = format!("{}/chat/completions", self.base_url);
        let bearer = format!("Bearer {}", self.api_key);
        let started = Instant::now();
        let mut attempts = 0u32;
        let got = recover::with_retries(
            || {
                attempts += 1;
                let http = self.post_hedged(&url, &bearer, &body)?;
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
        let body = serde_json::to_vec(&body).map_err(|e| Error::new(ErrorKind::BadRequest, format!("encode model request: {e}")))?;
        let url = format!("{}/chat/completions", self.base_url);
        let bearer = format!("Bearer {}", self.api_key);
        let started = Instant::now();
        let mut attempts = 0u32;
        let got = recover::with_retries(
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
        match self.call(&request, effort) {
            Err(error) if self.refused_none(effort, &error) => self.call(&request, LOWEST_REQUIRED_EFFORT),
            answered => answered,
        }
    }

    fn complete_streaming(&self, request: ModelRequest, on_text: &mut dyn FnMut(&str)) -> Result<ModelResponse, Error> {
        if self.api_key.is_empty() {
            return Err(Error::new(ErrorKind::BadRequest, "no OpenRouter API key"));
        }
        let effort = self.effort();
        match self.call_streaming(&request, effort, on_text) {
            Err(error) if self.refused_none(effort, &error) => self.call_streaming(&request, LOWEST_REQUIRED_EFFORT, on_text),
            answered => answered,
        }
    }

    fn name(&self) -> &str {
        &self.model
    }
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
            finish_reason: self.finish_reason,
            ..Default::default()
        })
    }
}

/// The marker the providers take for a prompt prefix worth caching.
const CACHE_EPHEMERAL: &str = "ephemeral";

/// The most parameters typed as a union (a list of types, or `anyOf`) a strict schema may have for Claude, whose
/// provider compiles the schema into a grammar first: "Schemas contains too many parameters with union types (46
/// parameters with type arrays or anyOf). This causes exponential compilation cost. … (limit: 16 parameters with
/// unions)", from all three hosts of Claude, at every run's first step. The step's schema has 21 to 46, one for each
/// field that may be null and one for the kinds of action.
const ANTHROPIC_MAX_UNIONS: usize = 16;

/// Whether `model`'s provider takes `schema` as a strict schema. OpenAI's takes the step's; Claude's takes one with
/// few unions only (`ANTHROPIC_MAX_UNIONS`).
fn takes_schema(model: &str, schema: &Value) -> bool {
    !model.starts_with("anthropic/") || unions(schema) <= ANTHROPIC_MAX_UNIONS
}

/// How many parameters of a schema are typed as a union: a list of types, or `anyOf`.
fn unions(schema: &Value) -> usize {
    match schema {
        Value::Object(node) => {
            let own = node.get("anyOf").is_some() || node.get("type").is_some_and(Value::is_array);
            usize::from(own) + node.values().map(unions).sum::<usize>()
        }
        Value::Array(items) => items.iter().map(unions).sum(),
        _ => 0,
    }
}

/// Builds the chat request body. A message with images, or one that ends a cached part of the
/// prompt, sends its content as parts, with the cache marker on its text. A schema the provider
/// cannot take strictly (`takes_schema`) is not sent as one: it is written at the end of the
/// system prompt, which already says each field in words and is cached with it, and the reply is
/// read as JSON in words are (`model::parse_json`, and `recover::ask`'s one repair).
pub fn build_body(model: &str, reasoning: &str, request: &ModelRequest) -> Value {
    let strict = !request.schema.is_null() && takes_schema(model, &request.schema);
    let in_words = (!request.schema.is_null() && !strict).then(|| {
        format!("Reply with only the JSON object, and nothing before or after it. It fits this JSON schema:\n{}", request.schema)
    });
    let system = request.messages.iter().position(|m| m.role == Role::System).unwrap_or(0);
    let messages: Vec<Value> = request
        .messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            let role = role_name(message.role);
            let content = match &in_words {
                Some(note) if index == system => format!("{}\n\n{note}", message.text),
                _ => message.text.clone(),
            };
            if message.images.is_empty() && !message.cache {
                return json!({"role": role, "content": content});
            }
            let mut text = json!({"type": "text", "text": content});
            if message.cache {
                text.as_object_mut().unwrap().insert("cache_control".into(), json!({"type": CACHE_EPHEMERAL}));
            }
            let mut parts = vec![text];
            for image in &message.images {
                parts.push(json!({"type": "image_url", "image_url": {"url": image}}));
            }
            json!({"role": role, "content": parts})
        })
        .collect();
    let mut out = Map::new();
    out.insert("model".into(), json!(model));
    out.insert("messages".into(), json!(messages));
    out.insert("usage".into(), json!({"include": true}));
    if strict {
        out.insert(
            "response_format".into(),
            json!({"type": "json_schema", "json_schema": {"name": request.schema_name, "strict": true, "schema": request.schema}}),
        );
    }
    if !reasoning.is_empty() {
        out.insert("reasoning".into(), json!({"effort": reasoning}));
    }
    Value::Object(out)
}

/// The body for OpenAI's own chat API: the same messages and schema, without what only OpenRouter
/// takes (the usage switch, the cache marker), the reasoning effort under OpenAI's name, and the
/// model without OpenRouter's `openai/` prefix.
pub fn build_openai_body(model: &str, reasoning: &str, request: &ModelRequest) -> Value {
    let mut body = build_body(model.strip_prefix("openai/").unwrap_or(model), reasoning, request);
    let out = body.as_object_mut().expect("the body is an object");
    out.remove("usage");
    if let Some(effort) = out.remove("reasoning").and_then(|reasoning| reasoning.get("effort").cloned()) {
        out.insert("reasoning_effort".into(), effort);
    }
    for message in out.get_mut("messages").and_then(Value::as_array_mut).into_iter().flatten() {
        for part in message.get_mut("content").and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(part) = part.as_object_mut() {
                part.remove("cache_control");
            }
        }
    }
    body
}

/// Reads the provider's answer: the content, the model, the finish reason, and the usage, or an
/// error whose kind says whether a retry can help. OpenRouter answers some failures with 200 and
/// an error object, so the body is read even on a 2xx.
pub fn parse_response(status: u16, payload: &str) -> Result<ModelResponse, Error> {
    let decoded: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
    let usage = read_usage(&decoded);
    let error_message = error_reason(decoded.get("error"));
    let error_code = decoded.get("error").and_then(|e| e.get("code"));

    if !(200..300).contains(&status) {
        return Err(status_error(status, &error_message));
    }
    if !error_message.is_empty() || error_code.is_some() {
        let code = error_code.and_then(error_status).unwrap_or(502);
        return Err(status_error(code, &error_message));
    }
    let choice = decoded.get("choices").and_then(|c| c.get(0));
    let content = match choice.and_then(|c| c.get("message")).and_then(|m| m.get("content")).and_then(Value::as_str) {
        Some(content) => content.to_string(),
        None => return Err(Error::new(ErrorKind::Server, "the model returned no choices")),
    };
    Ok(ModelResponse {
        content,
        model: decoded.get("model").and_then(Value::as_str).unwrap_or("").to_string(),
        finish_reason: choice.and_then(|c| c.get("finish_reason")).and_then(Value::as_str).unwrap_or("").to_string(),
        usage,
        citations: citations(choice.and_then(|c| c.get("message"))),
        ..Default::default()
    })
}

/// The pages a model that searched the web cited, from the message's `url_citation`
/// annotations, each address once, in order.
fn citations(message: Option<&Value>) -> Vec<crate::ports::Hit> {
    let mut out: Vec<crate::ports::Hit> = Vec::new();
    for annotation in message.and_then(|m| m.get("annotations")).and_then(Value::as_array).into_iter().flatten() {
        let cited = &annotation["url_citation"];
        let url = cited["url"].as_str().unwrap_or("").trim();
        if url.is_empty() || out.iter().any(|hit| hit.url == url) {
            continue;
        }
        out.push(crate::ports::Hit {
            title: cited["title"].as_str().unwrap_or("").trim().to_string(),
            url: url.to_string(),
            text: cited["content"].as_str().unwrap_or("").trim().to_string(),
            date: String::new(),
        });
    }
    out
}

fn read_usage(decoded: &Value) -> Usage {
    let u = decoded.get("usage");
    let num = |key: &str| u.and_then(|u| u.get(key)).and_then(Value::as_u64).unwrap_or(0);
    let details = |key: &str| u.and_then(|u| u.get("prompt_tokens_details")).and_then(|d| d.get(key)).and_then(Value::as_u64).unwrap_or(0);
    Usage {
        input_tokens: num("prompt_tokens"),
        output_tokens: num("completion_tokens"),
        cached_tokens: details("cached_tokens"),
        cache_write_tokens: details("cache_write_tokens"),
        cost: u.and_then(|u| u.get("cost")).and_then(Value::as_f64).unwrap_or(0.0),
    }
}

/// The status an error object stands for: OpenRouter puts the real status in the error `code`.
fn error_status(code: &Value) -> Option<u16> {
    let n = code.as_u64().or_else(|| code.as_str().and_then(|s| s.trim().parse().ok()))?;
    (400..=599).contains(&n).then_some(n as u16)
}

/// Whether a payment-required answer says that it will pass: the credits cover the request once the requests in flight
/// settle ("This request would exceed your available credits given your current in-flight requests. Retry after
/// in-flight requests settle, or add credits"). That one is a wait, as a rate limit is; one that says the credits are
/// gone is not, and no number of tries mends it.
pub fn settles_by_itself(message: &str) -> bool {
    let message = message.to_lowercase();
    message.contains("in-flight") || message.contains("in flight") || message.contains("settle")
}

/// Turns an HTTP status into an error whose kind says whether a retry can help.
fn status_error(status: u16, message: &str) -> Error {
    let kind = match status {
        401 | 403 => ErrorKind::BadRequest,
        402 if settles_by_itself(message) => ErrorKind::RateLimited,
        402 => ErrorKind::BadRequest,
        429 => ErrorKind::RateLimited,
        400..=499 => ErrorKind::BadRequest,
        _ => ErrorKind::Server,
    };
    let text = clip(message.trim(), MAX_ERROR_TEXT);
    let message = if text.is_empty() { format!("model request failed ({status})") } else { format!("model request failed ({status}): {text}") };
    Error::new(kind, message)
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}

/// The production [`Transport`]: a pooled ureq agent that returns a response for every status
/// (so an error body is read, not swallowed) and honours `HTTPS_PROXY`/`HTTP_PROXY` from the
/// environment. A MITM proxy's CA must be trusted by the process for TLS to pass.
pub struct UreqTransport {
    agent: ureq::Agent,
}

impl Default for UreqTransport {
    fn default() -> Self {
        UreqTransport::with_timeout(REQUEST_TIMEOUT)
    }
}

impl UreqTransport {
    /// A transport whose every attempt is given up after `timeout`: for a call that is worth less
    /// than the wait (the choice of how a request goes, which is made in a second or not at all).
    pub fn with_timeout(timeout: Duration) -> Self {
        let mut config = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(timeout));
        if let Some(proxy) = ureq::Proxy::try_from_env() {
            config = config.proxy(Some(proxy));
        }
        UreqTransport { agent: config.build().into() }
    }
}

impl Transport for UreqTransport {
    fn post(&self, url: &str, bearer: &str, body: &[u8]) -> Result<HttpResponse, Error> {
        let mut response = self
            .agent
            .post(url)
            .header("Authorization", bearer)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|e| Error::new(ErrorKind::Transport, format!("call model: {e}")))?;
        let status = response.status().as_u16();
        let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_string);
        let text = response.body_mut().read_to_string().map_err(|e| Error::new(ErrorKind::Transport, format!("read model response: {e}")))?;
        Ok(HttpResponse { status, body: text, retry_after })
    }

    fn post_stream(&self, url: &str, bearer: &str, body: &[u8], on_line: &mut dyn FnMut(&str)) -> Result<HttpResponse, Error> {
        use std::io::BufRead;
        let mut response = self
            .agent
            .post(url)
            .header("Authorization", bearer)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|e| Error::new(ErrorKind::Transport, format!("call model: {e}")))?;
        let status = response.status().as_u16();
        let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_string);
        if !(200..300).contains(&status) {
            let text = response.body_mut().read_to_string().map_err(|e| Error::new(ErrorKind::Transport, format!("read model response: {e}")))?;
            return Ok(HttpResponse { status, body: text, retry_after });
        }
        for line in std::io::BufReader::new(response.body_mut().as_reader()).lines() {
            on_line(&line.map_err(|e| Error::new(ErrorKind::Transport, format!("read model response: {e}")))?);
        }
        Ok(HttpResponse { status, body: String::new(), retry_after })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::Message;

    #[test]
    fn the_body_marks_the_cached_system_prompt_and_sets_the_schema() {
        let request = ModelRequest {
            messages: vec![
                Message { role: Role::System, text: "rules".into(), images: vec![], cache: true },
                Message { role: Role::User, text: "look".into(), images: vec!["data:image/png;base64,x".into()], cache: false },
            ],
            schema_name: "step".into(),
            schema: json!({"type": "object"}),
        };
        let body = build_body("openai/gpt-x", "low", &request);
        let system = &body["messages"][0];
        assert_eq!(system["content"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["messages"][1]["content"][1]["image_url"]["url"], "data:image/png;base64,x");
        assert_eq!(body["response_format"]["json_schema"]["strict"], true);
        assert_eq!(body["reasoning"]["effort"], "low");
        assert_eq!(body["usage"]["include"], true);
    }

    #[test]
    fn claude_is_given_a_schema_with_many_unions_in_words_and_a_small_one_strictly() {
        let request = |schema: Value| ModelRequest {
            messages: vec![
                Message { role: Role::System, text: "rules".into(), images: vec![], cache: true },
                Message { role: Role::User, text: "look".into(), images: vec![], cache: false },
            ],
            schema_name: "step".into(),
            schema,
        };
        let step = crate::llm::model::reply_schema_for(true, true, true, true, &crate::vault::Vault::default(), true);
        assert!(unions(&step) > ANTHROPIC_MAX_UNIONS);
        let body = build_body("anthropic/claude-haiku-5.5", "", &request(step.clone()));
        assert!(body.get("response_format").is_none());
        let system = body["messages"][0]["content"][0]["text"].as_str().unwrap();
        assert!(system.starts_with("rules\n\nReply with only the JSON object") && system.ends_with(&step.to_string()), "{system}");
        assert_eq!(body["messages"][0]["content"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["messages"][1]["content"], "look");
        // The same schema goes to OpenAI strictly, and a small one to Claude too.
        assert_eq!(build_body("openai/gpt-x", "", &request(step))["response_format"]["json_schema"]["strict"], true);
        let small = build_body("anthropic/claude-haiku-5.5", "", &request(crate::history::summary::schema()));
        assert_eq!(small["response_format"]["json_schema"]["strict"], true);
        assert_eq!(small["messages"][0]["content"][0]["text"], "rules");
    }

    #[test]
    fn the_openai_body_drops_what_only_openrouter_takes() {
        let request = ModelRequest {
            messages: vec![Message { role: Role::System, text: "rules".into(), images: vec![], cache: true }],
            schema_name: "step".into(),
            schema: json!({"type": "object"}),
        };
        let body = build_openai_body("openai/gpt-x", "low", &request);
        assert_eq!(body["model"], "gpt-x");
        assert_eq!(body["reasoning_effort"], "low");
        assert!(body.get("usage").is_none() && body.get("reasoning").is_none());
        assert!(body["messages"][0]["content"][0].get("cache_control").is_none());
        assert_eq!(body["response_format"]["json_schema"]["strict"], true);
    }

    #[test]
    fn a_good_response_reads_content_and_usage() {
        let payload = r#"{"model":"openai/gpt-x","choices":[{"message":{"content":"{}"},"finish_reason":"stop"}],
            "usage":{"prompt_tokens":1200,"completion_tokens":40,"cost":0.004,"prompt_tokens_details":{"cached_tokens":1000}}}"#;
        let got = parse_response(200, payload).unwrap();
        assert_eq!(got.content, "{}");
        assert_eq!(got.finish_reason, "stop");
        assert_eq!(got.usage.input_tokens, 1200);
        assert_eq!(got.usage.cached_tokens, 1000);
        assert_eq!(got.usage.cost, 0.004);
    }

    #[test]
    fn errors_carry_the_kind_that_decides_a_retry() {
        assert_eq!(parse_response(429, r#"{"error":{"message":"slow down"}}"#).unwrap_err().kind, ErrorKind::RateLimited);
        assert_eq!(parse_response(400, r#"{"error":{"message":"bad"}}"#).unwrap_err().kind, ErrorKind::BadRequest);
        assert_eq!(parse_response(503, "").unwrap_err().kind, ErrorKind::Server);
        // A failure OpenRouter reports with 200 and an error code.
        let in_body = parse_response(200, r#"{"error":{"message":"no credits","code":402}}"#).unwrap_err();
        assert_eq!(in_body.kind, ErrorKind::BadRequest);
        assert!(in_body.message.contains("402"));
        // Credits that the requests in flight use up come back when those settle: a wait, like a rate limit.
        let in_flight = r#"{"error":{"message":"This request would exceed your available credits given your current in-flight requests. Retry after in-flight requests settle, or add credits."}}"#;
        assert_eq!(parse_response(402, in_flight).unwrap_err().kind, ErrorKind::RateLimited);
        assert_eq!(parse_response(402, r#"{"error":{"message":"Insufficient credits. Add more using https://openrouter.ai/settings/credits"}}"#).unwrap_err().kind, ErrorKind::BadRequest);
    }

    #[test]
    fn a_providers_refusal_says_the_providers_reason() {
        let raw = r#"{\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"Schema is too complex\"}}"#;
        let payload = format!(r#"{{"error":{{"message":"Provider returned error","code":400,"metadata":{{"raw":"{raw}","provider_name":"Anthropic"}}}}}}"#);
        let got = parse_response(400, &payload).unwrap_err();
        assert_eq!(got.message, "model request failed (400): Provider returned error (Anthropic: Schema is too complex)");
        // Without a raw reason the message is OpenRouter's own.
        assert_eq!(parse_response(400, r#"{"error":{"message":"bad"}}"#).unwrap_err().message, "model request failed (400): bad");
    }

    #[test]
    fn complete_retries_a_server_failure_then_succeeds() {
        use std::sync::Mutex;
        struct Flaky(Mutex<u32>);
        impl Transport for Flaky {
            fn post(&self, _url: &str, _bearer: &str, _body: &[u8]) -> Result<HttpResponse, Error> {
                let mut n = self.0.lock().unwrap();
                *n += 1;
                let status = if *n < 2 { 503 } else { 200 };
                Ok(HttpResponse { status, body: r#"{"choices":[{"message":{"content":"{}"}}]}"#.to_string(), retry_after: None })
            }
        }
        let client = OpenRouter::new("key", "openai/gpt-x", "https://openrouter.test/api/v1", "", Box::new(Flaky(Mutex::new(0))));
        let got = client.complete(ModelRequest { schema: Value::Null, ..Default::default() }).unwrap();
        assert_eq!(got.content, "{}");
        assert_eq!(got.attempts, 2);
    }

    /// A request with no answer within the hedge is sent again beside itself, and the first answer
    /// is taken: the slow one is let go.
    #[test]
    fn a_call_with_no_answer_in_time_is_sent_again_and_the_first_answer_is_taken() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct SlowFirst(Arc<AtomicUsize>);
        impl Transport for SlowFirst {
            fn post(&self, _url: &str, _bearer: &str, _body: &[u8]) -> Result<HttpResponse, Error> {
                if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(HttpResponse { status: 200, body: r#"{"choices":[{"message":{"content":"{}"}}]}"#.to_string(), retry_after: None })
            }
        }
        let sent = Arc::new(AtomicUsize::new(0));
        let client = OpenRouter::new("key", "openai/gpt-x", "https://openrouter.test/api/v1", "", Box::new(SlowFirst(sent.clone()))).with_hedge(Some(Duration::from_millis(50)));
        let started = Instant::now();
        let got = client.complete(ModelRequest { schema: Value::Null, ..Default::default() }).unwrap();
        assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
        assert_eq!(got.content, "{}");
        assert_eq!(got.attempts, 1);
        assert_eq!(sent.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_model_that_always_reasons_is_asked_for_the_least_effort_after_it_refuses_none() {
        use std::sync::Mutex;
        struct Mandatory(Arc<Mutex<Vec<String>>>);
        impl Transport for Mandatory {
            fn post(&self, _url: &str, _bearer: &str, body: &[u8]) -> Result<HttpResponse, Error> {
                let body: Value = serde_json::from_slice(body).unwrap();
                let effort = body["reasoning"]["effort"].as_str().unwrap_or("").to_string();
                self.0.lock().unwrap().push(effort.clone());
                Ok(if effort == "none" {
                    HttpResponse { status: 400, body: r#"{"error":{"message":"Reasoning is mandatory for this endpoint and cannot be disabled."}}"#.to_string(), retry_after: None }
                } else {
                    HttpResponse { status: 200, body: r#"{"choices":[{"message":{"content":"{}"}}]}"#.to_string(), retry_after: None }
                })
            }
        }
        let sent = Arc::new(Mutex::new(Vec::new()));
        let client = OpenRouter::new("key", "openai/gpt-x-pro", "https://openrouter.test/api/v1", "none", Box::new(Mandatory(sent.clone()))).with_hedge(None);
        assert_eq!(client.complete(ModelRequest { schema: Value::Null, ..Default::default() }).unwrap().content, "{}");
        assert_eq!(client.complete(ModelRequest { schema: Value::Null, ..Default::default() }).unwrap().content, "{}");
        assert_eq!(*sent.lock().unwrap(), vec!["none", "low", "low"]);
        // A refusal of another kind is not taken for it.
        assert!(reasoning_required("model request failed (400): Reasoning is mandatory for this endpoint and cannot be disabled."));
        assert!(!reasoning_required("model request failed (400): Reasoning is not supported for this model"));
    }

    #[test]
    fn the_pages_a_searching_model_cited_are_read_off_its_annotations() {
        let body = r#"{"model":"perplexity/sonar","choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"20 seats[1]","annotations":[
            {"type":"url_citation","url_citation":{"url":"https://library.example/visit/rooms.html","title":"Reading rooms","start_index":0,"end_index":0}},
            {"type":"url_citation","url_citation":{"url":"https://library.example/visit/rooms.html","title":"again"}},
            {"type":"url_citation","url_citation":{"url":"https://example.com/b","title":"B","content":"Main room 20 seats"}},
            {"type":"file","file":{}}]}}],"usage":{"prompt_tokens":15,"completion_tokens":188,"cost":0.0052}}"#;
        let got = parse_response(200, body).unwrap();
        assert_eq!(got.citations.iter().map(|hit| hit.url.as_str()).collect::<Vec<_>>(), vec!["https://library.example/visit/rooms.html", "https://example.com/b"]);
        assert_eq!(got.citations[0].title, "Reading rooms");
        assert_eq!(got.citations[1].text, "Main room 20 seats");
        assert!(parse_response(200, r#"{"choices":[{"message":{"content":"x"}}]}"#).unwrap().citations.is_empty());
    }

    /// Answers a stream of chunks, as OpenRouter does for a model that searched the web.
    struct Chunks(Vec<&'static str>);

    impl Transport for Chunks {
        fn post(&self, _url: &str, _bearer: &str, _body: &[u8]) -> Result<HttpResponse, Error> {
            unreachable!("a streamed call posts a stream")
        }
        fn post_stream(&self, _url: &str, _bearer: &str, body: &[u8], on_line: &mut dyn FnMut(&str)) -> Result<HttpResponse, Error> {
            assert_eq!(serde_json::from_slice::<Value>(body).unwrap()["stream"], true);
            self.0.iter().for_each(|line| on_line(line));
            Ok(HttpResponse { status: 200, body: String::new(), retry_after: None })
        }
    }

    #[test]
    fn a_streamed_answer_is_handed_over_as_it_grows_and_read_like_a_whole_one() {
        let client = OpenRouter::new(
            "key",
            "perplexity/sonar",
            "https://openrouter.test/api/v1",
            "",
            Box::new(Chunks(vec![
                ": OPENROUTER PROCESSING",
                r#"data: {"model":"perplexity/sonar","choices":[{"delta":{"role":"assistant","content":"{\"fo"}}]}"#,
                "",
                r#"data: {"choices":[{"delta":{"role":"assistant","content":"","annotations":[{"type":"url_citation","url_citation":{"url":"https://example.com/a","title":"A"}}]}}]}"#,
                r#"data: {"choices":[{"delta":{"content":"und\":true}"}}]}"#,
                r#"data: {"choices":[{"delta":{"content":""},"finish_reason":"stop"}]}"#,
                r#"data: {"choices":[{"delta":{"content":""}}],"usage":{"prompt_tokens":15,"completion_tokens":188,"cost":0.0052}}"#,
                "data: [DONE]",
            ])),
        );
        let mut seen: Vec<String> = Vec::new();
        let got = client.complete_streaming(ModelRequest { schema: Value::Null, ..Default::default() }, &mut |text| seen.push(text.to_string())).unwrap();
        assert_eq!(seen, ["{\"fo", "{\"found\":true}"]);
        assert_eq!(got.content, "{\"found\":true}");
        assert_eq!((got.model.as_str(), got.finish_reason.as_str()), ("perplexity/sonar", "stop"));
        assert_eq!((got.usage.output_tokens, got.usage.cost), (188, 0.0052));
        assert_eq!(got.citations.iter().map(|hit| hit.url.as_str()).collect::<Vec<_>>(), ["https://example.com/a"]);
    }

    #[test]
    fn a_stream_that_carries_an_error_or_nothing_fails_like_a_whole_answer() {
        let stream = |lines: Vec<&'static str>| OpenRouter::new("key", "m", "https://openrouter.test/api/v1", "", Box::new(Chunks(lines)));
        let ask = |client: OpenRouter| client.complete_streaming(ModelRequest { schema: Value::Null, ..Default::default() }, &mut |_| {});
        let failed = ask(stream(vec![r#"data: {"error":{"message":"no credits","code":402}}"#])).unwrap_err();
        assert_eq!(failed.kind, ErrorKind::BadRequest);
        assert!(failed.message.contains("402"));
        assert_eq!(ask(stream(vec!["data: [DONE]"])).unwrap_err().kind, ErrorKind::Server);
    }
}
