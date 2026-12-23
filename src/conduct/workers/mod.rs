//! The `workers` tool: independent parts of a task, worked on at the same time, each by a run of its own in a tab of its own
//! (`RunHost::beside`). The run that gives them out writes what each is to do, waits while they work, and has a table of what
//! came of them. Nothing here knows of a kind of task: what a part is, is in the run's own words.

mod asks;
mod crew;
mod order;
mod table;
mod worker;

use std::{
    cell::{Cell, RefCell},
    path::Path,
    thread,
    time::Instant,
};

use serde_json::{Value, json};

use super::{Lines, abilities::Bench, inbox::Inbox, options::RunOptions};
use crate::{
    ports::ToolPort,
    resource::ResourceKind,
    run::Agent,
    task::Task,
    tools::Tool,
    work::WORKERS,
};

use asks::Asks;
use crew::Going;
use worker::{Given, Shared};

/// The tool, for a run whose platform carries `carries` tabs beside its own.
pub(super) fn tool(carries: usize) -> Tool {
    let description = format!(
        "gives independent parts of the task to helpers who work on them at the same time, each in a tab of its own: up to {carries} at once, and as many more after them as you \
         name. For the same kind of work on several things, or for works that do not need each other's results, when each takes steps of its own on pages. Not for pages that are \
         only to be read, nor where one part decides what the next is. Find out first what the parts are and what each needs, then give them all out in one call.\n\
         Arguments:\n\
         \x20 title: what the parts are together, in a few words.\n\
         \x20 together: what every helper must know: what to do and how far, the facts and the files to use, what to leave alone. A helper knows this, the person's request, their \
         details and the chat's files, and nothing else of what you saw or did.\n\
         \x20 parts: a list with one of these for each: {{\"title\": a short name no other has, \"task\": what is its own of the work, \"url\": the page to start on, or null}}.\n\
         \x20 table: in place of parts, a file with a table, one row for each part. Its columns title, task and url are read as those; the others are told to the part by their names.\n\
         \x20 done_when: what shows that one part is done, said of that part alone: each helper is held to it, and knows nothing of the others.\n\
         \x20 tell: short names of what each is to report, such as \"price\" or \"reference\".\n\
         \x20 enough: how many done are enough, when you name more parts than are needed; null when all are.\n\
         What each keeps or writes goes into a folder of its own: when the person wants to see something, or proof of it, say in \"together\" what to keep. The answer is a table of \
         what came of each part, and a file with all they said."
    );
    Tool { id: WORKERS.into(), title: "Side by side".into(), description, kind: ResourceKind::Skill, reaches: Vec::new() }
}

/// Whether a run may give out parts: one that asks before each step, that only reads, or that nobody watches does its work
/// itself.
pub(super) fn offered(options: &RunOptions, carries: usize) -> bool {
    // Handing the decisions over comes before following the run step by step.
    carries > 0 && (options.decides || !options.steps) && !options.read_only && options.unattended.is_none()
}

/// What a run gives parts out with, and what it learned of the person while it did.
pub(super) struct Crews<'a> {
    agent: &'a Agent,
    /// The run that gives them out.
    id: &'a str,
    model: &'a str,
    options: &'a RunOptions,
    bench: &'a Bench,
    folder: &'a Path,
    lines: &'a Lines,
    inbox: &'a Inbox<'a>,
    asks: RefCell<Asks>,
    given: Cell<u32>,
    runs: RefCell<Vec<Value>>,
}

impl<'a> Crews<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(agent: &'a Agent, id: &'a str, model: &'a str, options: &'a RunOptions, bench: &'a Bench, folder: &'a Path, lines: &'a Lines, inbox: &'a Inbox<'a>) -> Self {
        Self { agent, id, model, options, bench, folder, lines, inbox, asks: RefCell::default(), given: Cell::new(0), runs: RefCell::default() }
    }

    /// Carries out one call of the tool.
    fn call(&self, arguments: &Value) -> Result<String, String> {
        let order = match order::read(arguments, &self.bench.files) {
            Ok(order) => order,
            Err(why) => return Ok(format!("Not done: {why}")),
        };
        let Some((lead, given)) = self.lead() else { return Err("Stopped.".into()) };
        let number = self.given.get() + 1;
        self.given.set(number);
        let began = Instant::now();
        self.diagnostic(json!({"phase": "workers.start", "crew": number, "parts": order.parts.len(), "enough": order.enough, "carries": self.lines.host.carries()}));
        let shared = Shared { options: self.options, bench: self.bench, folder: self.folder, model: self.model, cancelled: self.lines.cancelled.clone(), on_call: self.lines.on_call };
        let ended = thread::scope(|scope| Going::new(self, number, &order, lead, given).carry(scope, &shared));
        self.diagnostic(json!({"phase": "workers.end", "crew": number, "elapsedMs": began.elapsed().as_millis() as u64, "stopped": ended.is_none()}));
        let Some(ended) = ended else { return Err("Stopped.".into()) };
        let mut said = table::told(&order, &ended.came, began.elapsed(), &self.bench.files);
        if let Some(closed) = ended.closed {
            said.push_str(&format!("\nNo more parts were begun: {closed}"));
        }
        if !ended.answered.is_empty() {
            said.push_str(&format!("\nWhat the person answered to the helpers meanwhile:\n{}", ended.answered.join("\n")));
        }
        Ok(said)
    }

    /// The task as the run has it by now, with what the person allowed it, and what they gave it.
    fn lead(&self) -> Option<(Task, Given)> {
        let session = self.agent.session(self.id)?;
        let session = session.lock().unwrap();
        let given = Given { profile: session.profile.clone(), kept: session.vault_leave.clone(), tools: session.tool_grants.clone(), private: self.inbox.private() };
        Some((session.task.clone(), given))
    }

    fn diagnostic(&self, data: Value) {
        self.agent.diagnostic(self.id, data);
    }

    /// Keeps which run each part was, beside the runs themselves, for whoever reads them later.
    fn keep_runs(&self, runs: Vec<Value>) {
        let mut all = self.runs.borrow_mut();
        all.extend(runs);
        if let Ok(kept) = serde_json::to_vec_pretty(&*all) {
            let _ = std::fs::write(self.folder.join("workers.json"), kept);
        }
    }
}

/// The run's tools with the one that gives out parts.
pub(super) struct WithCrews<'a> {
    pub(super) tools: &'a dyn ToolPort,
    pub(super) crews: Crews<'a>,
}

impl ToolPort for WithCrews<'_> {
    /// Nobody is asked about giving out parts: each asks before what it may not do on its own, as the run does.
    fn approved_read(&self, tool: &Tool) -> bool {
        tool.id == WORKERS || self.tools.approved_read(tool)
    }

    fn writes(&self, tool: &Tool) -> bool {
        tool.id != WORKERS && self.tools.writes(tool)
    }

    fn changes(&self, tool: &Tool, arguments: &Value) -> bool {
        tool.id == WORKERS || self.tools.changes(tool, arguments)
    }

    fn refusal(&self, tool: &Tool, arguments: &Value) -> Option<String> {
        if tool.id == WORKERS { None } else { self.tools.refusal(tool, arguments) }
    }

    fn call(&self, tool: &Tool, arguments: Value) -> Result<String, String> {
        if tool.id == WORKERS { self.crews.call(&arguments) } else { self.tools.call(tool, arguments) }
    }
}

#[cfg(test)]
mod tests;
