//! What a follow-up is told of a run before it: where it stood, what it did and typed, and what is left, in a page or so of
//! text, so that a task is taken up again without its history being replayed to every look. A model writes it from the run's
//! saved state (`state.json`), as Codex and Claude Code compact a session to go on with it; the values the run typed and the
//! page it was on are told by the code itself, exact.

use std::time::Duration;

use crate::memory::Turn;
use crate::model::{clip_text, parse_json};
use crate::ports::{Error, ErrorKind, Message, Model, ModelRequest, Role, Usage};
use crate::run::Status;
use crate::state::RunState;
use crate::summary;

/// What the handoff is asked for.
pub const PROMPT: &str = include_str!("prompts/resume.md");
/// The name its reply schema is sent under.
pub const SCHEMA_NAME: &str = "resume";
/// A run of this many steps or fewer is told by the code alone: there is nothing in it to write about.
const SHORT: u32 = 3;
/// The newest steps of a run the writer is shown in full; the ones before them are a line each.
const FULL_STEPS: usize = 12;
/// The most characters kept of what the model wrote.
pub const MAX_CHARS: usize = 6_000;
/// The most values told of what the run typed, the newest of them, and the most characters of one.
const MAX_FILLED: usize = 60;
const VALUE_CHARS: usize = 300;
const MEMO_CHARS: usize = 1_500;
/// The most lines of steps the code tells by itself.
const PLAIN_LINES: usize = 20;

/// A handoff a model wrote, and what writing it cost.
#[derive(Clone, Debug)]
pub struct Written {
    pub text: String,
    pub usage: Usage,
    pub latency: Duration,
    pub model: String,
}

/// Whether a run is short enough to be told without a model.
pub fn is_short(state: &RunState) -> bool {
    state.step <= SHORT
}

/// How the run stood when it ended, in words.
fn standing(state: &RunState) -> String {
    let how = match (state.finished, state.last_status) {
        (true, Status::Done) => "it finished",
        (true, Status::NeedPerson) => "it stopped to ask the person",
        (true, _) => "it ended without finishing",
        (false, _) => "it was stopped or closed before it finished",
    };
    format!("{how}, after {} steps", state.step)
}

/// What the writer is shown: the handoff of the run before this one (what still matters of it is carried on), what the run
/// kept of its folded steps, one line each for the older ones, the person's words, and the newest steps in full.
pub fn material(state: &RunState, before: Option<&str>) -> String {
    let memory = &state.memory;
    let turns: &[Turn] = memory.turns();
    let from = turns.len().saturating_sub(FULL_STEPS);
    let mut lines = memory.folded_lines().to_vec();
    lines.extend(turns[..from].iter().map(|turn| turn.summary.clone()));
    let prior = [before, memory.summary()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    format!(
        "The task: {}\nHow it stood: {}\n\n{}",
        state.goal,
        standing(state),
        summary::material((!prior.is_empty()).then_some(prior.as_str()), &lines, memory.person(), &turns[from..])
    )
}

/// What the code itself tells, exact: how the run stood, the page it was on, its own notes and every value it typed or chose
/// (a secret was never kept: it reads `[private]` or `vault:<key>`).
pub fn facts(state: &RunState) -> String {
    let mut out = format!("How it stood: {}.", standing(state));
    if !state.url.is_empty() {
        out.push_str(&format!("\nThe page it was on: {} ({})", state.url, state.title));
    }
    if !state.memo.trim().is_empty() {
        out.push_str(&format!("\nIts own notes: {}", clip_text(state.memo.trim(), MEMO_CHARS)));
    }
    if !state.ledger.is_empty() {
        out.push_str("\nValues it typed or chose, exactly:");
        for filled in &state.ledger[state.ledger.len().saturating_sub(MAX_FILLED)..] {
            out.push_str(&format!("\n- {}: {} (on {})", filled.label, clip_text(&filled.value, VALUE_CHARS), filled.page));
        }
    }
    out
}

/// The handoff without a model: what it did, a step a line, then the facts.
pub fn plain(state: &RunState) -> String {
    let done: Vec<&str> = state
        .memory
        .folded_lines()
        .iter()
        .map(String::as_str)
        .chain(state.memory.turns().iter().map(|turn| turn.summary.as_str()))
        .collect();
    let mut out = String::new();
    if !done.is_empty() {
        out.push_str("What it did, a step a line:");
        for line in &done[done.len().saturating_sub(PLAIN_LINES)..] {
            out.push_str(&format!("\n- {line}"));
        }
        out.push('\n');
    }
    out.push_str(&facts(state));
    out
}

/// Has a model write the handoff of `state`, over that of the run before it, and ends it with the facts.
pub fn write(model: &dyn Model, state: &RunState, before: Option<&str>) -> Result<Written, Error> {
    let messages = vec![
        Message { role: Role::System, text: PROMPT.to_string(), cache: true, ..Default::default() },
        Message { role: Role::User, text: material(state, before), ..Default::default() },
    ];
    let response = model.complete(ModelRequest { messages, schema_name: SCHEMA_NAME.to_string(), schema: summary::schema() })?;
    #[derive(serde::Deserialize)]
    struct Reply {
        summary: String,
    }
    let reply: Reply = parse_json(&response.content).map_err(|why| Error::new(ErrorKind::Server, format!("the handoff could not be read: {why}")))?;
    let text = clip_text(reply.summary.trim(), MAX_CHARS);
    if text.is_empty() {
        return Err(Error::new(ErrorKind::Server, "the model wrote an empty handoff"));
    }
    Ok(Written { text: format!("{text}\n\n{}", facts(state)), usage: response.usage, latency: response.latency, model: response.model })
}

#[cfg(test)]
mod tests;
