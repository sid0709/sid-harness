use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use crate::{
    clarify::Unclear,
    compact,
    meter::Meter,
    route::{self, Route, Routing},
    run::Step,
    thread::Carried,
};

use crate::words::phrase;

use super::{Chat, Ending, Journey, RunOptions, resume};

/// How long a run waits for the summary of a long conversation, when it needs it.
pub(super) const COMPACT_WAIT: Duration = Duration::from_secs(12);
/// How long the call that writes the summary is given before it is dropped.
const COMPACT_TIMEOUT: Duration = Duration::from_secs(25);
/// How a run ended, as the chat keeps it.
pub(super) struct Outcome<'a> {
    pub(super) chat: &'a Chat,
    pub(super) run: &'a str,
    pub(super) route: Option<Route>,
    pub(super) started: Instant,
    /// What every model call of the run cost so far (`conduct::metered`).
    pub(super) meter: Meter,
}

impl Outcome<'_> {
    fn ending(&self, by: &'static str, status: &'static str, text: String) -> Ending {
        Ending {
            route: self.route.map(route_name),
            by,
            status,
            text,
            seconds: self.started.elapsed().as_secs_f64(),
            cost: self.meter.total().cost,
            ..Ending::default()
        }
    }

    pub(super) fn record(&self, by: &'static str, status: &'static str, text: String) {
        self.chat.ended(self.run, self.ending(by, status, text));
    }

    /// An answer in words, or why none could be written.
    pub(super) fn words(
        &self,
        by: &'static str,
        answer: Result<String, String>,
    ) -> Result<String, String> {
        match &answer {
            Ok(text) => self.record(by, "done", text.clone()),
            Err(why) => self.record(by, "failed", why.clone()),
        }
        answer
    }

    /// The run failed: it is kept as the runner's own failure, of no route.
    pub(super) fn broke(&self, why: String) -> Result<String, String> {
        let mut ending = self.ending("runner", "failed", why.clone());
        ending.route = None;
        self.chat.ended(self.run, ending);
        Err(why)
    }

    /// A browser run that ended by itself.
    pub(super) fn ran(
        &self,
        by: &'static str,
        last: &Step,
        journey: &Journey,
        result: &Result<String, String>,
        carried: Option<Carried>,
    ) {
        let report = last.report.as_ref();
        let text = match result {
            Ok(text) | Err(text) => text.clone(),
        };
        let mut ending = self.ending(by, if result.is_ok() { "done" } else { "stuck" }, text);
        ending.page = journey.page.clone();
        ending.quotes = report
            .map(|report| report.source.clone())
            .unwrap_or_default();
        ending.assumed = report
            .map(|report| report.assumed.clone())
            .unwrap_or_default();
        ending.stop = last.stop.as_ref().map(|stop| {
            serde_json::json!({"reason": stop.reason, "problem": stop.problem, "action": stop.action})
        });
        // The run's own count is the whole of it; what its steps counted is a part, kept should a
        // platform's model answer outside the run's clients.
        let steps = report.map_or(last.usage.cost, |report| report.usage.cost);
        ending.cost = ending.cost.max(steps);
        ending.carried = carried;
        self.chat.ended(self.run, ending);
    }

    /// The run ended asking the person what they meant, before it did anything: the next is told what they were asked, and goes on with
    /// the task this one had understood.
    pub(super) fn asks(&self, by: &'static str, unclear: &Unclear, page: (String, String), carried: Option<Carried>) {
        let mut ending = self.ending(by, "need_person", unclear.words());
        // With no route given it went to the pages, and so does the answer (`resume::answer_to`).
        ending.route.get_or_insert_with(|| route_name(Route::Personal));
        ending.page = page;
        ending.stop = Some(serde_json::json!({"reason": resume::UNCLEAR}));
        ending.carried = carried;
        self.chat.ended(self.run, ending);
    }

    /// A run stopped while it waited for the person.
    pub(super) fn waiting(&self, by: &'static str, journey: &Journey, carried: Option<Carried>) {
        let mut ending = self.ending(
            by,
            "need_person",
            journey.waiting.clone().unwrap_or_default(),
        );
        ending.page = journey.page.clone();
        ending.carried = carried;
        self.chat.ended(self.run, ending);
    }
}

/// The name of a route, as the thread writes it.
fn route_name(route: Route) -> String {
    serde_json::to_value(route)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// What the browser is told of the conversation: the record without what messages and events
/// said, unless the decision model said the message stands on its own, when it is told nothing.
pub(super) fn conversation_for_browser(routing: Option<&Routing>, record: &str) -> String {
    match routing.and_then(|routing| routing.refers_back) {
        Some(weight) if weight < route::FOLLOW_UP_AT_LEAST => String::new(),
        _ => record.to_owned(),
    }
}

/// Writes the summary of a long conversation on a thread of its own, with a client of its own,
/// and says how many turns it covers once it is kept.
pub(super) fn summarize(
    options: &RunOptions,
    chat: &Chat,
    run: &str,
    plan: crate::thread::Plan,
) -> Receiver<Option<usize>> {
    let (sent, got) = mpsc::channel();
    let name = options
        .summary()
        .unwrap_or_else(|| options.driving())
        .to_owned();
    let writer = options.clients.summarizer(&name, COMPACT_TIMEOUT);
    let (chat, run) = (chat.clone(), run.to_owned());
    thread::spawn(move || {
        let written = match compact::write(&writer, &plan) {
            Ok(written) => {
                chat.summarized(&run, written.text, &plan, &name);
                Some(plan.covered)
            }
            Err(error) => {
                eprintln!("Sid: the conversation could not be summarized: {error}");
                None
            }
        };
        let _ = sent.send(written);
    });
    got
}

/// How many tokens of history a run keeps before it folds the oldest, by the model that drives
/// it: a fifth of the model's window, within 30 000 and 80 000, less the 10 000 its instruction takes.
pub(super) fn history_budget(model: &str) -> usize {
    (window(model) / 5).clamp(30_000, 80_000) - 10_000
}

/// The same for a model whose provider reads the history back from its cache (`Config::history_read_back`): under half of the
/// window, since a look, the instruction and the reply take theirs, and 100 000 at the most.
pub(super) fn history_read_back(model: &str) -> usize {
    (window(model) / 100 * 45).min(100_000)
}

/// How many tokens a model takes in at once, by its name.
fn window(model: &str) -> usize {
    let name = model.to_lowercase();
    if name.contains("gemini") {
        1_000_000
    } else if name.contains("claude") {
        200_000
    } else {
        128_000
    }
}

/// A new folder for this run, named by the time it began, holding the request as it was typed.
pub fn run_folder(runs: &Path, goal: &str) -> Result<(PathBuf, String), String> {
    let failed = |error: std::io::Error| phrase("Could not save the task: {}", &[&error]);
    let mut bytes = [0u8; 2];
    getrandom::fill(&mut bytes)
        .map_err(|error| phrase("Could not save the task: {}", &[&error]))?;
    let now = crate::tools::clock::local_now();
    let name = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}-{:02x}{:02x}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
        bytes[0],
        bytes[1]
    );
    let folder = runs.join(&name);
    fs::create_dir_all(&folder).map_err(failed)?;
    fs::write(folder.join("task.md"), goal).map_err(failed)?;
    Ok((folder, name))
}
