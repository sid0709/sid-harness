use std::{
    collections::HashSet,
    sync::mpsc::Receiver,
    time::{Duration,Instant},
};

use crate::{
    ports::ToolPort,
    run::{Agent, Status},
};

use crate::words::t;

use super::{Journey, RunBrowser, closing, inbox::Inbox, watch::run_failure};
use crate::mission::{Reached, RunCommand, Told};

mod calls;
mod draft;
mod heard;
mod leaving;
mod secure_form;

use draft::check_draft;
use heard::{apply, still_goes_out};
use leaving::{close, offer};
pub(super) use leaving::stopped_on_fact;
use secure_form::{Desk, Forms, Hand, Talk, Word};

/// How long a run waits for the answer to its question for a detail of the person's, once nothing
/// else is left: then it ends for the detail.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(900);

/// The questions the run waits on an answer to.
#[derive(Default)]
struct Asked {
    /// Those whose answers decide whether something is done.
    permissions: HashSet<String>,
    /// The one that waits to let a tool run.
    tool: Option<String>,
}

/// What the run's secure form is shown and filled in with.
fn desk<'a, 'c>(agent: &'a Agent, id: &'a str, browser: &'a mut dyn RunBrowser, commands: &'a Inbox<'c>) -> Desk<'a, 'c> {
    Desk { agent, id, browser, commands, stopped: false }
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
    let mut forms = Forms::new(journey.form_wait);
    let mut offered = HashSet::new();
    let mut plan = None;
    let mut retried = false;
    agent.connect_diagnostics(id,browser);
    loop {
        browser.check()?;
        while let Ok(command) = commands.try_recv() {
            // What they do with the form is a word of theirs too, though it goes to the form alone.
            journey.asking.heard(&command);
            if let Some(command) = forms.hear(&mut desk(agent, id, browser, commands), command)? {
                apply(agent, id, command, &mut asked, tools, browser, journey)?;
            }
        }
        if forms.has_typed() {
            journey.asking.came_to(Reached::Acted, |told| browser.tell(told));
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
                journey.asking.heard(&command);
                if let Some(command) = forms.hear(&mut desk(agent, id, browser, commands), command)? {
                    apply(agent, id, command, &mut asked, tools, browser, journey)?;
                }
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
        // What the person meant is asked before the first action goes out, or not at all (`unclear`).
        if journey.asking.asks_instead_of(&step, commands) {
            return Ok(String::new());
        }
        journey.asking.came_to(Reached::Started, |told| browser.tell(told));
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
            && calls::make(agent, id, browser, commands, &mut asked, tools, journey, &question.id)?
        {
            journey.asking.came_to(Reached::Acted, |told| browser.tell(told));
            continue;
        }
        forms.tidy(&mut desk(agent, id, browser, commands), &step, &journey.page.0)?;
        let mut refused = HashSet::new();
        for question in step.questions.iter().filter(|q| q.answer.is_none()) {
            if forms.refuses(&desk(agent, id, browser, commands), question, &journey.page.0)? {
                refused.insert(question.id.clone());
                continue;
            }
            if question.tool {
                asked.tool = Some(question.id.clone());
            }
            if question.needs_decision() {
                asked.permissions.insert(question.id.clone());
            }
            browser.tell(Told::Question(question.clone()));
        }
        if !matches!(step.status, Status::Done | Status::Stuck) {
            forms.ask(&mut desk(agent, id, browser, commands), &journey.page.0, step.awaiting.is_some())?;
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
            journey.asking.goes_out(&step, |told| browser.tell(told));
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
            forms.acted(&mut desk(agent, id, browser, commands), &step.actions, &results);
        }
        if let Some(question) = step.awaiting.as_ref().filter(|question| !refused.contains(*question)) {
            // Nothing else is left to do: nothing happens on the page until something comes
            // from the person, or none comes in time and the run ends for the detail.
            browser.release_pickers();
            browser.hide_cursor();
            journey.waiting = Some(step.message.clone());
            let held = crate::ending::waiting(&step.message);
            browser.tell(Told::Awaiting(question.clone()));
            let word = forms.word(&mut desk(agent, id, browser, commands), Some(ANSWER_WAIT))?;
            drop(held);
            journey.waiting = None;
            browser.tell(Told::Resumed);
            match word {
                Word::Said(command) => {
                    apply(agent, id, command, &mut asked, tools, browser, journey)?;
                }
                Word::Late => agent.stop_waiting(id).map_err(|error| error.to_string())?,
                Word::Settled => {}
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
            if let Some(stop) = &step.hand {
                let mut talk = Talk { asked: &mut asked, tools, journey: &mut *journey, message: &message };
                let command = match forms.hand_over(&mut desk(agent, id, browser, commands), stop, &mut talk)? {
                    Hand::Goes(command) => command,
                    Hand::Theirs => verification.wait(agent, id, browser, commands, &message, journey)?,
                };
                journey.waiting = None;
                if let Some(command) = command
                    && let Some(command) = forms.hear(&mut desk(agent, id, browser, commands), command)?
                {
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
            let answers = journey.asking.answers_for(&step, &journey.page);
            let command = loop {
                match forms.word(&mut Desk { stopped, ..desk(agent, id, browser, commands) }, None)? {
                    // A detail left unanswered while the run is stopped changes nothing yet:
                    // it goes on once the person says so.
                    Word::Said(RunCommand::Skip { id: question }) if stopped => {
                        agent
                            .decline(id, &question)
                            .map_err(|error| error.to_string())?;
                        forms.tidy(&mut desk(agent, id, browser, commands), &step, &journey.page.0)?;
                    }
                    Word::Said(command) => break Some(command),
                    // Given in the form, which let the run go on.
                    Word::Settled => break None,
                    Word::Late => {}
                }
            };
            drop((held, answers));
            journey.waiting = None;
            browser.tell(Told::Resumed);
            if step.waiting_for_tool {
                journey.asking.came_to(Reached::Acted, |told| browser.tell(told));
            }
            if let Some(command) = command {
                if stopped {
                    agent.resume(id).map_err(|error| error.to_string())?;
                }
                apply(agent, id, command, &mut asked, tools, browser, journey)?;
            }
        } else if step.actions.is_empty() {
            browser.wait(Duration::from_millis(180))?;
        }
        survey = step.survey;
        focus = step.survey_focus;
    }
}
