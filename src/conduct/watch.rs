//! A model of the harness, watched while it is asked. `Agent::step` holds the run still until the model
//! answers, and a model that does not answer (a provider that never finishes, a program that is slow to start)
//! left the panel looking asleep for minutes: its last line said what the run had done before, Stop was not
//! heard until the call came back, and the end was a bare error. This gives the person the time the call is
//! taking, hears Stop at once, and says in words what went wrong.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use crate::{
    mission::{Teller, Told},
    ports::{Error, ErrorKind, Model, ModelRequest, ModelResponse},
    run::StepError,
    words::{phrase, t},
};

/// How often a call that is waited for is looked at, for a Stop.
const POLL: Duration = Duration::from_millis(200);
/// How long a call takes before the panel says it is slow. A model answers in seconds.
const SLOW_AFTER: Duration = Duration::from_secs(8);
/// How often the panel is told the time a slow call has taken so far.
const TICK: Duration = Duration::from_secs(2);
/// The most characters of a provider's own words that are put before the person.
const MAX_WORDS: usize = 300;

/// Where the watching is told to, and what stops it.
#[derive(Clone)]
pub struct Watch {
    pub teller: Teller,
    pub cancelled: Arc<AtomicBool>,
    /// What the platform runs on each call's own thread before the call, given the run's stop: Sid's desktop stops a
    /// plan's program with it.
    pub on_call: Option<fn(Arc<AtomicBool>)>,
}

/// A model that is asked on a thread of its own, so that the run can say how long it takes and hear a Stop.
pub struct Watched {
    inner: Arc<dyn Model + Send + Sync>,
    name: String,
    watch: Watch,
    slow_after: Duration,
    tick: Duration,
    poll: Duration,
}

impl Watched {
    pub fn new(inner: impl Model + Send + Sync + 'static, watch: &Watch) -> Self {
        Self {
            name: inner.name().to_owned(),
            inner: Arc::new(inner),
            watch: watch.clone(),
            slow_after: SLOW_AFTER,
            tick: TICK,
            poll: POLL,
        }
    }

    fn stopped(&self) -> bool {
        self.watch.cancelled.load(Ordering::Acquire)
    }

    fn status(&self, status: Option<String>) {
        self.watch.teller.tell(Told::Status(status));
    }

    /// Says that a call failed, in words, with the provider's own as the detail.
    fn failed(&self, error: &Error) {
        self.watch.teller.tell(Told::Note {
            text: failure(&self.name, error),
            detail: clipped(&error.message),
        });
    }
}

impl Model for Watched {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        if self.stopped() {
            return Err(stopped());
        }
        let (answer, reply) = mpsc::channel();
        let inner = Arc::clone(&self.inner);
        let stop = Arc::clone(&self.watch.cancelled);
        let on_call = self.watch.on_call;
        thread::Builder::new()
            .name("sid-model-call".into())
            .spawn(move || {
                // A Stop ends the call's program too, and the place it held among the calls that
                // run at once, not only the run's wait for it.
                if let Some(on_call) = on_call {
                    on_call(stop);
                }
                let _ = answer.send(inner.complete(request));
            })
            .map_err(|error| {
                Error::new(
                    ErrorKind::Other,
                    format!("a thread for the model call could not be started: {error}"),
                )
            })?;
        let started = Instant::now();
        let mut shown = false;
        let mut told = Duration::ZERO;
        let outcome = loop {
            match reply.recv_timeout(self.poll) {
                Ok(outcome) => break outcome,
                Err(RecvTimeoutError::Timeout) => {
                    // The run does not wait for the call: a plan's program is killed on its thread
                    // (`stop_calls_with`), and a key's request ends unread.
                    if self.stopped() {
                        if shown {
                            self.status(None);
                        }
                        return Err(stopped());
                    }
                    let waited = started.elapsed();
                    if waited >= self.slow_after && (!shown || waited - told >= self.tick) {
                        shown = true;
                        told = waited;
                        self.status(Some(phrase(
                            "Waiting for {} · {} s",
                            &[&self.name, &waited.as_secs()],
                        )));
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    break Err(Error::new(
                        ErrorKind::Transport,
                        "the model call ended without an answer",
                    ));
                }
            }
        };
        if shown {
            self.status(None);
        }
        if let Err(error) = &outcome {
            self.failed(error);
        }
        outcome
    }

    /// What is handed on as it comes cannot leave the thread that asked for it, so this call is asked as it is.
    fn complete_streaming(
        &self,
        request: ModelRequest,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<ModelResponse, Error> {
        self.inner.complete_streaming(request, on_text)
    }

    fn name(&self) -> &str {
        &self.name
    }
}

/// What a run says when it was stopped, as every other place of it says it.
const STOPPED: &str = "Stopped.";

/// What a call that was stopped says. The run that stopped it is not told as failed.
fn stopped() -> Error {
    Error::new(ErrorKind::Other, STOPPED)
}

fn clipped(words: &str) -> String {
    match words.trim().char_indices().nth(MAX_WORDS) {
        Some((end, _)) => format!("{}…", &words.trim()[..end]),
        None => words.trim().to_owned(),
    }
}

/// Whether the program of a plan gave up waiting for its answer (`subscription::process`).
fn program_gave_up(error: &Error) -> bool {
    error.kind == ErrorKind::Transport && error.message.contains("did not answer within")
}

/// The line that says a model failed, as the panel shows it: what went wrong, and what it was.
fn failure(model: &str, error: &Error) -> String {
    if error.timed_out() || program_gave_up(error) {
        return phrase("{} did not answer in time.", &[&model]);
    }
    match error.kind {
        ErrorKind::Transport => phrase("{} could not be reached. Check the network.", &[&model]),
        ErrorKind::RateLimited => phrase("The provider of {} asked Sid to slow down.", &[&model]),
        ErrorKind::Server => phrase("The provider of {} failed on its side.", &[&model]),
        ErrorKind::ContextWindow => phrase("The conversation is too long for {}.", &[&model]),
        ErrorKind::BadRequest | ErrorKind::Browser | ErrorKind::Other => phrase(
            "{} could not answer: {}",
            &[&model, &clipped(&error.message)],
        ),
    }
}

/// What the person is told when a run ends because its model failed: what happened, and what they can do.
pub fn run_failure(error: &StepError) -> String {
    let (said, detail) = match error {
        // A run the person stopped while a model was waited for ends as any stopped run does.
        StepError::Model(error) if error.message == STOPPED => return STOPPED.to_owned(),
        StepError::Model(error) if error.timed_out() || program_gave_up(error) => (
            t("The model did not answer in time, so the run stopped. The page is as the run left it: ask again to go on, or choose another model in Settings.")
                .to_owned(),
            error.message.clone(),
        ),
        StepError::Model(error) if error.kind == ErrorKind::Transport => (
            t("The model could not be reached, so the run stopped. Check the network, then ask again to go on.")
                .to_owned(),
            error.message.clone(),
        ),
        StepError::Model(error) if error.kind == ErrorKind::RateLimited => (
            t("The model's provider is limiting requests, so the run stopped. Wait a little, then ask again to go on.")
                .to_owned(),
            error.message.clone(),
        ),
        StepError::Reply(why) => (
            t("The model's answer could not be read, so the run stopped. Ask again to go on, or choose another model in Settings.")
                .to_owned(),
            why.clone(),
        ),
        other => return other.to_string(),
    };
    format!("{said} ({})", clipped(&detail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    /// A model that takes `wait` to answer with `answer`.
    struct Takes {
        wait: Duration,
        answer: Result<String, Error>,
    }

    impl Model for Takes {
        fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
            thread::sleep(self.wait);
            self.answer.clone().map(|content| ModelResponse {
                content,
                ..ModelResponse::default()
            })
        }
        fn name(&self) -> &str {
            "takes"
        }
    }

    fn watching() -> (Watch, Receiver<Told>) {
        let (events, seen) = mpsc::channel();
        (
            Watch {
                teller: Teller::new(move |told| {
                    let _ = events.send(told);
                }),
                cancelled: Arc::new(AtomicBool::new(false)),
                on_call: None,
            },
            seen,
        )
    }

    fn quick(model: Takes, watch: &Watch) -> Watched {
        Watched {
            slow_after: Duration::from_millis(30),
            tick: Duration::from_millis(30),
            poll: Duration::from_millis(5),
            ..Watched::new(model, watch)
        }
    }

    fn told(seen: &Receiver<Told>) -> Vec<Told> {
        seen.try_iter().collect()
    }

    #[test]
    fn a_call_that_answers_at_once_passes_through_and_says_nothing() {
        let (watch, seen) = watching();
        let model = quick(
            Takes {
                wait: Duration::ZERO,
                answer: Ok("{}".into()),
            },
            &watch,
        );
        assert_eq!(
            model.complete(ModelRequest::default()).unwrap().content,
            "{}"
        );
        assert_eq!(model.name(), "takes");
        assert!(told(&seen).is_empty());
    }

    #[test]
    fn a_slow_call_is_told_with_its_seconds_and_the_telling_ends_with_it() {
        let (watch, seen) = watching();
        let model = quick(
            Takes {
                wait: Duration::from_millis(150),
                answer: Ok("{}".into()),
            },
            &watch,
        );
        assert!(model.complete(ModelRequest::default()).is_ok());
        let events = told(&seen);
        let statuses: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Told::Status(status) => Some(status.clone()),
                _ => None,
            })
            .collect();
        assert!(
            statuses.len() >= 3,
            "told once, then again as it goes on, then no more: {statuses:?}"
        );
        assert!(
            statuses[0]
                .as_deref()
                .is_some_and(|said| said.contains("takes"))
        );
        assert_eq!(statuses.last(), Some(&None), "the wait is over");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Told::Note { .. })),
            "an answer is no failure"
        );
    }

    #[test]
    fn a_stop_is_heard_at_once_and_not_after_the_call() {
        let (watch, seen) = watching();
        let model = quick(
            Takes {
                wait: Duration::from_secs(5),
                answer: Ok("{}".into()),
            },
            &watch,
        );
        let cancelled = watch.cancelled.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            cancelled.store(true, Ordering::Release);
        });
        let started = Instant::now();
        let error = model.complete(ModelRequest::default()).unwrap_err();
        assert_eq!(error.message, "Stopped.");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        let events = told(&seen);
        assert_eq!(
            events.iter().rev().find_map(|event| match event {
                Told::Status(status) => Some(status.clone()),
                _ => None,
            }),
            Some(None),
            "the header does not go on saying that the model is waited for"
        );
        // A call asked after the stop is not sent at all.
        assert_eq!(
            model.complete(ModelRequest::default()).unwrap_err().message,
            "Stopped."
        );
    }

    #[test]
    fn a_call_that_failed_is_said_in_words_and_passed_on_as_it_was() {
        let (watch, seen) = watching();
        let timed_out = Error::new(ErrorKind::Transport, "read model response: timeout: global");
        let model = quick(
            Takes {
                wait: Duration::ZERO,
                answer: Err(timed_out.clone()),
            },
            &watch,
        );
        assert_eq!(
            model.complete(ModelRequest::default()).unwrap_err(),
            timed_out
        );
        let notes: Vec<_> = told(&seen)
            .into_iter()
            .filter_map(|event| match event {
                Told::Note { text, detail } => Some((text, detail)),
                _ => None,
            })
            .collect();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].0.contains("takes") && notes[0].0.contains("in time"));
        assert_eq!(notes[0].1, "read model response: timeout: global");
    }

    #[test]
    fn each_failure_is_said_as_what_it_was() {
        let said = |kind, message: &str| failure("m", &Error::new(kind, message));
        assert!(said(ErrorKind::Transport, "call model: timeout: global").contains("in time"));
        assert!(
            said(
                ErrorKind::Transport,
                "Claude Code: it did not answer within 180 seconds."
            )
            .contains("in time")
        );
        assert!(said(ErrorKind::Transport, "call model: connection reset").contains("network"));
        assert!(said(ErrorKind::RateLimited, "429").contains("slow down"));
        assert!(said(ErrorKind::Server, "502").contains("failed on its side"));
        assert!(said(ErrorKind::ContextWindow, "too long").contains("too long"));
        assert!(
            said(
                ErrorKind::BadRequest,
                "Your Claude plan has reached a limit"
            )
            .contains("plan has reached a limit")
        );
    }

    #[test]
    fn a_run_that_ended_on_its_model_is_told_what_to_do() {
        let timed_out = StepError::Model(Error::new(
            ErrorKind::Transport,
            "read model response: timeout: global",
        ));
        let said = run_failure(&timed_out);
        assert!(
            said.contains("did not answer in time") && said.contains("ask again"),
            "{said}"
        );
        assert!(
            said.ends_with("(read model response: timeout: global)"),
            "{said}"
        );
        assert!(run_failure(&StepError::Reply("not JSON".into())).contains("could not be read"));
        // A run the person stopped while the model was waited for ends as any stopped run does.
        assert_eq!(run_failure(&StepError::Model(stopped())), "Stopped.");
        // What is not the model's is told as it always was.
        assert_eq!(
            run_failure(&StepError::SessionOver),
            StepError::SessionOver.to_string()
        );
    }
}
