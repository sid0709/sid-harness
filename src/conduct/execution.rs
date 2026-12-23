use std::{
    collections::HashSet,
    sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError},
    time::{Duration,Instant},
};

use crate::{
    action::Action,
    lookup::Draft,
    observe::Observation,
    ports::ToolPort,
    run::{Agent, Status, Step, StepError},
    task::StopReason,
};

use crate::words::{phrase, t};

use super::{DraftPage, Journey, RunBrowser, closing, inbox::Inbox, watch::run_failure};
use crate::mission::{RunCommand, Told};

/// How long a page the closing actions went to is given to draw before the screen is looked at.
const CLOSING_SETTLE: Duration = Duration::from_millis(700);
/// How long a run waits for the answer to its question for a detail of the person's, once nothing
/// else is left: then it ends for the detail.
const ANSWER_WAIT: Duration = Duration::from_secs(900);

/// The questions the run waits on an answer to.
#[derive(Default)]
struct Asked {
    /// Those whose answers decide whether something is done.
    permissions: HashSet<String>,
    /// The one that waits to let a tool run.
    tool: Option<String>,
}

pub fn run(
    agent: &Agent,
    id: &str,
    browser: &mut dyn RunBrowser,
    commands: &Receiver<RunCommand>,
    tools: &dyn ToolPort,
    journey: &mut Journey,
) -> Result<String, String> {
    run_heard(agent, id, browser, &Inbox::new(commands), tools, journey)
}

/// [`run`], for a run whose tools take up what the person says too (`inbox`).
pub(super) fn run_heard(
    agent: &Agent,
    id: &str,
    browser: &mut dyn RunBrowser,
    commands: &Inbox<'_>,
    tools: &dyn ToolPort,
    journey: &mut Journey,
) -> Result<String, String> {
    let mut results = Vec::new();
    let mut survey = false;
    let mut focus = Vec::new();
    let mut asked = Asked::default();
    let mut offered = HashSet::new();
    let mut plan = None;
    let mut retried = false;
    agent.connect_diagnostics(id,browser);
    loop {
        browser.check()?;
        while let Ok(command) = commands.try_recv() {
            apply(agent, id, command, &mut asked, tools, browser, journey)?;
        }
        // The request, read while the run went on, is told to the run when it is read; the question for what it writes comes with it.
        if let Some(offer) = journey.apply_sheet(agent, id, tools) {
            browser.tell(Told::Question(offer));
        }
        journey.tell_files(|told| browser.tell(told));
        browser.focus_survey(focus.clone());
        let started = Instant::now();
        agent.diagnostic(id, serde_json::json!({"phase":"observe.start","retry":retried}));
        let observed = browser.observe(survey);
        agent.diagnostic(id, serde_json::json!({"phase":"observe","elapsedMs":started.elapsed().as_millis(),
            "ok":observed.is_ok(),"retry":retried,"survey":survey,
            "failure":observed.as_ref().err().map(|e| super::diagnostics::reason(&e.message))}));
        let mut observation = match observed {
            Ok(observation) => { retried = false; observation }
            Err(error) if !retried && error.kind == crate::ports::ErrorKind::Transport
                && super::diagnostics::reason(&error.message) != "offline" => {
                browser.check()?;
                retried = true;
                browser.tell(Told::Progress(t("Waiting for the page to load").into()));
                continue;
            }
            Err(error) => {
                browser.check()?;
                browser.release_pickers();
                browser.hide_cursor();
                journey.waiting = Some(error.message.clone());
                let waiting = Instant::now();
                let held = crate::ending::waiting(&error.message);
                browser.tell(Told::Paused(error.message));
                let command = commands.recv().map_err(|_| "Stopped.".to_owned())?;
                drop(held);
                agent.timed(id, "observe.paused", waiting, None);
                retried = false;
                journey.waiting = None;
                browser.tell(Told::Resumed);
                apply(agent, id, command, &mut asked, tools, browser, journey)?;
                continue;
            }
        };
        observation.results = std::mem::take(&mut results);
        super::research::collect(agent, id, browser, &mut observation)?;
        if let Some(handle)=agent.session(id) && let Some(proof)=handle.lock().unwrap().research.evidence() {
            observation.notes.push(proof);
        }
        browser.check()?;
        journey.page = (observation.url.clone(), observation.title.clone());
        // A draft from the web search ends the run when the page holds it, with no call to the
        // driving model.
        let checked = match journey.draft_for_look() {
            (Some(draft), first) => {
                check_draft(agent, id, browser, &mut observation, &draft, first, journey)?
            }
            (None, _) => None,
        };
        let verification = super::verification::Watch::new(&observation);
        let mut step = match checked {
            Some(step) => {
                journey.checked_draft = true;
                step
            }
            None => {
                let started = Instant::now();
                let step = agent.step(id, observation).map_err(|error| run_failure(&error));
                agent.timed(id, "plan", started, step.as_ref().err().map(String::as_str));
                match step {
                    Ok(step)=>step,
                    Err(error)=> {
                        browser.check()?;
                        if let Some(answer)=super::checkpoint::recover(agent,id) {
                            agent.diagnostic(id,serde_json::json!({"phase":"research.recovered","reasonCode":"plan_error"}));
                            return Err(format!("{error}\n\n{answer}"));
                        }
                        return Err(error);
                    }
                }
            }
        };
        browser.check()?;
        super::verification::resumed(browser, journey, &step);
        if !step.resource_events.is_empty() {
            browser.tell(Told::Resources(std::mem::take(
                &mut step.resource_events,
            )));
        }
        if let Some(milestones) = step.milestones.take()
            && plan.as_ref() != Some(&milestones)
        {
            plan = Some(milestones.clone());
            browser.tell(Told::Plan(milestones));
        }
        if step.status == Status::Working && !step.message.trim().is_empty() {
            browser.tell(Told::Progress(step.message.clone()));
        }
        if step.waiting_for_tool
            && let Some(question) = step.questions.iter().find(|question| question.tool)
            && agent
                .resolve_approved_read(id, &question.id, tools, |event| {
                    browser.tell(Told::Resources(vec![event.clone()]));
                })
                .map_err(|error| error.to_string())?
        {
            continue;
        }
        for question in step.questions.iter().filter(|q| q.answer.is_none()) {
            if question.tool {
                asked.tool = Some(question.id.clone());
            }
            if question.needs_decision() {
                asked.permissions.insert(question.id.clone());
            }
            browser.tell(Told::Question(question.clone()));
        }
        match step.status {
            Status::Done | Status::Stuck => {
                close(agent, id, browser, &step.actions, journey);
                if step.status == Status::Done && let Some(handle) = agent.session(id) {
                    let partial = handle.lock().unwrap().research.has_gaps();
                    if partial {
                        agent.diagnostic(id, serde_json::json!({"phase":"research.delivered","partial":true}));
                    }
                }
                if step.status==Status::Stuck && let Some(answer)=super::checkpoint::recover(agent,id) {
                    agent.diagnostic(id,serde_json::json!({"phase":"research.recovered","reasonCode":"stuck"}));
                    step.answer=Some(format!("{}\n\n{answer}",closing::message(&step)));
                }
                let message = closing::message(&step);
                let done = step.status == Status::Done;
                if done && !journey.keeps_memories {
                    offer(agent, id, browser, &mut offered);
                }
                journey.last = Some(step);
                return if done { Ok(message) } else { Err(message) };
            }
            Status::Working | Status::NeedPerson => {}
        }
        if step.status == Status::Working && !step.waiting_for_tool {
            if !still_goes_out(agent, id, &step, commands, &mut asked, tools, browser, journey)? {
                continue;
            }
            let started = Instant::now();
            agent.diagnostic(id, serde_json::json!({"phase":"actions.start","requested":step.actions.len(),
                "dropped":step.dropped.len()}));
            let acted = browser.act(&step.actions);
            if let Some(event)=browser.take_research_write() && let Some(handle)=agent.session(id) {
                handle.lock().unwrap().research.record(event);
            }
            let elapsed = started.elapsed().as_millis();
            agent.diagnostic(id, serde_json::json!({"phase":"actions","elapsedMs":elapsed,
                "requested":step.actions.len(),"dropped":step.dropped.len(),
                "failure":acted.as_ref().err().map(|e| super::diagnostics::reason(&e.message)),
                "results":acted.as_ref().ok().map(|results| results.iter().map(|r|
                    serde_json::json!({"action":r.id,"ok":r.ok,"elapsedMs":r.ms,"skipped":r.skipped,"resultBytes":r.detail.len(),
                        "failure":super::diagnostics::reason(&r.error)})).collect::<Vec<_>>())}));
            results = acted.map_err(|error| error.message)?;
        }
        if let Some(question) = &step.awaiting {
            // Nothing else is left to do: nothing happens on the page until something comes
            // from the person, or none comes in time and the run ends for the detail.
            browser.release_pickers();
            browser.hide_cursor();
            journey.waiting = Some(step.message.clone());
            let held = crate::ending::waiting(&step.message);
            browser.tell(Told::Awaiting(question.clone()));
            let command = match commands.recv_timeout(ANSWER_WAIT) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Err("Stopped.".into()),
            };
            drop(held);
            journey.waiting = None;
            browser.tell(Told::Resumed);
            match command {
                Some(command) => {
                    apply(agent, id, command, &mut asked, tools, browser, journey)?;
                }
                None => agent.stop_waiting(id).map_err(|error| error.to_string())?,
            }
        } else if step.status == Status::NeedPerson
            || step.waiting_for_tool
            || step.hand.is_some()
            || (!asked.permissions.is_empty() && step.actions.is_empty())
        {
            browser.release_pickers();
            browser.hide_cursor();
            let message = step
                .hand
                .as_ref()
                .or(step.stop.as_ref())
                .map(|stop| {
                    [stop.problem.as_str(), &stop.action]
                        .join(" ")
                        .trim()
                        .to_owned()
                })
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| step.message.clone());
            journey.waiting = Some(message.clone());
            // The person's hand on the page: watched until it is done (`verification.rs`).
            if step.hand.is_some() {
                let command = verification.wait(agent, id, browser, commands, &message, journey)?;
                journey.waiting = None;
                if let Some(command) = command {
                    apply(agent, id, command, &mut asked, tools, browser, journey)?;
                }
                survey = false;
                focus.clear();
                continue;
            }
            let stopped = step.status == Status::NeedPerson;
            if stopped && !journey.keeps_memories {
                offer(agent, id, browser, &mut offered);
            }
            let held = crate::ending::waiting(&message);
            browser.tell(Told::Paused(message));
            if let Some(question) = stopped_on_fact(&step) {
                browser.tell(Told::Fact(question));
            }
            let command = loop {
                match commands.recv().map_err(|_| "Stopped.".to_owned())? {
                    // A detail left unanswered while the run is stopped changes nothing yet:
                    // it goes on once the person says so.
                    RunCommand::Skip { id: question } if stopped => {
                        agent
                            .decline(id, &question)
                            .map_err(|error| error.to_string())?;
                    }
                    command => break command,
                }
            };
            drop(held);
            journey.waiting = None;
            browser.tell(Told::Resumed);
            if stopped {
                agent.resume(id).map_err(|error| error.to_string())?;
            }
            apply(agent, id, command, &mut asked, tools, browser, journey)?;
        } else if step.actions.is_empty() {
            browser.wait(Duration::from_millis(180))?;
        }
        survey = step.survey;
        focus = step.survey_focus;
    }
}

/// Checks the search's draft on the page looked at. On the first look a draft the page does not
/// hold gets a second chance: on the page it came from, when the run may go there, or on this page
/// looked at again.
fn check_draft(
    agent: &Agent,
    id: &str,
    browser: &mut dyn RunBrowser,
    observation: &mut Observation,
    draft: &Draft,
    first: bool,
    journey: &mut Journey,
) -> Result<Option<Step>, String> {
    let failed = |error: StepError| phrase("The draft could not be checked: {}", &[&error]);
    let ended = agent
        .check_draft(id, observation, draft, !first)
        .map_err(failed)?;
    if ended.is_some() || !first {
        return Ok(ended);
    }
    let results = std::mem::take(&mut observation.results);
    match journey.may_open(&observation.url, &draft.url) {
        DraftPage::Shown => {
            *observation = browser.observe(false).map_err(|error| error.message)?;
        }
        DraftPage::Open => {
            browser.open(&draft.url).map_err(|error| {
                phrase("The page of the draft could not be opened: {}", &[&error])
            })?;
            *observation = browser.observe(false).map_err(|error| error.message)?;
        }
        DraftPage::Elsewhere => {}
    }
    observation.results = results;
    journey.page = (observation.url.clone(), observation.title.clone());
    agent
        .check_draft(id, observation, draft, true)
        .map_err(failed)
}

/// Does what a finished run still does on the page, such as a scroll to the line the answer was
/// read from, then looks once at the screen that leaves, which the run's folder keeps.
fn close(
    agent: &Agent,
    id: &str,
    browser: &mut dyn RunBrowser,
    actions: &[Action],
    journey: &mut Journey,
) {
    for action in actions {
        if browser.act(std::slice::from_ref(action)).is_err() {
            return;
        }
    }
    if browser.wait(CLOSING_SETTLE).is_ok()
        && let Ok(look) = browser.observe(false)
    {
        agent.record_closing(id, &look.screenshot, &look.url, &look.title);
        journey.page = (look.url, look.title);
    }
    browser.hide_cursor();
}

/// Offers the person, once each, the answers the run typed that their vault does not have.
fn offer(agent: &Agent, id: &str, browser: &dyn RunBrowser, offered: &mut HashSet<(String, String)>) {
    let new: Vec<_> = crate::learn::keepable(agent.proposals(id))
        .into_iter()
        .filter(|proposal| offered.insert((proposal.title.clone(), proposal.text.clone())))
        .collect();
    if !new.is_empty() {
        browser.tell(Told::Proposals(new));
    }
}

/// The yes-or-no question about the person a run stopped on, when it stopped for a detail the
/// vault does not have and asked it with no card of its own: it is answered with a button.
fn stopped_on_fact(step: &Step) -> Option<String> {
    if step.status != Status::NeedPerson || step.stop.as_ref()?.reason != StopReason::MissingDetail
    {
        return None;
    }
    let open = step
        .report
        .as_ref()?
        .questions
        .iter()
        .rev()
        .find(|question| question.answer.is_none())?;
    (open.about.is_empty() && crate::run::is_yes_no(&open.text)).then(|| open.text.clone())
}

/// Takes what came from the person during a model call, and says whether the batch it planned still goes out. What they
/// said takes priority over it, unless they ask for just what it does: the run reads it with the next look all the same.
#[allow(clippy::too_many_arguments)]
fn still_goes_out(
    agent: &Agent,
    id: &str,
    step: &Step,
    commands: &Inbox<'_>,
    asked: &mut Asked,
    tools: &dyn ToolPort,
    browser: &dyn RunBrowser,
    journey: &Journey,
) -> Result<bool, String> {
    let (mut heard, mut goes_out) = (false, true);
    loop {
        let command = match commands.try_recv() {
            Ok(command) => command,
            Err(TryRecvError::Disconnected) if !heard => return Err("Stopped.".into()),
            Err(_) => return Ok(goes_out),
        };
        heard = true;
        let wish = match &command {
            RunCommand::Message { text } if goes_out && !journey.brings_files() => Some(text.clone()),
            _ => None,
        };
        // Asked while the message is taken in, which asks the decision model as well.
        goes_out = std::thread::scope(|scope| {
            let same = wish.as_deref().map(|text| scope.spawn(move || agent.asks_for_just_that(id, text, step)));
            apply(agent, id, command, asked, tools, browser, journey)?;
            Ok::<bool, String>(same.is_some_and(|same| same.join().unwrap_or(false)))
        })?;
    }
}

fn apply(
    agent: &Agent,
    id: &str,
    command: RunCommand,
    asked: &mut Asked,
    tools: &dyn ToolPort,
    browser: &dyn RunBrowser,
    journey: &Journey,
) -> Result<(), String> {
    match command {
        RunCommand::Message { text } => agent.say(id, &journey.heard(&text)),
        RunCommand::Answer {
            id: question,
            text,
            allow,
        } => {
            if let Some(allow) = allow {
                asked.permissions.remove(&question);
                if asked.tool.as_deref() == Some(&question) {
                    asked.tool = None;
                    browser.check()?;
                    return agent
                        .resolve_tool(id, &question, allow, tools, |event| {
                            browser.tell(Told::Resources(vec![event.clone()]));
                        })
                        .map_err(|error| error.to_string());
                }
            }
            let heard = agent.answer_decided(id, &question, &journey.answered(text), allow);
            if heard.is_ok() {
                for line in journey.keep_grants(agent, id) {
                    browser.tell(Told::Note {
                        text: line,
                        detail: String::new(),
                    });
                }
            }
            heard
        }
        RunCommand::Skip { id: question } => {
            asked.permissions.remove(&question);
            agent.decline(id, &question)
        }
        RunCommand::Private {
            id: question,
            key,
            label,
            value,
        } => {
            browser.keep_secret(&key, &value);
            agent.answer_private(id, &question, &key, &label)
        }
        RunCommand::Continue => agent.say(
            id,
            "I’m ready for you to continue. Check the page as it is now.",
        ),
    }
    .map_err(|error| error.to_string())
}
