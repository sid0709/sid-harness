//! One request from the chat, carried out as the reference runner carries it out (`runner/src/main.rs`): its folder
//! under the runs, what the chat is told, the request read into its sheet while the decision model routes it, a web
//! search for a public fact, then an answer in words (from a model, or a run that may use the connected apps), a
//! picture, or the browser, and how it ended, kept in the chat's thread for the next run. Moved from Sid's desktop
//! agent (`sidebar/agent/conduct.rs`, docs/agent-core.md H2.4.4 in the app): the platform answers it through
//! `RunHost`, `RunBrowser` and `RunTools`.

mod abilities;
mod browser_run;
pub(crate) mod checkpoint;
mod closing;
pub(crate) mod diagnostics;
#[cfg(test)]
mod end_to_end;
pub mod execution;
pub(crate) mod research;
mod keyed;
mod history;
mod key_tools;
mod host;
mod inbox;
mod metered;
pub mod options;
mod resume;
pub mod search;
mod steps;
mod told_files;
pub mod toolbox;
mod unattended;
mod unclear;
mod verification;
pub mod watch;
mod workers;

pub use browser_run::{DraftPage, Journey};
pub use history::run_folder;
pub use host::{Beside, Cards, Job, Lines, RunBrowser, RunHost, RunTools};
pub use keyed::{KeyClients, KeyProvider};
pub use unattended::{conduct_unattended, prepare_folder};

use abilities::{Bench, with_files};
use browser_run::{Drafting, Leg, browse};
use history::{COMPACT_WAIT, Outcome, conversation_for_browser, summarize};
use steps::{check, note, read, tell, wait_for};

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use crate::{
    chat::{Chat, Ending},
    grants,
    intake::{self, Sheet},
    meter::Meter,
    mission::{Teller, Told, picture, talk},
    recipes,
    resource::MemoryUse,
    route::{self, Route},
    task::{Irreversible, Mode, Task},
    thread::{Carried, Via},
    tools::Tool,
    words::{phrase, t},
};

use options::RunOptions;
use search::SEARCH_WAIT;

/// What the router is told of the tools of the servers the person added: how many, and how much of
/// each one's description.
const MAX_OFFERED: usize = 12;

/// Carries out one request, and says what to tell the person at its end.
pub fn conduct(job: Job, lines: &Lines) -> Result<String, String> {
    let started = Instant::now();
    let (folder, run_id) = run_folder(&job.runs, &job.goal)?;
    let ending = crate::ending::Ending::begin_telling(&folder, lines.teller.clone());
    let result = conduct_in(job, lines, started, &folder, run_id);
    ending.end(&result, lines.cancelled.load(Ordering::Acquire));
    result
}

/// [`conduct`], once the run has its folder.
fn conduct_in(
    mut job: Job,
    lines: &Lines,
    started: Instant,
    folder: &Path,
    run_id: String,
) -> Result<String, String> {
    let (teller, cancelled) = (&lines.teller, &*lines.cancelled);
    // Every model call of the run and of its parts counts its cost on one meter, which its folder keeps, and its ending.
    let meter = Meter::kept_in(folder);
    job.options.clients = Arc::new(metered::MeteredClients::new(job.options.clients.clone(), meter.clone()));
    // The person's memories go with their vault, read as the run starts (`memories`); with them, the person is no
    // longer one who gave nothing about themselves. Each entry of their Key Vault is a tool of the run, typed without
    // its value being read (`keys`).
    if let Some(folder) = &job.options.keeping {
        let kept = crate::memories::load(folder).memories;
        if !kept.is_empty() && job.options.profile.facts.trim() == options::DEFAULT_FACTS {
            job.options.profile.facts.clear();
        }
        job.options.profile.vault.memories = kept;
        let keys = crate::keys::load(folder).entries;
        job.catalog.extend(crate::keys::tools(&keys));
        job.options.profile.vault.keys = keys;
    }
    let chat = job.chat.clone();
    // What the person picked on a card belongs to the turn that asked, and its run is told the chat as it stood then.
    let answering = chat.take_answering();
    let so_far = || if answering { chat.as_it_asked() } else { chat.clone() };
    let mut told = so_far().render();
    // The person asked to take the last task up again: what they say goes on with its run, which is told where it stood.
    let continuing = chat.take_continuing();
    let handoff = resume::begin(&job.options, &job.runs, &so_far());
    let compacting = chat
        .compaction()
        .map(|plan| summarize(&job.options, &chat, &run_id, plan));

    // What the person handed over with the request belongs to it: whoever reads the request reads of the files too.
    let attached = chat.take_attached();
    let bench = Bench::new(&job.options, &chat, lines.host.workshop(), folder, &lines.cancelled);
    let mut asked = with_files(&job.goal, &attached);
    if continuing {
        asked = resume::asked(&asked, &chat.snapshot());
    }
    let mut task = job
        .options
        .task(&asked, std::mem::take(&mut job.catalog));
    // Many servers' tools: those of the servers the request names, which an answer in a few words does not name again.
    let names = if answering { resume::asked(&job.goal, &so_far().snapshot()) } else { String::new() };
    toolbox::servers::narrow(&mut task.tools, if answering { &names } else if continuing { &asked } else { &job.goal });
    // The run's own tools work on the chat's files alone, so a run that only reads the web has them too.
    task.tools.extend(bench.catalog());
    let carries = lines.host.carries();
    if workers::offered(&job.options, carries) {
        task.tools.push(workers::tool(carries));
    }
    // What the person allowed on earlier runs: asking first, a kind of action they said yes to
    // on a site is not asked about again there.
    if let Some(path) = &job.grants {
        task.grants = grants::load(path);
    }
    // The page the person has open as they ask is where the sheet starts, as it is, when the request
    // is about it or its site. A scheduled run has no person at its tab.
    let about = unclear::about(&*lines.host, &job.options, &chat, answering);
    let reading = intake::needed(&task).then(|| {
        read(
            &job.options,
            &task,
            &told.intake,
            told.carried.as_ref(),
            about.page.clone(),
        )
    });
    // Whether it must be asked about is judged beside it, once: not for an answer, nor for a task taken up again. A message after a turn
    // that asked something is one when the router says that it goes on with that turn, which is known in a moment.
    let mut asking = unclear::Asking::of(&*lines.host, &job.options, &task, &asked, &told.intake, &about, answering, teller);
    let asked_once = answering || continuing;
    if !asked_once && told.waiting.is_none() {
        asking.judge(&job.options);
    }

    let router = job.options.router();
    let routing = match route::classify_asking(
        router.as_ref(),
        &asked,
        &offer(&task.tools),
        &told.brief,
        &intake::skills::offered(&task.skills),
        job.options.asks_depth(),
        // A picture to make is always a route: with no model to draw it, the person is told where
        // to choose one, rather than the browser looking for a way.
        true,
    ) {
        Ok(mut routing) => {
            routing.follow(told.prior.as_ref());
            if continuing {
                resume::keep_to(&mut routing, told.prior.as_ref());
            }
            if answering {
                resume::answer_to(&mut routing, told.prior.as_ref());
            }
            Some(routing)
        }
        Err(error) => {
            note(
                teller,
                t("Choosing how to do this took too long, so I am opening the page."),
                error.to_string(),
            );
            None
        }
    };
    check(cancelled)?;
    if !asked_once && told.waiting.is_some() && routing.as_ref().is_some_and(|routing| !routing.follows_up()) {
        asking.judge(&job.options);
    }
    let looking = routing
        .as_ref()
        .and_then(|routing| Some((routing, search::words(routing, &job.goal, &attached)?)))
        .and_then(|(routing, words)| {
            let sonar = job.options.search()?;
            Some(search::start(
                sonar,
                job.options.keyed(job.options.reader()),
                job.options.decisions(),
                words.to_owned(),
                routing.drafts(),
                teller.clone(),
            ))
        });
    // What the person said is the first thing the thread holds of this run, once the route is
    // known: a run stopped after that leaves the question without an answer.
    chat.said_with(&run_id, Via::Chat, &job.goal, &attached);

    let route = routing.as_ref().map(|routing| routing.route);
    task.services = routing.as_ref().map(|routing| routing.services.clone()).unwrap_or_default();
    if matches!(route, Some(Route::Talk | Route::Image)) {
        asking.never_mind();
    }
    let pageless = matches!(route, Some(Route::Talk | Route::Apps | Route::Work));
    let told_the_conversation = pageless
        || !conversation_for_browser(routing.as_ref(), &told.browser).is_empty();
    if let Some(summary) = compacting.filter(|_| told_the_conversation)
        && let Some(Some(covered)) = wait_for(&summary, COMPACT_WAIT, cancelled)?
    {
        told = so_far().render();
        let detail = if covered > 0 {
            phrase("{} earlier turns", &[&covered])
        } else {
            String::new()
        };
        note(
            teller,
            t("Summarized the earlier conversation so I keep track of it"),
            detail,
        );
    }

    // Where the last task stood, for a follow-up of it: it is not told to a message that stands on its own.
    if let Some(handoff) = handoff.filter(|_| told_the_conversation) {
        let text = handoff.wait(cancelled)?;
        told.full = resume::with(&told.full, &text);
        told.browser = resume::with(&told.browser, &text);
    }

    let outcome = Outcome {
        chat: &chat,
        run: &run_id,
        route,
        started,
        meter: meter.clone(),
    };
    // Conversation with the agent, a request about the person's connected apps and work on files need no page.
    if pageless {
        let answering = job.options.answering(routing.as_ref()).map(str::to_owned).filter(|_| route != Some(Route::Work));
        // Talk in a chat with files may be about them: it has the tool that reads them, as the work on them has.
        if route == Some(Route::Work) || job.tools.connected(&task.tools) || !bench.files.is_empty() {
            let mut task = task;
            task.mode = Mode::Dom;
            task.conversation = told.full.clone();
            // The run goes by the tools, and takes no steps from the request's sheet; what the request asks for is still read for it, as for a
            // run on pages, so that the end of the run is checked against it and the person is asked once, at the start, for the writes it
            // asks for. The run does not wait for it: a model that thinks reads it in 15 to 35 seconds, and the run has the tools to begin
            // with. It is told to the run when it is read (`Journey::apply_sheet`).
            let mut journey = Journey::default();
            journey.asking = asking;
            if matches!(route, Some(Route::Apps | Route::Work)) {
                journey.sheet = reading;
            }
            let leg = Leg {
                task,
                model: answering.unwrap_or_else(|| job.options.driving().to_owned()),
                journey,
                by: if route == Some(Route::Work) { "work" } else { "apps" },
                carried: None,
            };
            return browse(&job, leg, &bench, folder, &outcome, lines);
        }
        if route == Some(Route::Talk) {
            teller.tell(Told::Progress(t("Writing a reply").into()));
            let writer = answering
                .or_else(|| job.options.planning().map(str::to_owned))
                .unwrap_or_else(|| job.options.driving().to_owned());
            let reply = talk::reply(
                job.options.client(&writer).as_ref(),
                &job.goal,
                &job.options.profile.vault,
                &job.files,
                &told.full,
                &job.options.language,
                &task.skills,
            )
            .map_err(|why| phrase("The answer could not be written: {}", &[&why]));
            check(cancelled)?;
            let answer = reply.map(|reply| {
                let activity = MemoryUse::events(
                    reply.memory_uses,
                    &job.options.profile.vault,
                    |_| true,
                    |_| None,
                    &run_id,
                    0,
                    0,
                );
                if !activity.is_empty() {
                    teller.tell(Told::Resources(activity));
                }
                reply.answer
            });
            return outcome.words("talk", answer);
        }
    }
    // A picture to make: the image model draws it, and no page is opened.
    if route == Some(Route::Image)
        && let Some(model) = job.options.image()
    {
        teller.tell(Told::Progress(t("Drawing the picture").into()));
        let drawing = job
            .options
            .download_folder
            .as_deref()
            .ok_or_else(|| t("Sid could not locate the Downloads folder.").to_owned())
            .and_then(|downloads| {
                let drawer = job.options.clients.drawer()?;
                picture::draw(&drawer, model, &job.goal, downloads, cancelled)
            })
            .inspect(|drawing| meter.add(crate::ports::Usage { cost: drawing.cost, ..Default::default() }))
            .map_err(|why| phrase("The picture could not be made: {}", &[&why]));
        check(cancelled)?;
        let answer = drawing.map(|drawing| {
            // The platform shows the picture from its file.
            teller.tell(Told::Picture(drawing.path));
            drawing.answer
        });
        return outcome.words("image", answer);
    }
    if route == Some(Route::Image) {
        return outcome.words(
            "image",
            Ok(t("No picture was drawn: no model for pictures is chosen. Choose one in Settings > Agent > Pictures. On a Claude or ChatGPT plan, pictures are drawn with an OpenRouter or OpenAI key kept beside it.").into()),
        );
    }

    // The browser: the request read into the sheet the run works from.
    let mut understood = String::new();
    let mut stays = false;
    // A skill works on the site the request is about, with no page.
    let mut by_skill = false;
    if let Some(reading) = reading {
        let sheet = wait_for(&reading, Duration::MAX, cancelled)?
            .ok_or_else(|| t("The request could not be understood: the reading stopped").to_owned())
            .and_then(|sheet| sheet);
        let mut sheet = match sheet {
            Ok(sheet) => sheet,
            Err(error) => return outcome.broke(error),
        };
        // One who handed the decisions over since they were asked gave all leave with that.
        if answering && !job.options.decides {
            resume::no_more_leave(&mut sheet, told.carried.as_ref());
        }
        understood = sheet.summary.clone();
        stays = sheet.stays;
        intake::apply(&sheet, &mut task);
        by_skill = intake::by_skill(&sheet, &task);
        // An answer about the page the request was about, with another one in front now: the run goes back to it.
        if stays && let Some(back) = about.back {
            task.start_url = Some(back);
            stays = false;
        }
        tell(teller, &understood, &task);
    }
    let announced = task.start_url.clone();
    let carried = intake::carried(&task, &understood);
    // The conversation goes to the browser only when the message belongs to it.
    task.conversation = conversation_for_browser(routing.as_ref(), &told.browser);
    let gathering = route == Some(Route::Gather);
    // A run that starts on the page the person has open stays there: no page of a web search takes
    // its place. Nor is one opened for a run that a skill does with no page.
    let homeless = !stays && !by_skill && task.start_url.as_deref().is_none_or(search::is_home);
    // The run waits a while for the search only when it needs it to start: to choose where a fact
    // starts, or to tell the model of the pages a gathering is to compare.
    let mut looking = looking;
    let mut found = None;
    if let Some(waiting) = &looking
        && (homeless || gathering)
    {
        found = wait_for(waiting, SEARCH_WAIT, cancelled)?;
    }
    if found.is_some() {
        looking = None;
    }
    if let Some(online) = &found {
        task.web_results = online.hits.iter().map(search::result_line).collect();
        // A fact starts on the page its draft came from, when that page is on the site the request
        // is about (or the sheet named none), else on the search's first page there.
        if homeless && let Some(draft) = &online.draft {
            let site = task
                .start_url
                .as_deref()
                .map(recipes::site_of)
                .unwrap_or_default();
            let page = if site.is_empty() || recipes::site_of(&draft.url) == site {
                Some(draft.url.clone())
            } else {
                search::search_start(task.start_url.as_deref(), &online.hits)
            };
            if page.is_some() {
                task.start_url = page;
            }
        }
    }
    if let (Some(announced), Some(start)) = (&announced, &task.start_url)
        && announced != start
    {
        note(
            teller,
            t("Opening the page the web search found"),
            start.clone(),
        );
    }
    let drafting = match (found, looking) {
        // A draft is checked on its page, which would be opened for that; the skill reads the answer where it is.
        _ if by_skill => None,
        (Some(online), _) => online.draft.map(Drafting::Ready),
        (None, Some(waiting)) => Some(Drafting::Coming(waiting)),
        (None, None) => None,
    };
    let mut journey = Journey::with_draft(drafting);
    journey.stays = stays;
    journey.asking = asking;
    let leg = Leg {
        task,
        model: job.options.driving().to_owned(),
        journey,
        by: "browser",
        carried: Some(carried),
    };
    browse(&job, leg, &bench, folder, &outcome, lines)
}

fn allowed_phrase(kind: Irreversible) -> &'static str {
    match kind {
        Irreversible::Send => t("Sending or submitting"),
        Irreversible::Post => t("Posting"),
        Irreversible::CreateAccount => t("Creating an account"),
        Irreversible::Attest => t("Agreeing, certifying or signing for you"),
        // Never kept: each is its own.
        Irreversible::Pay => t("Paying"),
        Irreversible::Delete => t("Deleting"),
    }
}

/// What the tools let the agent do, a line each, for the router to offer the apps' route with.
/// Every call of one waits for the person's yes.
pub(super) fn offer(tools: &[Tool]) -> Vec<String> {
    let mut lines = Vec::new();
    // A line for each server the person added or connected, with its tools' names.
    let servers = toolbox::servers::lines(tools, route::ASKS_FIRST);
    let more = servers.len().saturating_sub(MAX_OFFERED);
    lines.extend(servers.into_iter().take(MAX_OFFERED));
    if more > 0 {
        lines.push(format!("and {more} more servers"));
    }
    lines
}

#[cfg(test)]
mod tests;
