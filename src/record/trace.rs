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
                out.usage = response.usage;
                out.latency_ms = response.latency.as_millis() as i64;
                out.http_attempts = response.attempts.max(1);
            }
            Err(error) => out.error = error.to_string(),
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

impl Tracer {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Tracer { dir: dir.into() }
    }

    /// The run's folder, made if it is not there.
    fn folder(&self, id: &str) -> Result<PathBuf, String> {
        let dir = self.dir.join(id);
        fs::create_dir_all(&dir).map_err(|e| format!("make trace folder: {e}"))?;
        Ok(dir)
    }

    /// Writes files into the run's folder.
    fn write_files(&self, id: &str, files: &[(String, Vec<u8>)]) -> Result<(), String> {
        let dir = self.folder(id)?;
        for (name, data) in files {
            fs::write(dir.join(name), data).map_err(|e| format!("write {name}: {e}"))?;
        }
        Ok(())
    }

    /// Writes the run's state (`state.json`) whole or not at all: a run stopped in the middle of
    /// the write leaves the state of the step before, never half of one.
    pub fn write_state(&self, id: &str, json: &[u8]) -> Result<(), String> {
        let dir = self.folder(id)?;
        let tmp = dir.join("state.json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("write state: {e}"))?;
        fs::rename(&tmp, dir.join("state.json")).map_err(|e| format!("keep state: {e}"))
    }

    /// Appends one line to a stream of the run's folder (`checks.jsonl`, `events.jsonl`, `frames.jsonl`,
    /// `stalls.jsonl`), when it happens and never rewritten, so a run the watchdog kills keeps what it wrote.
    /// Each line is one JSON object with its time, `t`. A stream stops at `MAX_STREAM_BYTES` with one last line
    /// that says so.
    pub fn append(&self, id: &str, stream: &str, line: &serde_json::Value) -> Result<(), String> {
        let dir = self.folder(id)?;
        let path = dir.join(stream);
        let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let mut object = match line {
            serde_json::Value::Object(map) => map.clone(),
            other => {
                let mut map = serde_json::Map::new();
                map.insert("value".to_string(), other.clone());
                map
            }
        };
        if size >= MAX_STREAM_BYTES {
            // Said once, that the stream stopped; a marker file remembers that it was said.
            let marker = dir.join(format!("{stream}.stopped"));
            if fs::OpenOptions::new().write(true).create_new(true).open(&marker).is_err() {
                return Ok(());
            }
            object.clear();
            object.insert("truncated".to_string(), serde_json::Value::Bool(true));
        }
        object.insert("t".to_string(), serde_json::Value::String(rfc3339(SystemTime::now())));
        let mut text = serde_json::to_string(&serde_json::Value::Object(object)).map_err(|e| format!("encode {stream}: {e}"))?;
        text.push('\n');
        let mut file = fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| format!("open {stream}: {e}"))?;
        file.write_all(text.as_bytes()).map_err(|e| format!("write {stream}: {e}"))
    }

    /// Writes the run's start and the prompt the model is given.
    pub fn record_session(&self, id: &str, system: &str, info: &SessionTrace<'_>) -> Result<(), String> {
        let session = serde_json::to_vec_pretty(info).map_err(|e| format!("encode session.json: {e}"))?;
        self.write_files(id, &[("system.txt".to_string(), system.as_bytes().to_vec()), ("session.json".to_string(), session)])
    }

    /// Writes the screen a run ended on: the picture (`closing.jpg`) and the page's address and title (`closing.json`).
    pub fn record_closing(&self, id: &str, screenshot: &str, url: &str, title: &str) -> Result<(), String> {
        let raw = change::decode_data_url(screenshot)?;
        let extension = if screenshot.split(',').next().is_some_and(|head| head.contains("png")) { "png" } else { "jpg" };
        let page = serde_json::json!({"url": url, "title": title, "at": rfc3339(SystemTime::now())});
        let page = serde_json::to_vec_pretty(&page).map_err(|e| format!("encode closing.json: {e}"))?;
        self.write_files(id, &[(format!("closing.{extension}"), raw), ("closing.json".to_string(), page)])
    }

    /// Writes one of the pictures of the screens a run brought into view at its end (`closing-N.jpg`), N from 1.
    pub fn record_closing_frame(&self, id: &str, n: usize, screenshot: &str) -> Result<(), String> {
        let raw = change::decode_data_url(screenshot)?;
        let extension = if screenshot.split(',').next().is_some_and(|head| head.contains("png")) { "png" } else { "jpg" };
        self.write_files(id, &[(format!("closing-{n}.{extension}"), raw)])
    }

    /// Writes one entry: what the page reported and the model decided, every model call, the
    /// screenshot and the same screenshot with each action drawn on it (a survey's screens
    /// likewise), and a line of the timeline. `actions` are the entry's actions as sent.
    pub fn record(&self, id: &str, entry: &StepTrace, screenshot: &str, survey: &[SurveyScreen], page: Option<(&PageMap, &Viewport)>, actions: &[Action], calls: &[ModelCall]) -> Result<(), String> {
        let name = format!("{:03}", entry.seq);
        let mut files = vec![(format!("{name}.json"), serde_json::to_vec_pretty(entry).map_err(|e| format!("encode entry: {e}"))?)];
        if let Some((map, viewport)) = page {
            files.push((format!("{name}.page.txt"), map.text(viewport).into_bytes()));
        }
        if !calls.is_empty() {
            files.push((format!("{name}.model.json"), serde_json::to_vec_pretty(calls).map_err(|e| format!("encode calls: {e}"))?));
        }
        // The answer whole, in a file of its own: the timeline clips it, and whoever judges the run reads all of it.
        if let Some(answer) = entry.answer.as_deref().filter(|answer| !answer.trim().is_empty()) {
            files.push(("answer.txt".to_string(), answer.as_bytes().to_vec()));
        }
        if let Some(comma) = screenshot.find(',') {
            let extension = if screenshot[..comma].contains("png") { "png" } else { "jpg" };
            if let Ok(raw) = change::decode_data_url(screenshot) {
                files.push((format!("{name}.{extension}"), raw));
            }
            if actions.iter().any(|a| a.point().is_some())
                && let Ok(marked) = mark::mark_screenshot(screenshot, actions)
                && let Ok(raw) = change::decode_data_url(&marked)
            {
                files.push((format!("{name}.marked.jpg"), raw));
            }
        }
        for (i, screen) in survey.iter().enumerate() {
            let Ok(raw) = change::decode_data_url(&screen.screenshot) else { continue };
            let stem = format!("{name}.survey{}", i + 1);
            files.push((format!("{stem}.jpg"), raw));
            let here: Vec<Action> = actions.iter().filter(|a| a.scroll_to == Some(screen.scroll_y)).cloned().collect();
            if here.iter().any(|a| a.point().is_some())
                && let Ok(marked) = mark::mark_screenshot(&screen.screenshot, &here)
                && let Ok(raw) = change::decode_data_url(&marked)
            {
                files.push((format!("{stem}.marked.jpg"), raw));
            }
        }
        self.write_files(id, &files)?;
        let dir = self.folder(id)?;
        let mut timeline = fs::OpenOptions::new().append(true).create(true).open(dir.join("timeline.txt")).map_err(|e| format!("open timeline: {e}"))?;
        writeln!(timeline, "{}", timeline_line(entry, actions, calls)).map_err(|e| format!("write timeline: {e}"))
    }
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

impl Agent {
    /// Writes every step of every run to a folder under `dir`, one folder per run.
    pub fn with_trace_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.trace = Some(Tracer::new(dir));
        self
    }

    /// Keeps the picture of the screen the run ended on, looked at after the last actions of its final plan (`closing.jpg`).
    /// The pictures of the steps are what the model saw, which is the screen before those actions: without this one the screen
    /// the person is left with is in no picture of the run. A trace that cannot be written never stops the run.
    pub fn record_closing(&self, id: &str, screenshot: &str, url: &str, title: &str) {
        let Some(tracer) = &self.trace else { return };
        let _ = tracer.record_closing(id, screenshot, url, title);
    }

    /// Keeps the picture of one of the screens the run brought into view at its end, for the lines its answer was read from.
    pub fn record_closing_frame(&self, id: &str, n: usize, screenshot: &str) {
        let Some(tracer) = &self.trace else { return };
        let _ = tracer.record_closing_frame(id, n, screenshot);
    }

    /// Writes the run's state, so a run the app lost can be taken up again (`state.rs`): after
    /// every entry of the trace, and when the person writes, since their words are part of it.
    pub(crate) fn save_state(&self, s: &Session) {
        let Some(tracer) = &self.trace else { return };
        if let Ok(json) = serde_json::to_vec(&crate::state::RunState::of(s, &s.page_url, &s.page_title)) {
            let _ = tracer.write_state(&s.id, &json);
        }
    }

    /// Writes one entry of the run to the trace, with the decision model's calls made since the
    /// last entry before the step's own. A trace that cannot be written never stops the run.
    pub(crate) fn record(&self, s: &mut Session, mut entry: StepTrace, screenshot: &str, survey: &[SurveyScreen], page: Option<&PageMap>, actions: &[Action], calls: Vec<ModelCall>) {
        let mut all = std::mem::take(&mut s.pending_calls);
        all.extend(calls);
        entry.folded_turns = std::mem::take(&mut s.folded_now);
        s.folds_total += entry.folded_turns;
        entry.kept_turns = s.memory.len();
        let Some(tracer) = &self.trace else { return };
        if let Some(map) = page {
            entry.page_nodes = map.nodes.len();
            entry.page_controls = map.controls();
        }
        let now = SystemTime::now();
        entry.started_at = rfc3339(s.step_started);
        entry.ended_at = rfc3339(now);
        entry.duration_ms = now.duration_since(s.step_started).unwrap_or_default().as_millis() as i64;
        // Where time went that was not the model's thinking, in a log of its own (`stalls.jsonl`): a model call that was slow or retried,
        // and a step that took over twice what the run's steps usually take.
        for call in all.iter().filter(|call| call.latency_ms > SLOW_CALL_MS || call.http_attempts > 1) {
            self.log_stream(s, crate::ask::STREAM_STALLS, serde_json::json!({"kind": "model_call", "model": call.model, "call": call.kind, "ms": call.latency_ms, "attempts": call.http_attempts}));
        }
        let usual = {
            let mut earlier = s.step_ms.clone();
            earlier.sort_unstable();
            (earlier.len() >= 3).then(|| earlier[earlier.len() / 2])
        };
        if let Some(usual) = usual.filter(|usual| entry.duration_ms > (*usual * 2).max(SLOW_STEP_MS)) {
            let model: i64 = all.iter().map(|call| call.latency_ms).sum();
            let acting: i64 = entry.results.iter().map(|result| result.ms as i64).sum();
            self.log_stream(s, crate::ask::STREAM_STALLS, serde_json::json!({"kind": "step_gap", "ms": entry.duration_ms, "usualMs": usual, "modelMs": model, "actMs": acting}));
        }
        s.step_ms.push(entry.duration_ms);
        // What the harness did not send, and why, one event each (`events.jsonl`).
        for line in &entry.dropped {
            self.log_event(s, "dropped", serde_json::json!({"detail": crate::ask::clip(line, 300)}));
        }
        if entry.stale > 0 {
            self.log_event(s, "stale", serde_json::json!({"count": entry.stale}));
        }
        entry.actions = traced_actions(actions);
        // A write that fails is the operator's to notice from the folder; the run goes on.
        let viewport = entry.viewport;
        let _ = tracer.record(&s.id, &entry, screenshot, survey, page.map(|map| (map, &viewport)), actions, &all);
        s.page_url = entry.url.clone();
        s.page_title = entry.title.clone();
        self.save_state(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    use crate::task::Task;
    use crate::testing::{Replying, Sure, look};
    use crate::verify::ASK_MATCHES;

    #[test]
    fn the_screen_a_run_ended_on_is_kept_beside_its_steps() {
        let dir = std::env::temp_dir().join(format!("harness-closing-{}", std::process::id()));
        let shot = crate::change::fitted(&crate::change::test_screenshot(40, 20, false), 20);
        Tracer::new(&dir).record_closing("run", &shot, "https://example.test/end", "The end").unwrap();
        let page: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("run/closing.json")).unwrap()).unwrap();
        assert_eq!((page["url"].as_str(), page["title"].as_str()), (Some("https://example.test/end"), Some("The end")));
        assert!(fs::metadata(dir.join("run/closing.jpg")).unwrap().len() > 0);
        // What is no picture is not written as one.
        assert!(Tracer::new(&dir).record_closing("run", "not a data url", "u", "t").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_check_that_was_not_made_is_on_the_timeline_line() {
        let error = Error::new(crate::ports::ErrorKind::BadRequest, "the decision model answered 400: Invalid image dimensions.");
        let refused = ModelCall::decision("the end of the run meets each requirement of the request", Err(&error), SystemTime::now());
        let line = timeline_line(&StepTrace::default(), &[], &[refused]);
        assert!(line.contains("| CHECK NOT MADE: the end of the run meets each requirement of the request: BadRequest: the decision model answered 400"), "{line}");
        let answered = ModelCall::decision("a check", Ok(&Verdicts::default()), SystemTime::now());
        assert!(!timeline_line(&StepTrace::default(), &[], &[answered]).contains("CHECK NOT MADE"));
    }

    #[test]
    fn a_run_leaves_the_files_tracesum_reads() {
        let dir = std::env::temp_dir().join(format!("harness-trace-{}", std::process::id()));
        let reply = r#"{"observation":"a form","status":"working","message":"Filling.","actions":[{"kind":"click","x":10,"y":20,"label":"Name","check":"the box is focused"},{"kind":"type","text":"hunter2","secret":true}]}"#;
        let (model, _) = Replying::new(reply);
        let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 1.0)])).with_trace_dir(&dir);
        let id = agent.start(Task::new("fill the form"), Profile::default());
        agent.step(&id, look(false, &[])).unwrap();
        // The second look continues the plan on the checker's word: an entry of its own.
        agent.step(&id, look(true, &["s1a1"])).unwrap();
        let run = dir.join(&id);
        for name in ["session.json", "system.txt", "001.json", "001.model.json", "001.png", "001.marked.jpg", "002.json", "002.model.json", "timeline.txt"] {
            assert!(run.join(name).exists(), "{name} is missing");
        }
        let entry: serde_json::Value = serde_json::from_slice(&fs::read(run.join("001.json")).unwrap()).unwrap();
        assert_eq!(entry["status"], "working");
        assert_eq!(entry["actions"][0]["kind"], "click");
        assert_eq!(entry["actions"][0]["label"], "Name");
        // The point check's call comes first, then the driving model's.
        let calls: serde_json::Value = serde_json::from_slice(&fs::read(run.join("001.model.json")).unwrap()).unwrap();
        let calls = calls.as_array().unwrap();
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert_eq!(calls[0]["kind"], "decision");
        assert!(calls[1]["kind"].is_null() && calls[1]["usage"]["inputTokens"] == 0 && calls[1]["messages"][0]["role"] == "system", "{:?}", calls[1]);
        // The typing went out as the second batch, on the checker's word, with its secret hidden.
        let check: serde_json::Value = serde_json::from_slice(&fs::read(run.join("002.json")).unwrap()).unwrap();
        assert_eq!(check["source"], "check");
        assert_eq!(check["check"]["outcome"], "continue");
        assert_eq!(check["actions"][0]["text"], "[7 secret characters]");
        let calls: serde_json::Value = serde_json::from_slice(&fs::read(run.join("002.model.json")).unwrap()).unwrap();
        assert_eq!(calls[0]["kind"], "decision");
        let timeline = fs::read_to_string(run.join("timeline.txt")).unwrap();
        assert!(timeline.starts_with("001 step 1 working"), "{timeline}");
        assert!(timeline.lines().nth(1).unwrap().starts_with("002 step 1 check:continue"), "{timeline}");
        assert_eq!(rfc3339(UNIX_EPOCH + std::time::Duration::from_millis(1_000_000_000_123)), "2001-09-09T01:46:40.123Z");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_trace_says_how_many_turns_a_step_folded() {
        let dir = std::env::temp_dir().join(format!("harness-trace-folds-{}", std::process::id()));
        let reply = r#"{"observation":"a form","status":"working","message":"Filling.","actions":[]}"#;
        let (model, _) = Replying::new(reply);
        // A budget the history passes at once: from the third step on, the oldest turn is folded.
        let config = Config { history_tokens: 1, ..Config::default() };
        let agent = Agent::new(config, model).with_trace_dir(&dir);
        let id = agent.start(Task::new("fill the form"), Profile::default());
        for _ in 0..3 {
            agent.step(&id, look(false, &[])).unwrap();
        }
        let run = dir.join(&id);
        let entry = |name: &str| -> serde_json::Value { serde_json::from_slice(&fs::read(run.join(name)).unwrap()).unwrap() };
        assert!(entry("001.json").get("foldedTurns").is_none());
        assert_eq!(entry("001.json")["keptTurns"], 1);
        assert_eq!(entry("003.json")["foldedTurns"], 1);
        assert_eq!(entry("003.json")["keptTurns"], 2);
        let timeline = fs::read_to_string(run.join("timeline.txt")).unwrap();
        assert!(timeline.lines().nth(2).unwrap().contains(" folded=1"), "{timeline}");
        assert!(!timeline.lines().next().unwrap().contains("folded="), "{timeline}");
        fs::remove_dir_all(&dir).unwrap();
    }
}
