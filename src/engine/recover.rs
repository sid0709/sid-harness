//! What to do when a model call fails: ask the model to repair a reply that did not parse
//! (here), retry a transport failure with backoff (`retry_delay`), and, later, compact when the
//! context window is exceeded.

use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::model::{self, Reply};
use crate::ports::{Error, ErrorKind, Message, Model, ModelRequest, ModelResponse, Role, Usage};

/// The first backoff, doubled each retry.
pub const RETRY_BASE: Duration = Duration::from_millis(500);
/// The longest any backoff waits.
pub const MAX_RETRY_WAIT: Duration = Duration::from_secs(8);
/// How many times a transport call is tried before it gives up.
pub const MAX_HTTP_ATTEMPTS: u32 = 3;

/// How long to wait before retry `attempt` (from 0): the server's `Retry-After` seconds when it
/// gave one, else an exponential backoff from [`RETRY_BASE`], both capped at [`MAX_RETRY_WAIT`].
pub fn retry_delay(attempt: u32, retry_after: Option<&str>) -> Duration {
    if let Some(secs) = retry_after.and_then(|v| v.trim().parse::<u64>().ok()).filter(|s| *s > 0) {
        return Duration::from_secs(secs).min(MAX_RETRY_WAIT);
    }
    (RETRY_BASE * 2u32.saturating_pow(attempt)).min(MAX_RETRY_WAIT)
}

/// Whether a failed transport call is worth another attempt: a rate limit, a provider failure,
/// or a dropped connection, but not a bad request or a context overflow.
pub fn retryable(err: &Error) -> bool {
    err.is_retryable()
}

/// How many times a call that was rate-limited is tried. Runs in several tabs, and a benchmark of many,
/// ask a provider at the same time, and a limit lasts longer than a dropped connection does.
pub const MAX_RATE_LIMIT_ATTEMPTS: u32 = 6;
/// The longest a rate limit's backoff waits.
pub const MAX_RATE_LIMIT_WAIT: Duration = Duration::from_secs(30);

/// How long to wait before retry `attempt` (from 0) of a rate-limited call: the server's `Retry-After` seconds
/// when it gave them, else a second doubled at each retry, both capped at [`MAX_RATE_LIMIT_WAIT`] and spread by
/// up to a quarter either way, so that runs that were limited together do not ask again together.
pub fn rate_limit_delay(attempt: u32, retry_after: Option<&str>) -> Duration {
    let asked = retry_after.and_then(|v| v.trim().parse::<u64>().ok()).filter(|s| *s > 0).map(Duration::from_secs);
    let wait = asked.unwrap_or_else(|| Duration::from_secs(1) * 2u32.saturating_pow(attempt));
    jittered(wait.min(MAX_RATE_LIMIT_WAIT))
}

/// `wait` between 75% and 125% of itself, by the clock and this process's id.
fn jittered(wait: Duration) -> Duration {
    let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| u64::from(since.subsec_nanos()));
    let spread = (nanos ^ u64::from(std::process::id()).wrapping_mul(2_654_435_761)) % 501;
    wait * (750 + spread as u32) / 1000
}

/// The seconds a rate limit's message carries (`...; retry-after 7`, as the client wrote it), when it does.
fn hinted(err: &Error) -> Option<String> {
    if err.kind != ErrorKind::RateLimited {
        return None;
    }
    err.message.rsplit_once("retry-after ").map(|(_, after)| after.trim().to_string())
}

/// How long an attempt may wait for its answer and still be sent again as it was. A model answers in seconds (half of
/// the driving calls recorded on 2026-10-29 within 5 s, 98 in a hundred within 18 s), so an attempt that waited this long
/// for nothing is not slow but stuck, and the same request sent again is stuck the same way: a run waited three
/// attempts of 140 s each (7 minutes) on a request that no attempt ever answered, and then ended.
pub const SLOW_ATTEMPT: Duration = Duration::from_secs(30);

/// Runs a transport call up to [`MAX_HTTP_ATTEMPTS`] times ([`MAX_RATE_LIMIT_ATTEMPTS`] while it is rate-limited),
/// waiting [`retry_delay`] ([`rate_limit_delay`]) between tries while the error is retryable. `sleep` is how the
/// caller waits (so a test need not); `retry_after` reads the server's hint off the last error, and a rate limit's
/// own message is read when it gives none. Returns the last error when every attempt failed.
pub fn with_retries<T>(call: impl FnMut() -> Result<T, Error>, retry_after: impl Fn(&Error) -> Option<String>, sleep: impl FnMut(Duration)) -> Result<T, Error> {
    retry(None, call, retry_after, sleep)
}

/// [`with_retries`], except that an attempt which waited `slow` or longer before it failed is not tried again: the
/// error goes to the caller at once, who has something else to do about a request that nothing answers (another
/// model, the person). An attempt that failed fast (a dropped connection, a busy provider, a rate limit) is
/// tried again as before.
pub fn with_retries_unless_slow<T>(
    slow: Duration,
    call: impl FnMut() -> Result<T, Error>,
    retry_after: impl Fn(&Error) -> Option<String>,
    sleep: impl FnMut(Duration),
) -> Result<T, Error> {
    retry(Some(slow), call, retry_after, sleep)
}

fn retry<T>(
    slow: Option<Duration>,
    mut call: impl FnMut() -> Result<T, Error>,
    retry_after: impl Fn(&Error) -> Option<String>,
    mut sleep: impl FnMut(Duration),
) -> Result<T, Error> {
    let mut attempt = 0;
    loop {
        let started = Instant::now();
        match call() {
            Ok(value) => return Ok(value),
            Err(err) => {
                let limited = err.kind == ErrorKind::RateLimited;
                let allowed = if limited { MAX_RATE_LIMIT_ATTEMPTS } else { MAX_HTTP_ATTEMPTS };
                let waited_for_nothing = slow.is_some_and(|slow| started.elapsed() >= slow);
                if !retryable(&err) || attempt + 1 >= allowed || waited_for_nothing {
                    return Err(err);
                }
                let after = retry_after(&err).or_else(|| hinted(&err));
                sleep(if limited { rate_limit_delay(attempt, after.as_deref()) } else { retry_delay(attempt, after.as_deref()) });
                attempt += 1;
            }
        }
    }
}

/// How many times a step asks the model: the first try, then one repair of a reply that did not
/// parse.
pub const MAX_ASK_ATTEMPTS: usize = 2;

/// A model answer that parsed, with the raw text, what the attempts cost together, and the
/// calls made, for the trace.
#[derive(Clone, Debug)]
pub struct Answer {
    pub reply: Reply,
    pub content: String,
    pub usage: Usage,
    /// How many requests were sent (a repair makes two).
    pub attempts: u32,
    pub calls: Vec<Call>,
}

/// One request to the model, as it was sent and answered, for the trace.
#[derive(Clone, Debug)]
pub struct Call {
    pub messages: Vec<Sent>,
    /// Marks the second call, which tells the model its first answer was refused.
    pub repair: bool,
    pub started: SystemTime,
    pub response: Result<ModelResponse, Error>,
}

/// One message as it was sent, with its images counted rather than kept.
#[derive(Clone, Debug)]
pub struct Sent {
    pub role: Role,
    pub text: String,
    pub images: usize,
}

/// Why `ask` gave up. Each carries the calls made, for the trace.
#[derive(Debug)]
pub enum AskError {
    /// The model call itself failed; `recover` does not retry transport here, the client does.
    Model { error: Error, calls: Vec<Call> },
    /// The reply did not parse, even after a repair. Carries the last parse error and the cost
    /// so far, so the caller can still charge it.
    Reply { why: String, usage: Usage, calls: Vec<Call> },
}

fn sent(messages: &[Message]) -> Vec<Sent> {
    messages.iter().map(|m| Sent { role: m.role, text: m.text.clone(), images: m.images.len() }).collect()
}

/// Asks the model for one step and reads its reply. When the reply does not parse, the model is
/// asked once more, shown its own answer and told to send only the JSON; a reply cut off for
/// length is told to answer shorter. The repair call adds only its two messages, so the prompt
/// prefix stays cached. What comes back is under the harness's own names (`model::wire`); the calls, for the trace, are as
/// they were sent and answered.
pub fn ask(model: &(dyn Model + Send + Sync), mut messages: Vec<Message>, schema_name: &str, schema: Value) -> Result<Answer, AskError> {
    let mut usage = Usage::default();
    let mut last = String::new();
    let mut calls = Vec::new();
    for attempt in 0..MAX_ASK_ATTEMPTS {
        let started = SystemTime::now();
        let response = model.complete(ModelRequest { messages: messages.clone(), schema_name: schema_name.to_string(), schema: schema.clone() });
        calls.push(Call { messages: sent(&messages), repair: attempt > 0, started, response: response.clone() });
        let response = match response {
            Ok(response) => response,
            Err(error) => return Err(AskError::Model { error, calls }),
        };
        usage.add(response.usage);
        let answered = model::wire::read(&response.content);
        match model::parse_reply(&answered) {
            Ok(reply) => {
                // What the history keeps is the object the run acts on, not the whole text the model sent: the trace holds that.
                return Ok(Answer { reply, content: model::first_json_object(&answered).to_string(), usage, attempts: attempt as u32 + 1, calls });
            }
            Err(why) => {
                last = why.clone();
                if attempt + 1 == MAX_ASK_ATTEMPTS {
                    break;
                }
                let note = if response.finish_reason == "length" {
                    "That answer was cut off, so it was not valid JSON. Answer again, shorter, with only the JSON object.".to_string()
                } else {
                    format!("That answer was not accepted: {why}. Answer again with only the JSON object, and nothing else.")
                };
                messages.push(Message { role: Role::Assistant, text: response.content, ..Default::default() });
                messages.push(Message { role: Role::User, text: note, ..Default::default() });
            }
        }
    }
    Err(AskError::Reply { why: last, usage, calls })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ModelResponse;
    use serde_json::json;
    use std::sync::Mutex;

    struct Script {
        replies: Vec<&'static str>,
        seen: Mutex<Vec<String>>,
    }

    impl Model for Script {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            let mut seen = self.seen.lock().unwrap();
            let content = self.replies[seen.len().min(self.replies.len() - 1)].to_string();
            seen.push(request.messages.last().unwrap().text.clone());
            Ok(ModelResponse { content, usage: Usage { input_tokens: 10, cost: 0.001, ..Default::default() }, ..Default::default() })
        }
        fn name(&self) -> &str {
            "script"
        }
    }

    fn base() -> Vec<Message> {
        vec![Message { role: Role::User, text: "look".into(), ..Default::default() }]
    }

    #[test]
    fn a_bad_reply_is_repaired_once() {
        let model = Script { replies: vec!["sorry, I cannot do JSON", r#"{"status":"working","message":"ok","actions":[]}"#], seen: Mutex::new(Vec::new()) };
        let answer = ask(&model, base(), "step", json!({})).unwrap();
        assert_eq!(answer.reply.status, crate::run::Status::Working);
        assert_eq!(answer.attempts, 2);
        assert_eq!(answer.usage.input_tokens, 20);
        let seen = model.seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].contains("Answer again with only the JSON object"));
    }

    #[test]
    fn backoff_doubles_and_honours_retry_after() {
        assert_eq!(retry_delay(0, None), RETRY_BASE);
        assert_eq!(retry_delay(1, None), RETRY_BASE * 2);
        assert_eq!(retry_delay(10, None), MAX_RETRY_WAIT);
        assert_eq!(retry_delay(0, Some("2")), Duration::from_secs(2));
        assert_eq!(retry_delay(0, Some("999")), MAX_RETRY_WAIT);
    }

    #[test]
    fn a_rate_limit_is_retried_longer_and_waits_for_what_the_server_asked() {
        use std::cell::{Cell, RefCell};
        // Spread by a quarter either way, and capped.
        for attempt in 0..8 {
            let wait = rate_limit_delay(attempt, None);
            let plain = (Duration::from_secs(1) * 2u32.pow(attempt)).min(MAX_RATE_LIMIT_WAIT);
            assert!(wait >= plain * 3 / 4 && wait <= plain * 5 / 4, "attempt {attempt}: {wait:?} for {plain:?}");
        }
        assert!(rate_limit_delay(0, Some("10")) >= Duration::from_millis(7500));
        assert!(rate_limit_delay(0, Some("9999")) <= MAX_RATE_LIMIT_WAIT * 5 / 4);

        let tries: Cell<u32> = Cell::new(0);
        let waits: RefCell<Vec<Duration>> = RefCell::new(Vec::new());
        let limited = || -> Result<u32, Error> {
            tries.set(tries.get() + 1);
            Err(Error::new(ErrorKind::RateLimited, "the provider answered 429: slow down; retry-after 4"))
        };
        assert!(with_retries(limited, |_| None, |wait| waits.borrow_mut().push(wait)).is_err());
        assert_eq!(tries.get(), MAX_RATE_LIMIT_ATTEMPTS);
        assert_eq!(waits.borrow().len() as u32, MAX_RATE_LIMIT_ATTEMPTS - 1);
        // The message's own hint was read: four seconds, spread.
        assert!(waits.borrow().iter().all(|wait| *wait >= Duration::from_secs(3) && *wait <= Duration::from_secs(5)));
    }

    #[test]
    fn a_retryable_error_is_retried_a_bad_request_is_not() {
        use std::cell::Cell;
        let waited: Cell<u32> = Cell::new(0);
        let tries: Cell<u32> = Cell::new(0);
        let server_then_ok = || {
            let n = tries.get();
            tries.set(n + 1);
            if n < 1 { Err(Error::new(ErrorKind::Server, "502")) } else { Ok(n) }
        };
        let got = with_retries(server_then_ok, |_| None, |_| waited.set(waited.get() + 1));
        assert_eq!(got.unwrap(), 1);
        assert_eq!(waited.get(), 1);

        tries.set(0);
        let always_bad = || -> Result<u32, Error> {
            tries.set(tries.get() + 1);
            Err(Error::new(ErrorKind::BadRequest, "400"))
        };
        assert!(with_retries(always_bad, |_| None, |_| {}).is_err());
        assert_eq!(tries.get(), 1);
    }

    #[test]
    fn a_reply_with_more_after_it_is_remembered_as_its_first_object_and_the_trace_keeps_all_of_it() {
        // The object twice, with a stray tag between: the run acts on the first, and so the history keeps the first, or the
        // model reads its own debris back as the way it answers.
        const TWICE: &str = "{\"status\":\"working\",\"message\":\"ok\",\"actions\":[]} \n</STRAY>\n\n{\"status\":\"working\",\"message\":\"ok again\",\"actions\":[]}";
        let model = Script { replies: vec![TWICE], seen: Mutex::new(Vec::new()) };
        let answer = ask(&model, base(), "step", json!({})).unwrap();
        assert_eq!(answer.reply.message, "ok");
        assert_eq!(answer.content, r#"{"status":"working","message":"ok","actions":[]}"#);
        assert_eq!(answer.attempts, 1);
        assert_eq!(answer.calls[0].response.as_ref().unwrap().content, TWICE, "the trace shows what the model sent");
    }

    #[test]
    fn an_attempt_that_waited_long_for_nothing_is_not_sent_again_as_it_was_but_a_quick_failure_is() {
        use std::cell::Cell;
        let tries: Cell<u32> = Cell::new(0);
        let stuck = || -> Result<u32, Error> {
            tries.set(tries.get() + 1);
            std::thread::sleep(Duration::from_millis(30));
            Err(Error::new(ErrorKind::Transport, "read model response: timeout: global"))
        };
        let got = with_retries_unless_slow(Duration::from_millis(20), stuck, |_| None, |_| {});
        assert_eq!(got.unwrap_err().message, "read model response: timeout: global", "the caller gets the error itself");
        assert_eq!(tries.get(), 1, "a request that nothing answered would be answered the same way");

        tries.set(0);
        let dropped = || -> Result<u32, Error> {
            tries.set(tries.get() + 1);
            Err(Error::new(ErrorKind::Transport, "connection reset"))
        };
        assert!(with_retries_unless_slow(Duration::from_millis(20), dropped, |_| None, |_| {}).is_err());
        assert_eq!(tries.get(), MAX_HTTP_ATTEMPTS, "a dropped connection is tried again");

        // `with_retries` is what it was: it sends a slow failure again too.
        tries.set(0);
        assert!(with_retries(stuck, |_| None, |_| {}).is_err());
        assert_eq!(tries.get(), MAX_HTTP_ATTEMPTS);
    }

    #[test]
    fn two_bad_replies_give_up_but_keep_the_cost() {
        let model = Script { replies: vec!["nope", "still nope"], seen: Mutex::new(Vec::new()) };
        match ask(&model, base(), "step", json!({})) {
            Err(AskError::Reply { usage, .. }) => assert_eq!(usage.input_tokens, 20),
            other => panic!("expected a reply error, got {other:?}"),
        }
    }
}
