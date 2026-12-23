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
    Bench, Job, Journey, Leg, Lines, browse, check, history::Outcome, options::start_address, read,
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
fn unattended_in(mut job: Job, prepared: (PathBuf, String), lines: &Lines) -> Result<String, String> {
    let started = Instant::now();
    // Every model call of the run counts its cost on one meter, which its folder keeps, and its ending.
    let meter = crate::meter::Meter::kept_in(&prepared.0);
    job.options.clients = std::sync::Arc::new(super::metered::MeteredClients::new(job.options.clients.clone(), meter.clone()));
    let (teller, cancelled) = (&lines.teller, &*lines.cancelled);
    let Some(unattended) = job.options.unattended.clone() else {
        return Err(t("This run is not a scheduled task.").into());
    };
    let (folder, run_id) = prepared;
    let chat = job.chat.clone();
    let told = chat.render();
    // Work on the chat's files reaches nothing outside them, so nobody needs to be there to allow it.
    let bench = Bench::new(&job.options, &chat, lines.host.workshop(), &folder, &lines.cancelled);
    let mut task = job.options.task_unattended(&job.goal, &unattended);
    task.tools.extend(bench.catalog());
    let reading =
        intake::needed(&task).then(|| read(&job.options, &task, &told.intake, None, None));
    chat.said(&run_id, Via::Chat, &job.goal);
    let outcome = Outcome {
        chat: &chat,
        run: &run_id,
        route: None,
        started,
        meter,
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
            task.start_url = first_site(&task, &unattended.sites);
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
    browse(&job, leg, &bench, &folder, &outcome, lines)
}

/// The first of a scheduled task's sites to start on, leaving out a site that a skill the person turned on reads with no
/// tab (`intake::apply`, `SiteSkill::pages`): the run reads it through the skill. None when every site is such a one.
fn first_site(task: &crate::task::Task, sites: &[String]) -> Option<String> {
    sites
        .iter()
        .filter_map(|site| start_address(std::slice::from_ref(site)))
        .find(|url| intake::skills::standing_for(task, url).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scheduled_run_does_not_start_on_a_site_a_skill_reads_with_no_tab() {
        let mut task = crate::task::Task::new("Every morning, list my unread mail");
        let sites = vec!["mail.google.com".to_string(), "www.example.com".to_string()];
        assert_eq!(first_site(&task, &sites).as_deref(), Some("https://mail.google.com/"), "with the skill off, the run starts on its first site");
        task.skills = vec![crate::skill::built_in("gmail").unwrap()];
        assert_eq!(first_site(&task, &sites).as_deref(), Some("https://www.example.com/"));
        assert_eq!(first_site(&task, &sites[..1]), None);
    }
}
