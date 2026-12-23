//! The flight recorder: per step, what the model saw, was told, and answered, and what it cost.
//!
//! A run is written to disk when a trace folder is set, so it can be debugged without guessing:
//! the screenshot the model was shown, the same screenshot with every action drawn on it, what
//! the model was sent and answered, what the harness made of the answer, and how it went (time,
//! tokens, cost, errors). A folder of these is also a recorded run to replay against a change to
//! the harness. Typed secrets are never written. The folder holds the person's pages, so it stays
//! on this machine. The files, their names and their fields are those sid's `tracesum` reads,
//! so one tool sums a run of either.
//!
//! One folder per run, in the order the run's steps were asked (a retried step is its own
//! numbered entry, so a failure is never overwritten):
//!
//! ```text
//! session.json   the run's start: task, models, limits
//! system.txt     the standing prompt the model was given
//! NNN.jpg        the screenshot the model saw (NNN.surveyK.jpg for a survey's screens)
//! NNN.marked.jpg the same screenshot with each action's point drawn and numbered
//! NNN.page.txt   the page map the browser sent, as the model would read it in DOM mode
//! NNN.json       what the page reported, what the model decided, what was sent back
//! NNN.model.json every model call of the step: messages, raw answer, tokens, cost, time
//! timeline.txt   one line per entry, to read a run at a glance
//! closing.jpg    the screen the run ended on, looked at after the last actions of its final plan (a scroll to the line the
//!                answer was read from, a page left open); closing.json holds that page's address and title. Not there when
//!                the final plan had no actions: the last NNN.jpg is then the screen the run ended on.
//! ```

mod writer;
mod agent;
mod unsaid;

pub(crate) use unsaid::Unsaid;

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::action::{Action, Commit, Kind};
use crate::change;
use crate::mark;
use crate::memory;
use crate::model;
use crate::observe::{ActionResult, Focus, SurveyScreen, Viewport};
use crate::page::PageMap;
use crate::ports::{Error, ModelResponse, Role, Usage, Verdicts};
use crate::recover::Call;
use crate::run::{Agent, Config, Status, StopInfo};
use crate::session::Session;

/// Marks an entry the decision model answered, with no call to the driving model.
pub const SOURCE_CHECK: &str = "check";
/// Marks an entry that ended the run on a draft from a web search the page confirmed, with no
/// call to the driving model (`lookup.rs`).
pub const SOURCE_SEARCH: &str = "search";
/// The harness waited for a page that had drawn only its frame, with no model call.
pub const SOURCE_LOAD: &str = "load";
/// The harness sent on what the browser held back when the page changed under a batch, with no
/// model call.
pub const SOURCE_HELD: &str = "held";
/// The plan a page had when it was filled before was made again, with no call to the driving model
/// (`plans.rs`).
pub const SOURCE_REPLAY: &str = "replay";
/// The run waited for the person's answer to a question for a detail of theirs, or ended when none came,
/// with no model call (`gate::hold_for_answer`).
pub const SOURCE_ANSWER: &str = "answer";
/// The kind of a decision model's call, as the trace names it.
pub const KIND_DECISION: &str = "decision";
/// The kind of a call made beside the run to plan its milestones again (`replan.rs`).
pub const KIND_PLANNING: &str = "planning";
/// The most characters of an error, and of the message, one timeline line keeps.
const TIMELINE_ERROR_CHARS: usize = 160;
const TIMELINE_MESSAGE_CHARS: usize = 140;
/// A model call slower than this, in milliseconds, is a line in the log of where time went.
const SLOW_CALL_MS: i64 = 15_000;
/// A step is told of in that log when it took over twice the run's usual step and at least this long.
const SLOW_STEP_MS: i64 = 20_000;
/// The most a stream of lines (`Tracer::append`) grows to before it says it stopped.
pub const MAX_STREAM_BYTES: u64 = 5 * 1024 * 1024;

/// Writes runs to a folder, one folder per run.
#[derive(Clone, Debug)]
pub struct Tracer {
    dir: PathBuf,
}

/// One entry of the run (`NNN.json`).
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepTrace {
    pub seq: u32,
    pub step: u32,
    /// How the model saw the page on this step: `image` or `dom`.
    pub mode: crate::task::Mode,
    /// `check` when the decision model carried the plan on; empty when the driving model looked.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub survey_screens: usize,
    /// How many nodes the page map had, and how many of them controls; 0 without a map.
    pub page_nodes: usize,
    pub page_controls: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<CheckTrace>,
    pub at: String,
    /// When the harness got the look this entry answers, when the entry was written, and the
    /// time between: the harness's own time for the step, of which the model calls (their
    /// `startedAt` and `latencyMs`) are the part spent waiting on a provider.
    pub started_at: String,
    pub ended_at: String,
    pub duration_ms: i64,
    pub url: String,
    pub title: String,
    pub viewport: Viewport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<Focus>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The number of the tab the step was made on, when the run had more than one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ActionResult>,
    pub stale: u32,
    /// How many turns of the history were folded into lines to build this step's request, and how
    /// many stay in full after it. Every fold changes the prompt's prefix, so the provider's cache
    /// misses from the first changed message on.
    #[serde(skip_serializing_if = "is_zero")]
    pub folded_turns: usize,
    pub kept_turns: usize,
    pub observation: String,
    pub memo: String,
    pub status: Status,
    pub message: String,
    /// The answer in words, on the step that ends the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop: Option<StopInfo>,
    pub actions: Vec<TracedAction>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<String>,
    /// Why the step produced no answer (the model failed, the observation was refused).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    /// The run's model use up to and including this step.
    pub usage: Usage,
}

/// An action as the trace writes it: as the browser gets it, plus what the harness kept of it,
/// and a typed secret hidden.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TracedAction {
    #[serde(flatten)]
    pub action: Action,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(skip_serializing_if = "is_no_commit")]
    pub commit: Commit,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub check: String,
}

/// A check as the trace shows it.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckTrace {
    pub expect: String,
    pub matches: f64,
    #[serde(default)]
    pub contradicted: f64,
    pub blocked: f64,
    pub loading: f64,
    pub outcome: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    pub latency_ms: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}

/// One call of a step to a model.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCall {
    /// `decision` for a call to the decision model; empty for the driving model.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// Marks the second call, which tells the model its first answer was refused.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub repair: bool,
    pub messages: Vec<TracedMessage>,
    pub content: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub finish_reason: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// Who ran the model (`ModelResponse::provider`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provider: String,
    pub usage: Usage,
    pub latency_ms: i64,
    /// The history's estimated size when the request was built, against the size past which the
    /// history is compacted.
    #[serde(skip_serializing_if = "is_zero")]
    pub history_tokens: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub history_budget: usize,
    /// How many requests the call sent (a rate limit is retried).
    pub http_attempts: u32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    pub started_at: String,
}

/// One message sent to the model, with its images counted, not embedded.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TracedMessage {
    pub role: String,
    pub text: String,
    pub images: usize,
}

/// The run's start (`session.json`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTrace<'a> {
    pub started: String,
    pub start: StartTrace<'a>,
    pub model: &'a str,
    /// The model that solves human checks, empty when the driving model does.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub captcha_model: String,
    /// The decision model that checks the screen, empty when none does.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub screen_model: String,
    pub config: &'a Config,
}

/// What the run was asked to do.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartTrace<'a> {
    pub url: &'a str,
    pub goal: &'a str,
    pub survey: bool,
    /// How the model sees the page: `image` or `dom`.
    pub mode: crate::task::Mode,
    pub max_steps: u32,
}

impl ModelCall {
    /// A call to the driving model, as `recover::ask` made it.
    pub fn driving(call: &Call, history_tokens: usize, history_budget: usize) -> ModelCall {
        let mut out = ModelCall {
            repair: call.repair,
            messages: call.messages.iter().map(|sent| TracedMessage { role: role_name(sent.role).to_string(), text: sent.text.clone(), images: sent.images }).collect(),
            history_tokens,
            history_budget,
            http_attempts: 1,
            started_at: rfc3339(call.started),
            ..Default::default()
        };
        match &call.response {
            Ok(response) => {
                out.content = response.content.clone();
                out.finish_reason = response.finish_reason.clone();
                out.model = response.model.clone();
                out.provider = response.provider.clone();
                out.usage = response.usage;
                out.latency_ms = response.latency.as_millis() as i64;
                out.http_attempts = response.attempts.max(1);
            }
            Err(error) => {
                out.error = error.to_string();
                // A call that failed has no answer to carry its time, and the trace is made as it ends: what it waited is the time since it
                // began. Left at 0, a call that waited 180 s for nothing read as no time in the model (`stalls.jsonl`), and the step's gap as unexplained.
                out.latency_ms = call.started.elapsed().unwrap_or_default().as_millis() as i64;
            }
        }
        out
    }

    /// A call to the decision model: what it was asked, in a line, and what it answered.
    pub fn decision(prompt: &str, answered: Result<&Verdicts, &Error>, started: SystemTime) -> ModelCall {
        let mut out = ModelCall {
            kind: KIND_DECISION.to_string(),
            messages: vec![TracedMessage { role: "state".to_string(), text: prompt.to_string(), images: 1 }],
            http_attempts: 1,
            started_at: rfc3339(started),
            ..Default::default()
        };
        match answered {
            Ok(verdicts) => {
                out.content = serde_json::to_string(&verdicts.answers).unwrap_or_default();
                out.model = verdicts.model.clone();
                out.usage = verdicts.usage;
                out.latency_ms = verdicts.latency.as_millis() as i64;
            }
            Err(error) => out.error = error.to_string(),
        }
        if out.latency_ms == 0 {
            out.latency_ms = started.elapsed().unwrap_or_default().as_millis() as i64;
        }
        out
    }

    /// A call to the planning model made beside the run: what it was asked, whole, and what it answered.
    pub fn planning(prompt: &str, answered: Result<&ModelResponse, &Error>, started: SystemTime) -> ModelCall {
        let mut out = ModelCall {
            kind: KIND_PLANNING.to_string(),
            messages: vec![TracedMessage { role: "user".to_string(), text: prompt.to_string(), images: 0 }],
            http_attempts: 1,
            started_at: rfc3339(started),
            ..Default::default()
        };
        match answered {
            Ok(response) => {
                out.content = response.content.clone();
                out.finish_reason = response.finish_reason.clone();
                out.model = response.model.clone();
                out.provider = response.provider.clone();
                out.usage = response.usage;
                out.latency_ms = response.latency.as_millis() as i64;
                out.http_attempts = response.attempts.max(1);
            }
            Err(error) => out.error = error.to_string(),
        }
        out
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

/// The actions as the trace writes them: a typed secret is hidden.
pub fn traced_actions(actions: &[Action]) -> Vec<TracedAction> {
    actions
        .iter()
        .map(|action| {
            let mut copy = action.clone();
            if let Kind::Type { text, secret: true, .. } = &mut copy.kind {
                *text = format!("[{} secret characters]", text.chars().count());
            }
            TracedAction { label: action.label.clone(), commit: action.commit, check: action.check.clone(), action: copy }
        })
        .collect()
}

/// One line of the timeline for an entry.
fn timeline_line(entry: &StepTrace, actions: &[Action], calls: &[ModelCall]) -> String {
    let latency: i64 = calls.iter().map(|call| call.latency_ms).sum();
    let status = match &entry.check {
        Some(check) => format!("check:{}", check.outcome),
        None => serde_json::to_value(entry.status).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
    };
    let mut line = format!("{:03} step {} {:<14} {:5}ms ${:.4}", entry.seq, entry.step, status, latency, entry.usage.cost);
    // Model time against the harness's whole time for the step, and when it began.
    line.push_str(&format!(" server={}ms at={}", entry.duration_ms, clock_of(&entry.started_at)));
    if let Some(check) = &entry.check {
        line.push_str(&format!(" match={:.2} blocked={:.2} loading={:.2}", check.matches, check.blocked, check.loading));
    }
    if entry.stale > 0 {
        line.push_str(&format!(" stale={}", entry.stale));
    }
    if entry.folded_turns > 0 {
        line.push_str(&format!(" folded={}", entry.folded_turns));
    }
    if !entry.error.is_empty() {
        line.push_str(&format!(" ERROR: {}", model::clip_text(&entry.error, TIMELINE_ERROR_CHARS)));
    }
    line.push_str(&format!(" | {}", model::clip_text(&entry.message, TIMELINE_MESSAGE_CHARS)));
    if let Some(answer) = &entry.answer {
        // The answer's lines on the timeline's one line.
        line.push_str(&format!(" | ANSWER: {}", model::clip_text(&answer.split_whitespace().collect::<Vec<_>>().join(" "), TIMELINE_MESSAGE_CHARS)));
    }
    if !actions.is_empty() {
        line.push_str(&format!(" | {}", actions.iter().map(memory::describe).collect::<Vec<_>>().join("; ")));
    }
    if !entry.dropped.is_empty() {
        line.push_str(&format!(" | DROPPED: {}", entry.dropped.join("; ")));
    }
    // A check of the decision model that was not made is said on the line: a run whose end was not checked looks like one whose
    // end was, when the line says nothing (the call and its error are in NNN.model.json).
    for call in calls.iter().filter(|call| call.kind == KIND_DECISION && !call.error.is_empty()) {
        let what = call.messages.first().map(|message| message.text.as_str()).unwrap_or("a check");
        line.push_str(&format!(" | CHECK NOT MADE: {}: {}", model::clip_text(what, 80), model::clip_text(&call.error, TIMELINE_ERROR_CHARS)));
    }
    line
}

/// The time of day of an RFC 3339 stamp, as `15:04:05.000`.
fn clock_of(stamp: &str) -> &str {
    stamp.get(11..23).unwrap_or(stamp)
}

/// A time as RFC 3339 in UTC, to the millisecond: `2026-10-22T12:34:56.789Z`.
pub fn rfc3339(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs() as i64;
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3600, rem % 3600 / 60, rem % 60, since.subsec_millis())
}

/// The proleptic Gregorian date of a day count since 1970-01-01 (H. Hinnant's civil-from-days).
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn is_no_commit(commit: &Commit) -> bool {
    *commit == Commit::None
}

#[cfg(test)]
mod tests;
