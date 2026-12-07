//! The loop: one step from an observation to the next batch of actions, with the stall checks,
//! the gate slot, and the end of the run.

mod control;
mod drafts;
mod finish;
mod look;
mod model_step;
mod observation;
mod reply;

use observation::*;

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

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
use crate::verify::Thresholds;

/// The knobs of the loop.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// The most actions one reply may plan.
    pub max_actions: usize,
    /// The most actions that go out without a check of the screen between them.
    pub unchecked_actions: usize,
    /// How many steps in a row the screen may stay the same before the run ends as stuck.
    pub max_stale: u32,
    /// How many model steps in a row may end with the same action failing before the
    /// run ends as stuck. 0 turns the check off.
    pub max_failed_steps: u32,
    /// The most actions that run before the screen is checked, when a decision model is wired
    /// in (`Agent::with_decider`). 0 turns the checks off.
    pub chunk_actions: usize,
    /// What a checked screen must show for the plan to go on, and when to wait for the page
    /// instead.
    pub checkpoint: Thresholds,
    /// How long one wait for a loading page is.
    pub load_wait: Duration,
    /// How many times the run may flip a tick, or type the same text, on one control before the
    /// model is told it goes round in circles, and before the run ends for it (`progress.rs`);
    /// 0 turns either off.
    pub repeat_warn: u32,
    pub repeat_stop: u32,
    /// How many looks in a row may show a page the decision model says is still loading (or blank) before the
    /// model is told so (`Agent::page_loading`); each is waited out with no model call, for `hollow_wait_ms`
    /// times the number of the wait, at most `hollow_wait_max_ms`.
    pub hollow_waits: u32,
    pub hollow_wait_ms: u64,
    pub hollow_wait_max_ms: u64,
    /// The longest a look waits for the reviews of the last plan's zones that are still running;
    /// what has not come back by then is picked up at the look after.
    pub review_wait: Duration,
    /// How many of the newest turns keep their screenshots in the history.
    pub keep_images: usize,
    /// How many of the newest turns stay in full when the history is compacted.
    pub keep_turns: usize,
    /// The token budget the history is compacted to stay under.
    pub history_tokens: usize,
    /// How far below the budget a compaction folds, as a fraction of it. A fold that stopped just
    /// under the budget would be followed by another at the next step, and each fold changes the
    /// start of the prompt and with it what the provider has cached.
    pub history_headroom: f64,
    /// Whether a fold has a model write a handoff summary of what it folds away (`summary.rs`),
    /// instead of keeping one line a turn.
    pub summary_fold: bool,
    /// The share of the budget at which the summary of the turns a fold will take is begun, on
    /// a thread of its own, so it is ready when the fold comes.
    pub summary_ahead: f64,
    /// How many times a "done" the screen does not confirm is sent back to the model before the
    /// run is reported as one that could not confirm; negative accepts every "done".
    pub done_passes: i32,
    /// How sure the checker must be that the screen shows the task done (a probability).
    pub done_confirm: f64,
    /// How many times a stop for the person is sent back, to finish everything that does not
    /// need them first; 0 accepts every stop at once.
    pub stop_passes: u32,
    /// How sure the decision model must be that a field the model read as empty is one only the
    /// person can fill (a probability) for a stop to stand with it empty.
    pub person_field: f64,
    /// How sure the decision model must be that a check the person must pass by hand is on
    /// screen for a stop with reason captcha to stand; below it the stop is sent back once, to
    /// press the button that sends the page first. 0 takes the model's word.
    pub captcha_confirm: f64,
    /// Whether the screen is checked on a thread of its own while the next batch of a plan runs,
    /// when that batch does nothing that cannot be taken back (`verify::defer_check`). Off, every
    /// check is waited for before the next batch goes out.
    pub defer_checks: bool,
    /// Whether a page the person has had filled before, seen again in the same state, is planned from the plan
    /// that carried it on (`plans.rs`) and not by the driving model. Off, every page is planned by the model.
    pub replay: bool,
    /// Whether the run waits for the person to answer a question for a detail of theirs (`Question::about`)
    /// instead of ending for it, and holds the click that would leave the page it was asked on: on when someone
    /// is there to answer (the app's chat, `--answer-wait`); off for the bench and the command line, where a
    /// stop for a missing detail ends the run as it always did.
    pub answer_waits: bool,
    /// The time given for the whole task, when it has one (the bench passes its limit, `--budget`; the app's missions have none unless
    /// the person sets one). The model is told when part of it is used (`budget_converge_at`, `budget_last_at`, as shares of it), and
    /// at `budget_end_at` the run ends with the model's best-supported answer, so that no answer it had is lost to a clock it could not see.
    pub budget: Option<Duration>,
    pub budget_converge_at: f64,
    pub budget_last_at: f64,
    pub budget_end_at: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            max_actions: 30,
            unchecked_actions: 6,
            max_stale: 6,
            max_failed_steps: 3,
            chunk_actions: 6,
            checkpoint: Thresholds::default(),
            load_wait: Duration::from_secs(1),
            repeat_warn: 3,
            repeat_stop: 5,
            hollow_waits: 6,
            hollow_wait_ms: 500,
            hollow_wait_max_ms: 3_000,
            review_wait: Duration::from_secs(6),
            keep_images: 0,
            keep_turns: 8,
            history_tokens: 30_000,
            history_headroom: 0.5,
            summary_fold: true,
            summary_ahead: 0.85,
            done_passes: 2,
            done_confirm: 0.7,
            stop_passes: 2,
            person_field: 0.5,
            captcha_confirm: 0.7,
            defer_checks: true,
            replay: true,
            answer_waits: false,
            budget: None,
            budget_converge_at: 0.5,
            budget_last_at: 0.8,
            budget_end_at: 0.92,
        }
    }
}

impl Config {
    /// The most actions one reply may plan: `max_actions` when the screen is checked between
    /// batches, else no more than go out without a check.
    pub fn plan_limit(&self, checks: bool) -> usize {
        if checks { self.max_actions } else { self.max_actions.min(self.unchecked_actions) }
    }
}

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

/// A question for the person. Most the run goes on without an answer to: the model chose the most
/// likely answer meanwhile. One for a detail of theirs that a form needs (`about`) is what the run
/// cannot make up: it goes on with the rest of the page, and waits for the answer before it leaves
/// it (`gate::hold_for_answer`). An answer, when one comes (`Agent::answer`), reaches the model as a
/// message, and it redoes what the answer changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    /// Given by the harness, as `q<n>`.
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// Set when the question asks leave for an action that cannot be taken back: a yes or no
    /// answer sets what the run may do (`Agent::allow`, `Agent::forbid`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allows: Option<Irreversible>,
    /// Set when the question asks leave to type one of the person's vault details, by its key:
    /// a yes or no answer sets whether the run may (`Session::allow_vault`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault: Option<String>,
    /// For a detail of the person's that a form needs: what their details call it ("Mobile phone
    /// number"), which the app keeps the answer under, so that later runs have it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// The answers the page offers for it, when it offers a list: the app shows them as buttons.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Kept private (an identity, government, account or licence number): the app keeps the answer
    /// as a private detail, and the model types it by its key and never reads it (`Agent::answer_private`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// This question approves a pending connected-tool call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tool: bool,
    /// The page a question for a detail was asked on, without its fragment: the click that would
    /// leave it waits for the answer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
}

impl Question {
    pub fn needs_decision(&self) -> bool {
        self.allows.is_some() || self.vault.is_some() || self.tool
    }

    /// A question for a detail of the person's that is still open.
    pub fn waits(&self) -> bool {
        !self.about.is_empty() && self.answer.is_none()
    }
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
    /// The model that writes the handoff summary of what a fold takes away, when it is not the
    /// driving model (`with_summarizer`). Shared with the thread that writes it ahead.
    pub(crate) summarizer: Option<Arc<dyn Model + Send + Sync>>,
    /// A stronger model that plans the one step after a control was found going round in circles
    /// (`with_escalation`, `progress.rs`), when the driving model is not already the strongest
    /// there is. Without one the brake tells the same model, with a picture.
    pub(crate) escalation: Option<Arc<dyn Model + Send + Sync>>,
    /// The model that plans a task's milestones again in the middle of a run (`replan.rs`), when it is not the driving
    /// model (`with_planner`). Shared with the thread that asks it.
    pub(crate) planner: Option<Arc<dyn Model + Send + Sync>>,
    /// The decision model that checks the screen between batches of a plan and reviews what the
    /// plan filled in; `None` turns both off. Shared with the threads the reviews run on.
    pub(crate) decider: Option<Arc<dyn Decider + Send + Sync>>,
    /// Writes every step to disk, when a trace folder is set (`with_trace_dir`).
    pub(crate) trace: Option<Tracer>,
    sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
}

impl Agent {
    pub fn new(config: Config, model: Box<dyn Model + Send + Sync>) -> Self {
        Agent { config, model: Arc::from(model), summarizer: None, escalation: None, planner: None, decider: None, trace: None, sessions: Mutex::new(HashMap::new()) }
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
        let session = Session::new(task, profile);
        let id = session.id.clone();
        self.trace_start(&session);
        self.sessions.lock().unwrap().insert(id.clone(), Arc::new(Mutex::new(session)));
        id
    }

    /// Writes the run's start and the prompt into the trace, when there is one. A trace that
    /// cannot be written never stops a run.
    fn trace_start(&self, session: &Session) {
        let Some(tracer) = &self.trace else { return };
        let system = prompt::system_prompt(&session.task, &session.profile, &self.config, self.checks_available());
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
            screen_model: self.decider.as_ref().map(|d| d.name().to_string()).unwrap_or_default(),
            config: &self.config,
        };
        let _ = tracer.record_session(&session.id, &system, &info);
    }

    /// Answers one look with the next actions.
    pub fn step(&self, id: &str, obs: Observation) -> Result<Step, StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        if let Some(pending) = &s.pending_tool {
            return Ok(pending.step(s.step));
        }
        if s.tool_running {
            return Ok(Step { number: s.step, waiting_for_tool: true, ..Step::default() });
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

pub const MAX_MESSAGE_CHARS: usize = 4000;
pub const MAX_CLOSING_FRAMES: usize = 3;

#[cfg(test)]
mod tests;
