//! One part of a task on a thread of its own: a run of the harness like any other, in a tab of its own, that tells whoever
//! gave the part out what it does and how it ended.

use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender},
    },
};

use super::table::Came;
use crate::{
    conduct::{
        Beside, Journey, RunHost,
        abilities::{Abilities, Bench},
        browser_run::{agent, count_keys},
        closing,
        execution::run,
        key_tools::WithKeys,
        options::RunOptions,
        watch::Watch,
    },
    mission::{PieceState, RunCommand, Teller, Told},
    profile::Profile,
    run::Status,
    task::Task,
    tools::ToolGrant,
    work::Workspace,
    words::{phrase, t},
};

/// What all the parts are worked on with.
pub(super) struct Shared<'a> {
    pub(super) options: &'a RunOptions,
    pub(super) bench: &'a Bench,
    /// The folder of the run that gave the parts out: theirs are kept in it, beside its own.
    pub(super) folder: &'a Path,
    /// The model that drives the run, and so each part.
    pub(super) model: &'a str,
    pub(super) cancelled: Arc<AtomicBool>,
    pub(super) on_call: Option<fn(Arc<AtomicBool>)>,
}

/// What a part is begun with.
pub(super) struct Worker {
    /// Its place in the order.
    pub(super) at: usize,
    pub(super) task: Task,
    pub(super) files: Workspace,
    pub(super) given: Given,
    pub(super) beside: Beside,
    pub(super) commands: Receiver<RunCommand>,
    pub(super) say: Sender<(usize, Said)>,
}

/// What the person gave the run that gives the parts out, which holds for them as well.
#[derive(Clone, Default)]
pub(super) struct Given {
    pub(super) profile: Profile,
    /// Which of their kept details and files it may use.
    pub(super) kept: BTreeMap<String, bool>,
    /// Which connected tools it may call without asking.
    pub(super) tools: BTreeMap<String, ToolGrant>,
    /// The details they gave privately, by their keys: only a browser reads them.
    pub(super) private: Vec<(String, String)>,
}

/// What a part says to whoever gave it out.
pub(super) enum Said {
    Told(Told),
    Over(Box<Over>),
}

/// A part that is over: how it ended, the name of its run, and its platform, which is told what becomes of its tab.
pub(super) struct Over {
    pub(super) came: Came,
    pub(super) run: String,
    pub(super) host: Box<dyn RunHost>,
}

/// Works on one part from its start to its end, and says how it ended whatever happens.
pub(super) fn work(worker: Worker, shared: &Shared<'_>) {
    let Worker { at, task, files, given, beside, commands, say } = worker;
    let teller = {
        let say = say.clone();
        Teller::new(move |told| {
            let _ = say.send((at, Said::Told(told)));
        })
    };
    let mut run = String::new();
    let mut came = catch_unwind(AssertUnwindSafe(|| carried_out(task, &files, given, &beside, &commands, teller, shared, &mut run)))
        .unwrap_or_else(|_| failed("It broke off for a fault in Sid itself.".into()));
    came.files = files.of_the_part();
    let _ = say.send((at, Said::Over(Box::new(Over { came, run, host: beside.host }))));
}

fn failed(said: String) -> Came {
    Came { state: PieceState::Failed, said, ..Came::default() }
}

#[allow(clippy::too_many_arguments)]
fn carried_out(task: Task, files: &Workspace, given: Given, beside: &Beside, commands: &Receiver<RunCommand>, teller: Teller, shared: &Shared<'_>, name: &mut String) -> Came {
    let options = shared.options;
    let mut browser = beside.host.browser(task.tabs, options.read_only);
    browser.tell_through(teller.clone());
    browser.work_with(files.clone());
    for (key, value) in &given.private {
        browser.keep_secret(key, value);
    }
    if let Some(url) = &task.start_url
        && let Err(error) = browser.open(url)
    {
        return Came { page: url.clone(), ..failed(phrase("Could not open {}: {}", &[url, &error.message])) };
    }
    let bench = shared.bench.of_part(files.clone(), options);
    let watch = Watch { teller, cancelled: shared.cancelled.clone(), on_call: shared.on_call };
    let agent = agent(options, shared.model, shared.folder, &watch).with_files(files.clone());
    let keys = given.profile.vault.keys.clone();
    let id = agent.start(task, given.profile);
    name.clone_from(&id);
    if let Some(session) = agent.session(&id) {
        let mut session = session.lock().unwrap();
        session.vault_leave = given.kept;
        session.tool_grants = given.tools;
    }
    let tools = WithKeys::new(beside.tools.as_ref(), keys, options.key_values.clone(), crate::keys::request::https());
    let tools = Abilities::new(&tools, &bench);
    let mut journey = Journey::default();
    journey.keeps_memories = options.keeping.is_some();
    let mut result = run(&agent, &id, browser.as_mut(), commands, &tools, &mut journey);
    let done = journey.last.as_ref().is_some_and(|step| step.status == Status::Done);
    // Stopped alone, while the run that gave it out goes on: the platform took its tab away, as it does when the person closes it.
    if !done && browser.check().is_err() && !shared.cancelled.load(Ordering::Acquire) {
        journey.last = None;
        journey.waiting = None;
        result = Err(t("Its tab was closed.").into());
    }
    browser.release_pickers();
    browser.hide_cursor();
    count_keys(options, &agent, &id);
    agent.end(&id);
    came(&journey, result)
}

/// How a part ended, from the step its run ended with, or from what it waited for when it was not to wait any longer.
fn came(journey: &Journey, result: Result<String, String>) -> Came {
    let page = journey.page.0.clone();
    let Some(step) = &journey.last else {
        return match (&journey.waiting, result) {
            (Some(waiting), _) => Came { state: PieceState::NeedsPerson, said: waiting.clone(), page, ..Came::default() },
            (None, result) => Came { page, ..failed(result.unwrap_or_else(|why| why)) },
        };
    };
    if step.status != Status::Done {
        return Came { page, ..failed(closing::message(step)) };
    }
    // What was not confirmed is told apart from the answer, which is read for what the part reports.
    let unsure = step.report.as_ref().map_or_else(Vec::new, |report| match (report.unchecked, report.not_confirmed.is_empty()) {
        (true, true) => vec!["nobody could check the result".to_owned()],
        _ => report.not_confirmed.clone(),
    });
    let said = step.answer.clone().filter(|answer| !answer.trim().is_empty()).unwrap_or_else(|| step.message.clone());
    Came { state: PieceState::Done, said, unsure, page, files: Vec::new() }
}
