//! The decision model that routes a request and checks the screen (`sid_harness::ports::Decider`),
//! asked on the run's provider as the reference runner asks it: the router's call is sent again
//! when it is slow and given up at a deadline, and the checks are tried again after a failure.

use std::{
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Map, Value, json};
use crate::{
    change,
    meter::Meter,
    openrouter::{Transport, UreqTransport, settles_by_itself},
    ports::{Answer, Decider, Decision, Error, ErrorKind, Part, QuestionKind, Usage, Verdicts},
    recover,
};
use zeroize::Zeroizing;

const OPENROUTER_URL: &str = "https://openrouter.ai/api/alpha/decisions";
const OPENAI_URL: &str = "https://api.openai.com/v1/decisions";
/// TypeSafe's Jev on OpenRouter, and OpenAI's own on an OpenAI key.
const OPENROUTER_MODEL: &str = "~typesafe/jev-latest";
const OPENAI_MODEL: &str = "gpt-6-luna";
/// The longest side of a picture sent to the decision model, and the side it is made smaller to
/// when the provider names the picture as what it refuses.
const PICTURE_SIDE: u32 = 1200;
const SMALLER_PICTURE_SIDE: u32 = 1024;
const MAX_ERROR_TEXT: usize = 300;
/// How long one request of a check of the screen is waited for. A check answers in about a second; one that has
/// waited this long is not slow but stuck, and the run goes on without it (the harness turns its checks off after a
/// failure) in place of waiting out the transport's two minutes, as many times as it tries.
const CHECK_LIMIT: Duration = Duration::from_secs(30);

/// A second request is sent when the first has not answered by `hedge_after`, and the call is
/// given up at `deadline`.
#[derive(Clone, Copy)]
struct Bound {
    hedge_after: Duration,
    deadline: Duration,
}

const ROUTE_BOUND: Bound = Bound {
    hedge_after: Duration::from_millis(1_500),
    deadline: Duration::from_secs(4),
};

#[derive(Clone)]
pub struct Decisions {
    openrouter: bool,
    url: &'static str,
    bearer: Zeroizing<String>,
    model: String,
    transport: Arc<dyn Transport + Send + Sync>,
    bound: Option<Bound>,
    /// What the run that made the client counts its calls' cost on; none counts nothing.
    meter: Option<Meter>,
}

impl Decisions {
    /// A client of `model`, or of the provider's own decision model when it is empty, on a key
    /// of OpenRouter's (`openrouter`) or OpenAI's, sent as `bearer`.
    pub fn new(openrouter: bool, bearer: Zeroizing<String>, model: &str) -> Self {
        let model = model_id(model).unwrap_or(if openrouter {
            OPENROUTER_MODEL
        } else {
            OPENAI_MODEL
        });
        Self {
            openrouter,
            url: if openrouter {
                OPENROUTER_URL
            } else {
                OPENAI_URL
            },
            bearer,
            model: model.into(),
            transport: Arc::new(UreqTransport::with_timeout(CHECK_LIMIT)),
            bound: None,
            meter: None,
        }
    }

    /// The same client over a transport of a test's own.
    #[cfg(test)]
    pub(crate) fn over(mut self, transport: impl Transport + Send + Sync + 'static) -> Self {
        self.transport = Arc::new(transport);
        self
    }

    /// The same client, each answer's cost added to `meter` (`crate::meter`).
    pub fn metered(mut self, meter: Meter) -> Self {
        self.meter = Some(meter);
        self
    }

    /// The same client, its calls bounded as the router's are.
    pub fn routing(mut self) -> Self {
        // The transport gives a stuck request up a second after the deadline.
        self.transport = Arc::new(UreqTransport::with_timeout(
            ROUTE_BOUND.deadline + Duration::from_secs(1),
        ));
        self.bound = Some(ROUTE_BOUND);
        self
    }

    fn body(&self, decision: &Decision, side: u32) -> Value {
        let state: Vec<Value> = decision
            .state
            .iter()
            .map(|part| match (part, self.openrouter) {
                (Part::Text(text), true) => json!({"type": "text", "text": text}),
                (Part::Text(text), false) => json!({"type": "input_text", "text": text}),
                (Part::Image(url), true) => {
                    json!({"type": "image_url", "image_url": {"url": change::fitted(url, side)}})
                }
                (Part::Image(url), false) => {
                    json!({"type": "input_image", "image_url": change::fitted(url, side)})
                }
            })
            .collect();
        if self.openrouter {
            let mut questions = Map::new();
            for (key, question) in &decision.questions {
                questions.insert(
                    key.clone(),
                    match question.kind {
                        QuestionKind::YesNo => json!({"type": "noul", "instructions": question.instructions, "criteria": {"true": "yes", "false": "no"}}),
                        QuestionKind::Choice => json!({"type": "choice", "instructions": question.instructions, "criteria": question.options}),
                    },
                );
            }
            json!({"model": self.model, "state": state, "questions": questions})
        } else {
            let questions: Vec<Value> = decision
                .questions
                .iter()
                .map(|(key, question)| match question.kind {
                    QuestionKind::YesNo => json!({"type": "predicate", "name": key, "instructions": question.instructions}),
                    QuestionKind::Choice => json!({"type": "choice", "name": key, "instructions": question.instructions,
                        "choices": question.options.iter().map(|(value, description)| json!({"value": value, "description": description})).collect::<Vec<_>>()}),
                })
                .collect();
            json!({"model": self.model, "input": [{"role": "user", "content": state}], "questions": questions})
        }
    }

    /// One request body sent, bounded or with the retries a plain call has.
    fn send(&self, body: Vec<u8>) -> (Result<Verdicts, Error>, u32) {
        match self.bound {
            Some(bound) => self.hedged(bound, body),
            None => {
                let mut attempts = 0;
                let got = recover::with_retries_unless_slow(
                    recover::SLOW_ATTEMPT,
                    || {
                        attempts += 1;
                        self.one_try(&body)
                    },
                    |_| None,
                    thread::sleep,
                );
                (got, attempts)
            }
        }
    }

    fn one_try(&self, body: &[u8]) -> Result<Verdicts, Error> {
        let http = self.transport.post(self.url, &self.bearer, body)?;
        if !(200..300).contains(&http.status) {
            return Err(status_error(http.status, &http.body));
        }
        decode(self.openrouter, &self.model, &http.body)
    }

    /// One request, a second when the first is slow (or at once, when it failed in a way another
    /// try may mend), the first answer taken, and an error at the deadline.
    fn hedged(&self, bound: Bound, body: Vec<u8>) -> (Result<Verdicts, Error>, u32) {
        let (sent, got) = mpsc::channel();
        let body = Arc::new(body);
        let started = Instant::now();
        let launch = || {
            let (client, body, sent) = (self.clone(), body.clone(), sent.clone());
            thread::spawn(move || {
                let _ = sent.send(client.one_try(&body));
            });
        };
        launch();
        let mut launched = 1u32;
        let mut failed = 0u32;
        let mut last = None;
        loop {
            let elapsed = started.elapsed();
            if elapsed >= bound.deadline {
                let why = format!(
                    "the decision model did not answer within {} ms",
                    bound.deadline.as_millis()
                );
                return (
                    Err(last.unwrap_or_else(|| Error::new(ErrorKind::Transport, why))),
                    launched,
                );
            }
            let until_deadline = bound.deadline - elapsed;
            let wait = if launched < 2 {
                bound
                    .hedge_after
                    .saturating_sub(elapsed)
                    .min(until_deadline)
            } else {
                until_deadline
            };
            match got.recv_timeout(wait) {
                Ok(Ok(verdicts)) => return (Ok(verdicts), launched),
                Ok(Err(error)) => {
                    if !error.is_retryable() {
                        return (Err(error), launched);
                    }
                    failed += 1;
                    if launched < 2 {
                        last = Some(error);
                        launch();
                        launched += 1;
                    } else if failed >= launched {
                        return (Err(error), launched);
                    } else {
                        last = Some(error);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if launched < 2 && started.elapsed() >= bound.hedge_after {
                        launch();
                        launched += 1;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let lost = Error::new(ErrorKind::Transport, "the decision request was lost");
                    return (Err(last.unwrap_or(lost)), launched);
                }
            }
        }
    }
}

impl Decider for Decisions {
    fn name(&self) -> &str {
        &self.model
    }

    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let body = |side| {
            serde_json::to_vec(&self.body(&decision, side))
                .map_err(|error| Error::new(ErrorKind::BadRequest, error.to_string()))
        };
        let started = Instant::now();
        let (mut got, mut attempts) = self.send(body(PICTURE_SIDE)?);
        // A provider that refuses the picture is asked once more with a smaller one.
        if let Err(error) = &got
            && refuses_picture(error)
            && decision
                .state
                .iter()
                .any(|part| matches!(part, Part::Image(_)))
        {
            let (again, more) = self.send(body(SMALLER_PICTURE_SIDE)?);
            got = again;
            attempts += more;
        }
        got.map(|mut verdicts| {
            verdicts.latency = started.elapsed();
            verdicts.attempts = attempts;
            if let Some(meter) = &self.meter {
                meter.add(verdicts.usage);
            }
            verdicts
        })
    }
}

fn status_error(status: u16, payload: &str) -> Error {
    let message = serde_json::from_str::<Value>(payload)
        .ok()
        .and_then(|value| value["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let message: String = message.chars().take(MAX_ERROR_TEXT).collect();
    let kind = match status {
        429 => ErrorKind::RateLimited,
        402 if settles_by_itself(&message) => ErrorKind::RateLimited,
        // Given up for time by the provider: the same request may be answered.
        408 => ErrorKind::Transport,
        500..=599 => ErrorKind::Server,
        _ => ErrorKind::BadRequest,
    };
    Error::new(
        kind,
        format!("the decision model answered {status}: {message}"),
    )
}

fn refuses_picture(error: &Error) -> bool {
    error.kind == ErrorKind::BadRequest && error.message.to_lowercase().contains("image")
}

fn decode(openrouter: bool, model: &str, payload: &str) -> Result<Verdicts, Error> {
    let value: Value = serde_json::from_str(payload).map_err(|error| {
        Error::new(
            ErrorKind::Server,
            format!("the decision answer is not JSON: {error}"),
        )
    })?;
    let usage = &value["usage"];
    let mut verdicts = Verdicts {
        model: value["model"].as_str().unwrap_or(model).into(),
        usage: Usage {
            input_tokens: usage["input_tokens"].as_u64().unwrap_or(0),
            output_tokens: usage["output_tokens"].as_u64().unwrap_or(0),
            cached_tokens: usage["input_tokens_details"]["cached_tokens"]
                .as_u64()
                .unwrap_or(0),
            cost: usage["cost"].as_f64().unwrap_or(0.0),
            ..Usage::default()
        },
        ..Verdicts::default()
    };
    let answer = |value: &Value| {
        let mut answer = Answer {
            probability: value["noul"].as_f64().or(value["probability"].as_f64()),
            choice: value["choice"].as_str().map(str::to_owned),
            ..Answer::default()
        };
        if let Some(weights) = value["probabilities"].as_object() {
            answer.probabilities = weights
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_f64()?)))
                .collect();
        } else if let Some(weights) = value["probabilities"].as_array() {
            answer.probabilities = weights
                .iter()
                .filter_map(|weight| {
                    Some((
                        weight["value"].as_str()?.into(),
                        weight["probability"].as_f64()?,
                    ))
                })
                .collect();
        }
        answer
    };
    let missing = || Error::new(ErrorKind::Server, "the decision answer has no answers");
    verdicts.answers = if openrouter {
        value["answers"]
            .as_object()
            .ok_or_else(missing)?
            .iter()
            .map(|(key, value)| (key.clone(), answer(value)))
            .collect()
    } else {
        value["answers"]
            .as_array()
            .ok_or_else(missing)?
            .iter()
            // A question the model declined is left unanswered.
            .filter(|value| value["type"] != "refusal")
            .filter_map(|value| Some((value["name"].as_str()?.into(), answer(value))))
            .collect()
    };
    Ok(verdicts)
}

/// A model's name as the person wrote it, or none when it is empty (as `browser_core::model_id` reads it in the app).
fn model_id(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::openrouter::HttpResponse;

    use super::*;

    /// Answers each request with the next status and body, after its delay.
    struct Scripted(Mutex<Vec<(u16, u64)>>);

    impl Transport for Scripted {
        fn post(&self, _: &str, _: &str, _: &[u8]) -> Result<HttpResponse, Error> {
            let (status, delay) = self.0.lock().unwrap().remove(0);
            thread::sleep(Duration::from_millis(delay));
            Ok(HttpResponse {
                status,
                body: r#"{"answers":{"a":{"noul":0.9}}}"#.into(),
                retry_after: None,
            })
        }
    }

    fn client(script: &[(u16, u64)], hedge: u64, deadline: u64) -> Decisions {
        Decisions {
            openrouter: true,
            url: OPENROUTER_URL,
            bearer: Zeroizing::new("Bearer test".into()),
            model: "test".into(),
            transport: Arc::new(Scripted(Mutex::new(script.to_vec()))),
            bound: Some(Bound {
                hedge_after: Duration::from_millis(hedge),
                deadline: Duration::from_millis(deadline),
            }),
            meter: None,
        }
    }

    #[test]
    fn a_slow_or_failed_route_is_asked_again() {
        let (answer, attempts) = client(&[(200, 500), (200, 0)], 30, 2_000).send(Vec::new());
        assert_eq!(answer.unwrap().answers["a"].probability, Some(0.9));
        assert_eq!(attempts, 2);
        for passing in [503, 408] {
            let (answer, attempts) = client(&[(passing, 0), (200, 0)], 5_000, 10_000).send(Vec::new());
            assert!(answer.is_ok(), "{passing}");
            assert_eq!(attempts, 2);
        }
        let (answer, _) = client(&[(200, 600), (200, 600)], 10, 100).send(Vec::new());
        assert!(
            answer
                .unwrap_err()
                .message
                .contains("did not answer within 100 ms")
        );
        let (answer, attempts) = client(&[(400, 0)], 5_000, 10_000).send(Vec::new());
        assert!(answer.is_err());
        assert_eq!(attempts, 1);
    }
}
