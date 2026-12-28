//! The loop: one step from an observation to the next batch of actions, with the stall checks,
//! the gate slot, and the end of the run.

mod by_hand;
mod config;
mod control;
mod drafts;
mod filled;
mod finish;
mod forms;
mod guides;
mod keyed;
mod limits;
mod look;
mod misfiled;
mod model_step;
mod observation;
mod planners;
pub(crate) mod private_form;
mod question;
mod reply;
mod sign_in;
mod standing;
mod unread;
mod verification;

pub use by_hand::Typing;
pub use config::Config;
pub(crate) use standing::Instruction;
pub(crate) use unread::Unread;
use observation::*;
pub(crate) use observation::MAX_ABOUT_CHARS;
pub use question::{Choice, MAX_CHOICE_DETAIL, MAX_CHOICE_LABEL, MAX_CHOICES, MAX_WHY, Question, is_yes_no, offered};

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::action::{self, Action, Kind};
use crate::change;
use crate::focus;
use crate::lookup::{self, Confirmation, Draft};
use crate::map::{self, SettledMap};
use crate::mark;
use crate::memory::{self, Turn};
use crate::model::{self, REPLY_SCHEMA_NAME};
use crate::plans;
use crate::prompt;
use crate::recover;
use crate::review;
use crate::observe::{self, ActionResult, Observation};
use crate::ports::{Browser, Decider, Error, ErrorKind, Message, Model, Role, Usage};
use crate::profile::Profile;
use crate::progress;
use crate::report::Report;
use crate::session::{Awaiting, FailedAttempt, Session};
use crate::task::{Allowance, Autonomy, Irreversible, StopReason, Task};
use crate::todo::FieldState;
use crate::trace::{self, ModelCall, SessionTrace, StartTrace, StepTrace, Tracer};

/// What the run does next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Carry out the actions and send the next look.
    #[default]
    Working,
    /// The task is complete.
    Done,
    /// Something only the person can do.
    NeedPerson,
    /// The run cannot make progress.
    Stuck,
}

/// Why a run ended without being done: what the person must do, in their words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StopInfo {
    pub reason: StopReason,
    /// What is in the way.
    pub problem: String,
    /// What the person can do about it.
    pub action: String,
}

/// The harness's answer to one look: what to do next, and how the run stands.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub status: Status,
    /// One line for the person.
    pub message: String,
    /// With a status that ends the run: the answer to what the task asks, in words read from
    /// the page, or what was found so far when the run stops short.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<StopInfo>,
    /// Run in order; then the browser sends a new look.
    pub actions: Vec<Action>,
    /// This step's place in the run, from 1.
    pub number: u32,
    /// Resource activity recorded while producing this step.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_events: Vec<crate::resource::ResourceEvent>,
    /// The run is waiting for the host to resolve a connected-tool question.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waiting_for_tool: bool,
    pub usage: Usage,
    /// Which actions the harness refused to send, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<String>,
    /// Asks the browser to make its next look a survey of the whole page.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub survey: bool,
    /// With `survey`, where the fields still to fill lie on the page (screenshot pixels from its
    /// top): the survey adds a screen centred on one that none of its screens shows clear of the
    /// window's edges.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub survey_focus: Vec<f64>,
    /// The run's to-do list of the page, when it changed: each field as the model read it on its
    /// last survey and the reviews corrected it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldState>,
    /// The parts of the page the model settled, when they changed: the browser paints them on
    /// the map the person sees and does not photograph them again in the next survey. An empty
    /// map says nothing is settled any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled: Option<SettledMap>,
    /// The questions asked of the person this step. The run goes on; an answer comes back
    /// through `Agent::answer`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
    /// The question the run waits for the person's answer to (`Question::id`), with nothing else it
    /// can do meanwhile: the step has no actions. The runner looks again once something comes from the
    /// person (the answer, or any message), or tells the harness that nothing came in time
    /// (`Agent::stop_waiting`), and the run then ends for the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awaiting: Option<String>,
    /// The person's own hand the run waits for on the page (`gate::hold_for_hand`): why, and what they should do. The
    /// step has no action but the scrolls that bring it into view. The runner looks again, quietly, until the page moves
    /// on (`Agent::waiting_unchanged`), a message comes, or the wait is over (`Agent::stop_waiting`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hand: Option<StopInfo>,
    /// For a task in milestones: the list as it stands after this step (`milestones.rs`), for the runner to tell the
    /// person when it changed. `None` on a step the model did not answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestones: Option<crate::milestones::Milestones>,
    /// With a status that ends the run: the whole picture for the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<Report>,
}

/// Why a step could not be answered.
#[derive(Debug)]
pub enum StepError {
    NoSession,
    SessionOver,
    BadObservation(String),
    Model(Error),
    Reply(String),
    Browser(Error),
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StepError::NoSession => write!(f, "no such session"),
            StepError::SessionOver => write!(f, "the run has ended"),
            StepError::BadObservation(why) => write!(f, "bad observation: {why}"),
            StepError::Model(err) => write!(f, "model: {err}"),
            StepError::Reply(why) => write!(f, "reply: {why}"),
            StepError::Browser(err) => write!(f, "browser: {err}"),
        }
    }
}

impl std::error::Error for StepError {}

/// Runs tasks. It holds no state beyond its live sessions, so any number of runs go at once,
/// each on its own session.
pub struct Agent {
    pub(crate) config: Config,
    pub(crate) model: Arc<dyn Model + Send + Sync>,
    /// The model that reads CAPTCHA pictures for the run (`with_captcha_model`), when the driving
    /// model asks with the `captcha` action.
    pub(crate) captcha: Option<Arc<dyn Model + Send + Sync>>,
    /// The model that writes the handoff summary of what a fold takes away, when it is not the
    /// driving model (`with_summarizer`). Shared with the thread that writes it ahead.
    pub(crate) summarizer: Option<Arc<dyn Model + Send + Sync>>,
    /// A stronger model that plans the one step after a control was found going round in circles
    /// (`with_escalation`, `progress.rs`), when the driving model is not already the strongest
    /// there is. Without one the brake tells the same model, with a picture.
    pub(crate) escalation: Option<Arc<dyn Model + Send + Sync>>,
    /// The model a step the driving model failed is left to (`with_stand_in`). Without one it is the stronger model, when there
    /// is one, else the step ends with the error.
    pub(crate) stand_in: Option<Arc<dyn Model + Send + Sync>>,
    /// The model that plans a task's milestones again in the middle of a run (`replan.rs`), when it is not the driving
    /// model (`with_planner`). Shared with the thread that asks it.
    pub(crate) planner: Option<Arc<dyn Model + Send + Sync>>,
    /// The decision model that checks the screen between batches of a plan and reviews what the
    /// plan filled in; `None` turns both off. Shared with the threads the reviews run on.
    pub(crate) decider: Option<Arc<dyn Decider + Send + Sync>>,
    /// Writes every step to disk, when a trace folder is set (`with_trace_dir`).
    pub(crate) trace: Option<Tracer>,
    /// The files of the chat, which its runs work with (`with_files`).
    files: Option<crate::work::Workspace>,
    sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
}

impl Agent {
    pub fn new(config: Config, model: Box<dyn Model + Send + Sync>) -> Self {
        Agent { config, model: Arc::from(model), captcha: None, summarizer: None, escalation: None, stand_in: None, planner: None, decider: None, trace: None, files: None, sessions: Mutex::new(HashMap::new()) }
    }

    /// Has another model than the driving one plan the milestones again when a result says the plan may not hold: the
    /// model that wrote them at the start.
    pub fn with_planner(mut self, model: Box<dyn Model + Send + Sync>) -> Self {
        self.planner = Some(Arc::from(model));
        self
    }

    /// Has another model than the driving one write the summaries of folded history.
    pub fn with_summarizer(mut self, model: Box<dyn Model + Send + Sync>) -> Self {
        self.summarizer = Some(Arc::from(model));
        self
    }

    /// Wires in a stronger model for the step after a control the run keeps changing was told to the
    /// driving model: the same prompt, the picture and the history of the circle, once, and then the
    /// driving model goes on.
    pub fn with_escalation(mut self, model: Box<dyn Model + Send + Sync>) -> Self {
        self.escalation = Some(Arc::from(model));
        self
    }

    /// Gives the runs the files of the chat: they are told of them at each look, and attach them to pages by their names.
    pub fn with_files(mut self, files: crate::work::Workspace) -> Self {
        self.files = Some(files);
        self
    }

    /// Wires in the model that takes a step the driving model failed (a request nothing answers, a reply that never fits), in
    /// place of ending the run. One of another provider is worth most: a provider that is down takes all its models with it.
    pub fn with_stand_in(mut self, model: Box<dyn Model + Send + Sync>) -> Self {
        self.stand_in = Some(Arc::from(model));
        self
    }

    /// Wires in the model that reads CAPTCHA pictures (the characters of an image, or what its
    /// pictures show) for the run's `captcha` action.
    pub fn with_captcha_model(mut self, model: Box<dyn Model + Send + Sync>) -> Self {
        self.captcha = Some(Arc::from(model));
        self
    }

    /// Wires in the decision model that checks the screen after each batch of a plan, so the
    /// next batch can go out without the driving model looking again.
    pub fn with_decider(mut self, decider: Box<dyn Decider + Send + Sync>) -> Self {
        self.decider = Some(Arc::from(decider));
        self
    }

    /// The live session with this id.
    pub(crate) fn session(&self, id: &str) -> Option<Arc<Mutex<Session>>> {
        self.sessions.lock().unwrap().get(id).cloned()
    }

    /// Begins a run and returns its id.
    pub fn start(&self, mut task: Task, profile: Profile) -> String {
        // DOM mode plans from the map, never from screens of a survey.
        if task.dom_mode() {
            task.survey = false;
        }
        let mut session = Session::new(task, profile);
        session.files = self.files.clone();
        // The skills the request names (`skill::named`), then those the run is to begin with (`Task::skills_first`), come with the
        // first look, with no step spent asking for them. The person's own word goes before what was made of it: a request for an
        // Excel file in their drive was read as one for the two services, which left no room for how such a file is made (2026-12-28).
        let mut first: Vec<String> = crate::skill::named(&session.task.goal, &session.task.skills).into_iter().map(|skill| skill.name.clone()).collect();
        for name in &session.task.skills_first {
            if !first.contains(name) {
                first.push(name.clone());
            }
        }
        for name in first.iter().take(crate::skill::MAX_READ) {
            session.read_skill(name);
        }
        let id = session.id.clone();
        self.trace_start(&session);
        self.sessions.lock().unwrap().insert(id.clone(), Arc::new(Mutex::new(session)));
        id
    }

    /// Writes the run's start and the prompt into the trace, when there is one. A trace that
    /// cannot be written never stops a run.
    fn trace_start(&self, session: &Session) {
        let Some(tracer) = &self.trace else { return };
        let system = prompt::system_prompt(&session.task, &session.profile, &self.config, self.checks_available()) + &prompt::own_part(&session.task);
        let info = SessionTrace {
            started: trace::rfc3339(session.created),
            start: StartTrace {
                url: session.task.start_url.as_deref().unwrap_or(""),
                goal: &session.task.goal,
                survey: session.task.survey,
                mode: session.task.mode,
                max_steps: session.task.persistence.max_steps,
            },
            model: self.model.name(),
            captcha_model: self.captcha.as_ref().map(|m| m.name().to_string()).unwrap_or_default(),
            screen_model: self.decider.as_ref().map(|d| d.name().to_string()).unwrap_or_default(),
            config: &self.config,
        };
        let _ = tracer.record_session(&session.id, &system, &info);
    }

    /// Answers one look with the next actions.
    pub fn step(&self, id: &str, mut obs: Observation) -> Result<Step, StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        if let Some(pending) = &s.pending_tool {
            let step = pending.step(s.step);
            s.unread.hold(&mut obs);
            return Ok(step);
        }
        if s.tool_running {
            s.unread.hold(&mut obs);
            return Ok(Step { number: s.step, waiting_for_tool: true, ..Step::default() });
        }
        // The next of the calls the model asked for together, with no model call; a message from the person comes first.
        if !s.inbox.is_empty() && !s.queued_tools.is_empty() {
            s.drop_calls(crate::tools::PERSON_WROTE);
        }
        if let Some(question) = s.next_queued() {
            s.unread.hold(&mut obs);
            return Ok(Step { status: Status::Working, number: s.step, questions: vec![question], waiting_for_tool: true, ..Step::default() });
        }
        let first_event = s.resource_events.len();
        let url = obs.url.clone();
        let mut step = self.step_locked(&mut s, obs)?;
        step.resource_events = s.resource_events[first_event..].to_vec();
        // Every answer that asks for a survey says where the fields still to fill lie, however
        // it was made (the model, a check).
        if step.survey {
            step.survey_focus = s.survey_focus(&url);
        }
        step.fields = s.take_fields();
        // Every answer carries the settled parts when they changed, however it was made.
        step.settled = s.take_settled_map();
        if step.status != Status::Working {
            s.last_status = step.status;
            s.last_stop = step.stop.clone();
            step.report = Some(s.report(step.status, step.stop.clone()));
        }
        Ok(step)
    }

}

/// Runs a session to its end against a browser: look, step, act, and look again with the results,
/// until the run is no longer working. Returns the step that ended it.
pub fn drive(agent: &Agent, id: &str, browser: &mut dyn Browser) -> Result<Step, StepError> {
    let mut results = Vec::new();
    let mut survey = false;
    loop {
        let mut obs = browser.observe(survey).map_err(StepError::Browser)?;
        obs.results = std::mem::take(&mut results);
        let step = agent.step(id, obs)?;
        if step.status != Status::Working || step.waiting_for_tool {
            return Ok(step);
        }
        results = browser.act(&step.actions).map_err(StepError::Browser)?;
        survey = step.survey;
    }
}

pub const MAX_MESSAGE_CHARS: usize = crate::TEXT_CHARS;
pub const MAX_CLOSING_FRAMES: usize = 3;

#[cfg(test)]
mod tests;
