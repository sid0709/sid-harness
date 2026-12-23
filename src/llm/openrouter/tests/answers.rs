//! What becomes of an answer and of a failed one: when the call is made again, when not, what it is told as, and what is counted.

use std::sync::Mutex;

use super::*;
use crate::meter::Meter;

const GOOD: &str = r#"{"choices":[{"message":{"content":"{}"},"delta":{"content":"{}"}}],"usage":{"prompt_tokens":10,"completion_tokens":2,"cost":0.5}}"#;
const ALWAYS_REASONS: &str = r#"{"error":{"message":"'reasoning_effort' does not support 'none' with this model"}}"#;

/// One answer: after how long it comes, its status and body, and when the server says to come again.
type Said = (u64, u16, &'static str, Option<&'static str>);

/// Gives these answers, one for each request in the order they are sent, and keeps what was sent; the last is given again and again.
struct Answers {
    given: Vec<Said>,
    sent: Arc<Mutex<Vec<Value>>>,
}

impl Transport for Answers {
    fn post(&self, _url: &str, _bearer: &str, body: &[u8]) -> Result<HttpResponse, Error> {
        let (wait, status, said, retry_after) = {
            let mut sent = self.sent.lock().unwrap();
            sent.push(serde_json::from_slice(body).unwrap());
            self.given[(sent.len() - 1).min(self.given.len() - 1)]
        };
        std::thread::sleep(Duration::from_millis(wait));
        let streams = serde_json::from_slice::<Value>(body).unwrap()["stream"] == true && status == 200;
        Ok(HttpResponse { status, body: if streams { format!("data: {said}\n\ndata: [DONE]") } else { said.into() }, retry_after: retry_after.map(str::to_owned) })
    }
}

/// A client that is given these answers, and what it sends.
fn client(effort: &str, given: &[Said]) -> (OpenRouter, Arc<Mutex<Vec<Value>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let transport = Answers { given: given.to_vec(), sent: sent.clone() };
    (OpenRouter::new("key", "some/model", "https://openrouter.test/api/v1", effort, Box::new(transport)).with_hedge(None), sent)
}

fn ask() -> ModelRequest {
    ModelRequest { schema: Value::Null, ..Default::default() }
}

/// The answer to one call, asked for whole or as it grows.
fn answered(client: &OpenRouter, streamed: bool) -> Result<ModelResponse, Error> {
    if streamed { client.complete_streaming(ask(), &mut |_| {}) } else { client.complete(ask()) }
}

#[test]
fn what_an_answer_cost_is_counted_and_a_failed_one_cost_nothing() {
    for streamed in [false, true] {
        let meter = Meter::default();
        let (client, _) = client("", &[(0, 200, GOOD, None), (0, 400, "{}", None), (0, 200, GOOD, None)]);
        let client = client.metered(meter.clone());
        let costs = [(); 3].map(|()| {
            let _ = answered(&client, streamed);
            meter.total().cost
        });
        assert_eq!(costs, [0.5, 0.5, 1.0], "{streamed}");
    }
}

#[test]
fn a_failed_call_is_made_again_when_that_may_help_and_told_with_its_reason() {
    let broken = (0, 503, r#"{"error":{"message":"overloaded"}}"#, None);
    let refused = (0, 400, r#"{"error":{"message":"no such model"}}"#, None);
    for streamed in [false, true] {
        let (again, sent) = client("", &[broken, (0, 200, GOOD, None)]);
        let got = answered(&again, streamed).unwrap();
        assert_eq!((got.content.as_str(), got.attempts, sent.lock().unwrap().len()), ("{}", 2, 2), "{streamed}");

        // What the provider does not take it does not take a second time, at whatever effort.
        let (once, sent) = client("none", &[refused, (0, 200, GOOD, None)]);
        let error = answered(&once, streamed).unwrap_err();
        assert_eq!((error.kind, sent.lock().unwrap().len()), (ErrorKind::BadRequest, 1), "{streamed}");
        assert!(error.message.contains("400") && error.message.contains("no such model"), "{error}");
    }
}

/// A rate limit is waited out as long as the server says, not as long as one waits who was told nothing: about a second.
#[test]
fn a_rate_limit_is_told_with_when_to_come_again() {
    std::thread::scope(|scope| {
        for streamed in [false, true] {
            scope.spawn(move || {
                let (limited, _) = client("", &[(0, 429, r#"{"error":{"message":"slow down"}}"#, Some("2")), (0, 200, GOOD, None)]);
                let got = answered(&limited, streamed).unwrap();
                assert_eq!(got.attempts, 2, "{streamed}");
                assert!(got.latency >= Duration::from_millis(1_500), "{streamed}: {:?}", got.latency);
            });
        }
    });
    let told = |kind, after| with_retry_after(Error::new(kind, "slow down"), after).message;
    assert_eq!(told(ErrorKind::RateLimited, Some("7")), "slow down; retry-after 7");
    assert_eq!((told(ErrorKind::RateLimited, None), told(ErrorKind::Server, Some("7"))), ("slow down".into(), "slow down".into()), "only a limit has a time at which it is over");
}

#[test]
fn a_model_that_always_reasons_is_asked_again_with_the_least_effort_whole_or_as_it_grows() {
    for streamed in [false, true] {
        let (reasons, sent) = client("none", &[(0, 400, ALWAYS_REASONS, None), (0, 200, GOOD, None)]);
        assert_eq!((answered(&reasons, streamed).unwrap().content, answered(&reasons, streamed).unwrap().content), ("{}".into(), "{}".into()));
        let efforts: Vec<_> = sent.lock().unwrap().iter().map(|body| body["reasoning"]["effort"].clone()).collect();
        assert_eq!(efforts, ["none", "low", "low"], "{streamed}");

        // Asked for an effort it is refused for something else, and so is a model that failed for another reason with these words.
        let (asked, sent) = client("high", &[(0, 400, ALWAYS_REASONS, None)]);
        assert_eq!((answered(&asked, streamed).unwrap_err().kind, sent.lock().unwrap().len()), (ErrorKind::BadRequest, 1));
    }
    for said in ["Reasoning is mandatory for this endpoint.", "Reasoning cannot be disabled", "'reasoning_effort' does not support 'none' with this model"] {
        assert!(reasoning_required(said), "{said}");
    }
    assert!(!reasoning_required("A tool choice is mandatory"));
}

#[test]
fn without_a_key_nothing_is_sent() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let keyless = OpenRouter::new(" ", "some/model", "https://openrouter.test/api/v1", "", Box::new(Answers { given: vec![(0, 200, GOOD, None)], sent: sent.clone() }));
    for streamed in [false, true] {
        assert_eq!(answered(&keyless, streamed).unwrap_err().kind, ErrorKind::BadRequest);
    }
    assert!(sent.lock().unwrap().is_empty());
}

/// Of a request and the one sent beside it a good answer is taken, also when the other failed first; when both fail, what the later
/// one said is told.
#[test]
fn of_two_requests_the_good_answer_is_taken_and_of_two_failures_the_last() {
    let both = |first: Said, second: Said| {
        let (client, sent) = client("", &[first, second]);
        let got = client.with_hedge(Some(Duration::from_millis(40))).post_hedged("url", "bearer", b"1".to_vec(), || Ok(b"2".to_vec())).unwrap();
        assert_eq!(*sent.lock().unwrap(), [json!(1), json!(2)]);
        (got.status, got.body)
    };
    assert_eq!(both((400, 200, "slow and good", None), (0, 503, "failed", None)), (200, "slow and good".into()));
    assert_eq!(both((120, 503, "failed", None), (300, 200, "good", None)), (200, "good".into()));
    assert_eq!(both((400, 503, "the last", None), (0, 500, "the first", None)), (503, "the last".into()));
}

/// OpenAI's own endpoint takes other fields, and tells what a streamed answer used only when it is asked to.
#[test]
fn openais_own_endpoint_is_asked_in_its_own_way() {
    for streamed in [false, true] {
        let (ours, sent) = client("low", &[(0, 200, GOOD, None)]);
        answered(&ours, streamed).unwrap();
        answered(&ours.for_openai(), streamed).unwrap();
        let sent = sent.lock().unwrap();
        assert_eq!((&sent[0]["reasoning"]["effort"], &sent[0]["reasoning_effort"]), (&json!("low"), &Value::Null));
        assert_eq!((&sent[1]["reasoning"], &sent[1]["reasoning_effort"]), (&Value::Null, &json!("low")));
        let usage = if streamed { json!({"include_usage": true}) } else { Value::Null };
        assert_eq!((&sent[0]["stream_options"], &sent[1]["stream_options"]), (&Value::Null, &usage), "{streamed}");
    }
}

#[test]
fn openrouters_own_hosts_are_known_by_their_name() {
    for (address, ours) in [("https://openrouter.ai/api/v1", true), ("https://eu.openrouter.ai/api/v1", true), ("https://notopenrouter.ai/api/v1", false)] {
        assert_eq!(is_openrouter(address), ours, "{address}");
    }
}

/// The reason of the provider behind it is told once, and alone when OpenRouter says nothing itself.
#[test]
fn a_reason_is_told_once() {
    let told = |error: Value| error_reason(Some(&error));
    assert_eq!(told(json!({"message": "Too long: 9 of 8", "metadata": {"raw": "Too long: 9 of 8", "provider_name": "One"}})), "Too long: 9 of 8");
    assert_eq!(told(json!({"message": "Provider returned error", "metadata": {"raw": "Too long", "provider_name": "One"}})), "Provider returned error (One: Too long)");
    assert_eq!(told(json!({"metadata": {"raw": "Too long", "provider_name": "One"}})), "One: Too long");
}

/// The lines of a stream: what is no chunk grows nothing, the usage may come before the end, and an answer that only ended is one.
#[test]
fn a_stream_is_read_line_by_line() {
    let mut streamed = Streamed::default();
    let lines = [
        "",
        "data:",
        "data: [DONE]",
        ": still at work",
        r#"data: {"choices":[],"usage":{"prompt_tokens":4,"completion_tokens":2,"cost":0.25}}"#,
        r#"data: {"choices":[{"delta":{"content":"a"}}],"usage":null}"#,
        r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
    ];
    assert_eq!(lines.map(|line| streamed.feed(line)), [false, false, false, false, false, true, false]);
    let got = streamed.finish().unwrap();
    assert_eq!((got.content.as_str(), got.finish_reason.as_str(), got.usage.output_tokens, got.usage.cost), ("a", "stop", 2, 0.25));

    let mut ended = Streamed::default();
    ended.feed(r#"data: {"choices":[{"delta":{"content":""},"finish_reason":"length"}]}"#);
    assert_eq!(ended.finish().unwrap().finish_reason, "length", "an answer without words is one all the same");
}
