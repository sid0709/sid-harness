//! A scheduled task's run, as the person who saved it is not there to see it: its own folder and
//! its own chat (no earlier conversation reaches it and it leaves none), the request read into its
//! sheet as any browser run is, and the browser on the task's sites only. There is no route to a
//! quick answer, a picture or a connected app; the web search and the memory vault are left out.

use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use crate::{intake, thread::Via};

use super::{
    Job, Journey, Leg, Lines, browse, check, history::Outcome, options::start_address, read,
    run_folder, tell, wait_for,
};
use crate::ending::Ending;
use crate::words::t;

/// The folder of a scheduled run, named by the time it began and holding the task's prompt, and the
/// name it is kept under in the runs folder.
pub fn prepare_folder(
    runs: &Path,
    goal: &str,
) -> Result<(PathBuf, String), String> {
    run_folder(runs, goal)
}

/// Carries out one scheduled task, in the folder `prepared` named, and says what to tell the owner
/// at its end.
pub fn conduct_unattended(
    job: Job,
    prepared: (PathBuf, String),
    lines: &Lines,
) -> Result<String, String> {
    let ending = Ending::begin(&prepared.0);
    let result = unattended_in(job, prepared, lines);
    ending.end(&result, lines.cancelled.load(Ordering::Acquire));
    result
}

/// [`conduct_unattended`], once its folder says it is running.
fn unattended_in(job: Job, prepared: (PathBuf, String), lines: &Lines) -> Result<String, String> {
    let started = Instant::now();
    let (teller, cancelled) = (&lines.teller, &*lines.cancelled);
    let Some(unattended) = job.options.unattended.clone() else {
        return Err(t("This run is not a scheduled task.").into());
    };
    let (folder, run_id) = prepared;
    let chat = job.chat.clone();
    let told = chat.render();
    let mut task = job.options.task_unattended(&job.goal, &unattended);
    let reading =
        intake::needed(&task).then(|| read(&job.options, &task, &told.intake, None, None));
    chat.said(&run_id, Via::Chat, &job.goal);
    let outcome = Outcome {
        chat: &chat,
        run: &run_id,
        route: None,
        started,
    };
    let mut understood = String::new();
    if let Some(reading) = reading {
        let sheet = wait_for(&reading, Duration::MAX, cancelled)?
            .ok_or_else(|| t("The request could not be understood: the reading stopped").to_owned())
            .and_then(|sheet| sheet);
        let sheet = match sheet {
            Ok(sheet) => sheet,
            Err(error) => return outcome.broke(error),
        };
        understood = sheet.summary.clone();
        intake::apply(&sheet, &mut task);
        // The sheet may name another place to start. A scheduled task starts on its own sites.
        if let Some(address) = unattended.start_page {
            task.start_url = Some(address);
        } else if task
            .start_url
            .as_deref()
            .is_none_or(|url| !lines.host.on_sites(&unattended.sites, url))
        {
            task.start_url = start_address(&unattended.sites);
        }
        tell(teller, &understood, &task);
    }
    check(cancelled)?;
    let carried = intake::carried(&task, &understood);
    let leg = Leg {
        task,
        model: job.options.driving().to_owned(),
        journey: Journey::default(),
        by: "browser",
        carried: Some(carried),
    };
    browse(&job, leg, &folder, &outcome, lines)
}
