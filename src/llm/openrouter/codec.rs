use super::*;

/// The marker the providers take for a prompt prefix worth caching.
const CACHE_EPHEMERAL: &str = "ephemeral";

/// The most parameters typed as a union (a list of types, or `anyOf`) a strict schema may have for Claude, whose
/// provider compiles the schema into a grammar first: "Schemas contains too many parameters with union types (46
/// parameters with type arrays or anyOf). This causes exponential compilation cost. … (limit: 16 parameters with
/// unions)", from all three hosts of Claude, at every run's first step. The step's schema has 21 to 46, one for each
/// field that may be null and one for the kinds of action.
pub(super) const ANTHROPIC_MAX_UNIONS: usize = 16;

/// Whether `model`'s provider takes `schema` as a strict schema. OpenAI's takes the step's; Claude's takes one with
/// few unions only (`ANTHROPIC_MAX_UNIONS`).
fn takes_schema(model: &str, schema: &Value) -> bool {
    !model.starts_with("anthropic/") || unions(schema) <= ANTHROPIC_MAX_UNIONS
}

/// How many parameters of a schema are typed as a union: a list of types, or `anyOf`.
pub(super) fn unions(schema: &Value) -> usize {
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
/// prompt, sends its content as parts, with the cache marker on its text; one the next request
/// repeats the beginning of (`Message::kept`) sends that beginning as a part of its own, with the
/// marker. A schema the provider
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
            let kept = Some(message.kept).filter(|kept| *kept > 0 && *kept < content.len() && content.is_char_boundary(*kept));
            if message.images.is_empty() && !message.cache && kept.is_none() {
                return json!({"role": role, "content": content});
            }
            let marked = |text: &str| json!({"type": "text", "text": text, "cache_control": {"type": CACHE_EPHEMERAL}});
            let mut parts = match kept {
                Some(kept) => vec![marked(&content[..kept]), json!({"type": "text", "text": &content[kept..]})],
                None if message.cache => vec![marked(&content)],
                None => vec![json!({"type": "text", "text": content})],
            };
            parts.extend(message.images.iter().map(|shown| part_of(shown)));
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

/// What is shown with a message, as the API takes it: a picture, or by the kind its data URL names, a recording, a video or
/// a document (the `files` tool asks about those, `work::media`).
fn part_of(shown: &str) -> Value {
    let named = shown.strip_prefix("data:").and_then(|rest| rest.split_once(";base64,"));
    match named {
        Some((media, data)) if media.starts_with("audio/") => {
            let format = match &media["audio/".len()..] {
                "mpeg" => "mp3",
                "mp4" => "m4a",
                other => other,
            };
            json!({"type": "input_audio", "input_audio": {"data": data, "format": format}})
        }
        Some((media, _)) if media.starts_with("video/") => json!({"type": "video_url", "video_url": {"url": shown}}),
        Some(("application/pdf", _)) => json!({"type": "file", "file": {"filename": "document.pdf", "file_data": shown}}),
        _ => json!({"type": "image_url", "image_url": {"url": shown}}),
    }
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
        provider: decoded.get("provider").and_then(Value::as_str).unwrap_or("").to_string(),
        finish_reason: choice.and_then(|c| c.get("finish_reason")).and_then(Value::as_str).unwrap_or("").to_string(),
        usage,
        citations: citations(choice.and_then(|c| c.get("message"))),
        ..Default::default()
    })
}

/// The pages a model that searched the web cited, from the message's `url_citation`
/// annotations, each address once, in order.
pub(super) fn citations(message: Option<&Value>) -> Vec<crate::ports::Hit> {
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

pub(super) fn read_usage(decoded: &Value) -> Usage {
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
pub(super) fn error_status(code: &Value) -> Option<u16> {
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
pub(super) fn status_error(status: u16, message: &str) -> Error {
    let kind = match status {
        401 | 403 => ErrorKind::BadRequest,
        402 if settles_by_itself(message) => ErrorKind::RateLimited,
        402 => ErrorKind::BadRequest,
        // The provider gave the request up for time (OpenRouter's 408): the request is as good as it was, and so is asking again.
        408 => ErrorKind::Transport,
        429 => ErrorKind::RateLimited,
        // A prompt that is too long is a request that only a shorter one mends: the run shortens it (`run::model_step`).
        400 | 413 | 422 if Error::says_prompt_too_long(message) => ErrorKind::ContextWindow,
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

pub(super) fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}
