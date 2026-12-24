use super::*;
use super::codec::{ANTHROPIC_MAX_UNIONS, unions};
use crate::ports::Message;

mod answers;

#[test]
fn the_body_marks_the_cached_system_prompt_and_sets_the_schema() {
    let request = ModelRequest {
        messages: vec![
            Message { role: Role::System, text: "rules".into(), cache: true, ..Default::default() },
            Message { role: Role::User, text: "look".into(), images: vec!["data:image/png;base64,x".into()], ..Default::default() },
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

/// Of the last look the history keeps the beginning. It goes as a part of its own, marked for the providers that cache only where they
/// are told to, and the words are the same as one text would be.
#[test]
fn the_part_of_a_look_that_the_next_request_repeats_is_marked_for_the_cache() {
    let body = |kept: usize| {
        let look = Message { role: Role::User, text: "Step 2. é The map".into(), images: vec!["data:image/png;base64,x".into()], kept, ..Default::default() };
        build_body("some/model", "", &ModelRequest { messages: vec![look], schema_name: String::new(), schema: Value::Null })["messages"][0]["content"].clone()
    };
    let parts = body(8);
    assert_eq!((parts[0]["text"].as_str(), parts[1]["text"].as_str()), (Some("Step 2. "), Some("é The map")));
    assert!(parts[0]["cache_control"]["type"] == "ephemeral" && parts[1].get("cache_control").is_none() && parts[2]["type"] == "image_url", "{parts}");
    // One that is all of the text, or that would cut a letter in two, is no part of it.
    for kept in [0, 9, 18, 400] {
        assert_eq!(body(kept)[0]["text"], "Step 2. é The map", "{kept}");
    }
}

#[test]
fn what_is_shown_goes_as_the_kind_its_data_says() {
    let shown = |data: &str| {
        let request = ModelRequest {
            messages: vec![Message { role: Role::User, text: "what is it".into(), images: vec![data.into()], ..Default::default() }],
            schema_name: String::new(),
            schema: Value::Null,
        };
        build_body("some/model", "", &request)["messages"][0]["content"][1].clone()
    };
    assert_eq!(shown("data:audio/mpeg;base64,AAA"), json!({"type": "input_audio", "input_audio": {"data": "AAA", "format": "mp3"}}));
    assert_eq!(shown("data:audio/mp4;base64,AAA")["input_audio"]["format"], "m4a");
    assert_eq!(shown("data:audio/wav;base64,AAA")["input_audio"]["format"], "wav");
    assert_eq!(shown("data:video/mp4;base64,AAA"), json!({"type": "video_url", "video_url": {"url": "data:video/mp4;base64,AAA"}}));
    assert_eq!(shown("data:application/pdf;base64,AAA"), json!({"type": "file", "file": {"filename": "document.pdf", "file_data": "data:application/pdf;base64,AAA"}}));
    // A picture, as data or by its address.
    assert_eq!(shown("data:image/jpeg;base64,AAA")["image_url"]["url"], "data:image/jpeg;base64,AAA");
    assert_eq!(shown("https://example.com/a.png")["type"], "image_url");
}

#[test]
fn claude_is_given_a_schema_with_many_unions_in_words_and_a_small_one_strictly() {
    let request = |schema: Value| ModelRequest {
        messages: vec![
            Message { role: Role::System, text: "rules".into(), cache: true, ..Default::default() },
            Message { role: Role::User, text: "look".into(), ..Default::default() },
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
        messages: vec![Message { role: Role::System, text: "rules".into(), cache: true, ..Default::default() }],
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
    let payload = r#"{"model":"openai/gpt-x","provider":"Azure","choices":[{"message":{"content":"{}"},"finish_reason":"stop"}],
        "usage":{"prompt_tokens":1200,"completion_tokens":40,"cost":0.004,"prompt_tokens_details":{"cached_tokens":1000}}}"#;
    let got = parse_response(200, payload).unwrap();
    assert_eq!(got.content, "{}");
    assert_eq!((got.finish_reason.as_str(), got.provider.as_str()), ("stop", "Azure"));
    assert_eq!(got.usage.input_tokens, 1200);
    assert_eq!(got.usage.cached_tokens, 1000);
    assert_eq!(got.usage.cost, 0.004);
}

#[test]
fn errors_carry_the_kind_that_decides_a_retry() {
    assert_eq!(parse_response(429, r#"{"error":{"message":"slow down"}}"#).unwrap_err().kind, ErrorKind::RateLimited);
    assert_eq!(parse_response(400, r#"{"error":{"message":"bad"}}"#).unwrap_err().kind, ErrorKind::BadRequest);
    assert_eq!(parse_response(503, "").unwrap_err().kind, ErrorKind::Server);
    // A request the provider gave up for time is asked again, and is told as one that no answer came to in time.
    for gave_up in [parse_response(408, r#"{"error":{"message":"Your request timed out"}}"#), parse_response(200, r#"{"error":{"message":"Your request ran out of time","code":408}}"#)] {
        let gave_up = gave_up.unwrap_err();
        assert!(gave_up.is_retryable() && gave_up.timed_out(), "{gave_up}");
    }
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
            r#"data: {"model":"perplexity/sonar","provider":"Perplexity","choices":[{"delta":{"role":"assistant","content":"{\"fo"}}]}"#,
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
    assert_eq!((got.model.as_str(), got.provider.as_str(), got.finish_reason.as_str()), ("perplexity/sonar", "Perplexity", "stop"));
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

/// Nothing gave a refusal for the length of the prompt its own kind, so a run that was refused for it was a failed request, and the
/// fold of its history, and the cut of an answer too long to take in, never came.
#[test]
fn a_refusal_for_the_length_of_the_prompt_is_a_context_window_error_and_other_refusals_are_not() {
    use super::codec::status_error;
    let long = status_error(400, "This endpoint's maximum context length is 200000 tokens. However, you requested about 260000 tokens.");
    assert_eq!(long.kind, ErrorKind::ContextWindow, "{long}");
    assert_eq!(status_error(413, "Request exceeds the maximum allowed number of bytes").kind, ErrorKind::ContextWindow);
    assert!(!long.is_retryable());
    // Another refusal, a rate limit that speaks of tokens, and a server's failure keep their kinds.
    assert_eq!(status_error(400, "Invalid schema for response_format").kind, ErrorKind::BadRequest);
    assert_eq!(status_error(429, "Too many tokens per minute").kind, ErrorKind::RateLimited);
    assert_eq!(status_error(502, "prompt is too long").kind, ErrorKind::Server);
}

/// Keeps the body of every request; the first `slow` of them answer only after a while.
struct Bodies {
    sent: Arc<std::sync::Mutex<Vec<Value>>>,
    slow: usize,
}

impl Transport for Bodies {
    fn post(&self, _url: &str, _bearer: &str, body: &[u8]) -> Result<HttpResponse, Error> {
        let count = {
            let mut sent = self.sent.lock().unwrap();
            sent.push(serde_json::from_slice(body).unwrap());
            sent.len()
        };
        if count <= self.slow {
            std::thread::sleep(Duration::from_millis(400));
        }
        let content = json!({"choices": [{"message": {"content": "{}"}, "delta": {"content": "{}"}}]});
        let line = if serde_json::from_slice::<Value>(body).unwrap()["stream"] == true { format!("data: {content}") } else { content.to_string() };
        Ok(HttpResponse { status: 200, body: line, retry_after: None })
    }
}

/// The `session_id` of each request of two whole calls and a streamed one, made by one client of `base_url`.
fn sessions(base_url: &str, made: impl Fn(OpenRouter) -> OpenRouter, slow: usize) -> Vec<Option<String>> {
    let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
    let client = made(OpenRouter::new("key", "some/model", base_url, "", Box::new(Bodies { sent: sent.clone(), slow })));
    let request = || ModelRequest { schema: Value::Null, ..Default::default() };
    client.complete(request()).unwrap();
    client.complete(request()).unwrap();
    client.complete_streaming(request(), &mut |_| {}).unwrap();
    let sent = sent.lock().unwrap();
    sent.iter().map(|body: &Value| body.get("session_id").map(|id| id.as_str().unwrap().to_string())).collect()
}

/// OpenRouter sends the calls that name one session to one provider, whose cache then holds the prompt of the call before.
#[test]
fn the_calls_of_one_client_name_one_random_session_at_openrouter() {
    let ours = sessions("https://openrouter.ai/api/v1", |client| client, 0);
    let first = ours[0].clone().unwrap();
    assert_eq!(ours, vec![Some(first.clone()); 3]);
    assert!(first.len() == 32 && first.chars().all(|c| c.is_ascii_hexdigit()), "{first}");
    // Another client is another run's, or another model's of the same run.
    assert_ne!(sessions("https://openrouter.ai/api/v1/", |client| client, 0)[0].as_ref(), Some(&first));
}

/// The clients of one run, and of the helpers it gives parts of its task to, go to one provider, whose cache holds the words their
/// prompts begin with.
#[test]
fn the_clients_of_one_run_go_under_its_name() {
    let run = Session::new().unwrap();
    let ours = |base_url: &str| sessions(base_url, |client| client.in_session_of(&run), 0);
    assert_eq!(ours("https://openrouter.ai/api/v1"), vec![Some(run.0.clone()); 3]);
    assert_eq!(ours("https://openrouter.ai/api/v1"), vec![Some(run.0.clone()); 3], "another client of the same run");
    assert_eq!(ours("http://127.0.0.1:8080/v1"), vec![None, None, None]);
    assert!(Session::new().unwrap() != run);
}

/// A field an endpoint does not know may be refused, and with it every call of the run.
#[test]
fn no_other_endpoint_is_sent_a_session() {
    for other in ["https://api.openai.com/v1", "http://127.0.0.1:8080/v1", "https://models.example.com/openrouter.ai/v1", "https://openrouter.ai.example.com/v1", "not an address"] {
        assert_eq!(sessions(other, |client| client, 0), vec![None, None, None], "{other}");
    }
    assert_eq!(sessions("https://openrouter.ai/api/v1", OpenRouter::for_openai, 0), vec![None, None, None]);
}

/// The request sent again beside one that has no answer is free to go to another provider than the one that keeps silent.
#[test]
fn a_request_sent_again_beside_itself_is_not_bound_to_the_silent_provider() {
    let sent = sessions("https://openrouter.ai/api/v1", |client| client.with_hedge(Some(Duration::from_millis(50))), 1);
    assert_eq!(sent.len(), 4, "{sent:?}");
    assert!(sent[0].is_some() && sent[1].is_none(), "{sent:?}");
    assert!(sent[2] == sent[0] && sent[3] == sent[0], "{sent:?}");
}
