//! The loop: one step from an observation to the next batch of actions, with the stall checks,
//! the gate slot, and the end of the run.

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
use crate::session::{Awaiting, Session};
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
    /// How many model steps in a row may end with every action failing the same way before the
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
    /// The page a question for a detail was asked on, without its fragment: the click that would
    /// leave it waits for the answer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
}

impl Question {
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

    /// Takes up a run saved after one of its steps (`state.rs`), with the task read from its file
    /// again and the person's details. The run goes on under its own id, so its trace goes on in
    /// its own folder. The browser opens the page again; the model is told so, and that the
    /// actions it last planned may not have run, since the page may hold less of what it did than
    /// the run remembers.
    pub fn restore(&self, mut task: Task, profile: Profile, state: crate::state::RunState) -> String {
        state.task.apply(&mut task);
        if task.dom_mode() {
            task.survey = false;
        }
        let (url, finished, step) = (state.url.clone(), state.finished, state.step);
        let mut session = Session::new(task, profile);
        session.restore(state);
        session.notes.push(format!(
            "The run was interrupted after step {step} (the app closed) and goes on from your notes and the table of what you filled in. The browser opened {} again. It may not hold what you left in it: a form you were filling may be empty, and what you last sent may or may not have gone through. Look at the page first, and do not trust your memory of it.",
            if url.is_empty() { "the page" } else { url.as_str() }
        ));
        if finished {
            session.extend();
        }
        let id = session.id.clone();
        self.trace_start(&session);
        self.sessions.lock().unwrap().insert(id.clone(), Arc::new(Mutex::new(session)));
        id
    }

    pub fn has(&self, id: &str) -> bool {
        self.sessions.lock().unwrap().contains_key(id)
    }

    /// Forgets a run.
    pub fn end(&self, id: &str) {
        self.sessions.lock().unwrap().remove(id);
    }

    /// Lets a run that ended go on, with a whole step budget more. The next look is answered as
    /// usual; the person may have done part of the page by hand in between, and the model is
    /// told so.
    pub fn resume(&self, id: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        let note = if s.finished {
            format!(
                "You stopped the run ({}). The person has let it go on, so they may have changed the page since. Look at the screen as it is now and carry on from your notes; do not redo what they say is done.",
                model::clip_text(&s.stopped_for, memory::MAX_SUMMARY_CHARS)
            )
        } else {
            "The run was paused and the person let it go on. The actions you last planned may not have run. Judge by the screenshot, not by your memory of the plan.".to_string()
        };
        s.notes.push(note);
        s.forget_plan();
        s.extend();
        Ok(())
    }

    /// Takes a message the person wrote while the run goes on. The model reads it with its next
    /// look, and a plan running without the model stops for it, so the model can change course.
    /// A plain yes or no while a question that asked leave is open answers that question: the
    /// person typed it where they type everything, and the leave is what it settles. Whether a message
    /// is a plain yes or no is for the decision model to say, in any language (`ask::read_permission`);
    /// with none wired in, a message is a message.
    pub fn say(&self, id: &str, text: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let text = text.trim();
        if text.is_empty() {
            session.lock().unwrap().touch();
            return Ok(());
        }
        let open = {
            let s = session.lock().unwrap();
            s.questions.iter().rev().find(|q| (q.allows.is_some() || q.vault.is_some()) && q.answer.is_none()).map(|q| q.id.clone())
        };
        let plain = self.reads_permission(&session, text);
        if let (Some(question), Some(yes)) = (&open, plain) {
            return self.apply_answer(&session, question, text, Some(yes));
        }
        let mut s = session.lock().unwrap();
        s.touch();
        s.inbox.push(model::clip_text(text, MAX_MESSAGE_CHARS));
        // A message of the person's may change the plan of a task in milestones; a yes or a no, or the word that their
        // hand on the page is done, does not.
        if !s.awaiting.as_ref().is_some_and(|waiting| waiting.hand) && plain.is_none() {
            let (url, title) = (s.page_url.clone(), s.page_title.clone());
            self.start_replan(&mut s, format!("The person wrote: {:?}", model::clip_text(text, MAX_MESSAGE_CHARS)), false, &url, &title);
        }
        self.save_state(&s);
        Ok(())
    }

    /// Takes the person's answer to a question the run asked (`Step::questions`). It reaches the
    /// model as a message, naming the question, so it redoes what the answer changes. An answer
    /// to a question the run did not ask is a plain message.
    pub fn answer(&self, id: &str, question_id: &str, text: &str) -> Result<(), StepError> {
        self.answer_decided(id, question_id, text, None)
    }

    /// As `answer`, with the person's decision as the app typed it when they pressed Allow or Don't allow (`allow`): taken as it
    /// is. Without one, a reply to a question that asks leave is read by the decision model (`ask::read_permission`), and no
    /// word of it is matched here.
    pub fn answer_decided(&self, id: &str, question_id: &str, text: &str, allow: Option<bool>) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let text = model::clip_text(text.trim(), MAX_MESSAGE_CHARS);
        if text.is_empty() {
            session.lock().unwrap().touch();
            return Ok(());
        }
        let asks_leave = {
            let s = session.lock().unwrap();
            s.questions.iter().find(|q| q.id == question_id).is_some_and(|q| q.allows.is_some() || q.vault.is_some())
        };
        let plain = match allow {
            Some(yes) => Some(yes),
            None if asks_leave => self.reads_permission(&session, &text),
            None => None,
        };
        self.apply_answer(&session, question_id, &text, plain)
    }

    /// Settles a question with the person's reply, `plain` being what their reply says to a question that asked leave.
    fn apply_answer(&self, session: &Arc<Mutex<Session>>, question_id: &str, text: &str, plain: Option<bool>) -> Result<(), StepError> {
        let mut s = session.lock().unwrap();
        s.touch();
        let text = text.to_string();
        let message = match s.questions.iter_mut().find(|q| q.id == question_id) {
            Some(question) => {
                question.answer = Some(text.clone());
                // A plain yes or no to a question that asked leave settles what the run may do.
                if let Some(kind) = question.allows
                    && let Some(yes) = plain
                {
                    s.allow(kind, if yes { Allowance::Auto } else { Allowance::Never });
                    self.save_state(&s);
                    return Ok(());
                }
                if let Some(key) = question.vault.clone()
                    && let Some(yes) = plain
                {
                    s.allow_vault(&key, yes);
                    self.save_state(&s);
                    return Ok(());
                }
                if question.about.is_empty() {
                    format!("Answer to your question {:?}: {text}", question.text)
                } else {
                    format!(
                        "The person answered your question {:?}: {text}. It is their {:?}: enter it where the page asks for it. It is kept with their details for later runs.",
                        question.text, question.about
                    )
                }
            }
            None => text,
        };
        s.inbox.push(message);
        self.save_state(&s);
        Ok(())
    }

    /// Takes the person's answer to a question for a detail of theirs that they gave privately
    /// (`Question::private`): the app kept it as a private detail under `key`, named `label`, and the
    /// runner holds its value. The model is told to type it by that key and never reads it; the run may
    /// type it without asking again, since the person gave it for this.
    pub fn answer_private(&self, id: &str, question_id: &str, key: &str, label: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        let (key, label) = (key.trim(), label.trim());
        if key.is_empty() {
            return Ok(());
        }
        let label = if label.is_empty() { key } else { label };
        if s.profile.vault.field(key).is_none() {
            s.profile.vault.fields.push(crate::vault::Field::new(key, label, "", crate::vault::Policy::Fill, true));
        }
        s.vault_leave.insert(key.to_string(), true);
        let asked = s.questions.iter_mut().find(|q| q.id == question_id).map(|question| {
            question.answer = Some(format!("(given privately, as {label})"));
            question.text.clone()
        });
        s.inbox.push(match asked {
            Some(text) => format!(
                "The person answered your question {text:?} privately, as their detail {label:?}: type it with \"vault\": {key:?} where the page asks for it, and the harness enters it; you never see it. It is kept with their details for later runs."
            ),
            None => format!("The person gave their detail {label:?} privately: type it with \"vault\": {key:?} where the page asks for it."),
        });
        self.save_state(&s);
        Ok(())
    }

    /// Takes the person's word that they will not answer a question for a detail of theirs: the run does
    /// without it, does not ask for it again, and leaves the field for them; a stop for it then ends the
    /// run as before, saying what is left.
    pub fn decline(&self, id: &str, question_id: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        let asked = s.questions.iter_mut().find(|q| q.id == question_id && q.answer.is_none()).map(|question| {
            question.answer = Some("(not given)".to_string());
            question.text.clone()
        });
        if let Some(text) = asked {
            s.asked_before_stop = true;
            s.inbox.push(format!(
                "The person will not answer your question {text:?}: leave that field as it is and do everything else; when only it is left, stop with need_person, reason \"missing_detail\", naming it in \"problem\"."
            ));
            self.save_state(&s);
        }
        Ok(())
    }

    /// Tells a run that waits for the person's answer (`Step::awaiting`) that none came in time: its next
    /// look ends it for the person, as the model asked to when it had nothing else left.
    pub fn stop_waiting(&self, id: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        if s.awaiting.is_some() {
            s.wait_over = true;
        }
        Ok(())
    }

    /// Whether a look leaves nothing to answer for a run that waits for the person's own hand on the page
    /// (`Step::hand`): the page as it was handed over, still changing under their hand (a code being typed), or
    /// moved on and settled too soon after the checker was last asked to ask it again (`gate::HAND_ASK_EVERY`). It
    /// keeps the look's screen as the one before, and writes no trace, saves no state and counts no step, so that the
    /// runner may look every few seconds while the person works. False when the run does not wait for a hand, when
    /// something came from the person or the wait is over, when the page left for another address, and when the look
    /// is one `step` must answer.
    pub fn waiting_unchanged(&self, id: &str, obs: &Observation) -> bool {
        let Some(session) = self.session(id) else { return false };
        let mut s = session.lock().unwrap();
        if !s.inbox.is_empty() || s.wait_over {
            return false;
        }
        let dom = s.task.dom_mode();
        let Some(waiting) = s.awaiting.as_mut().filter(|waiting| waiting.hand) else { return false };
        let Some(base) = waiting.base.clone() else { return false };
        let Ok((sig, _, _)) = look_signature(obs, dom) else { return false };
        if observe::without_fragment(&obs.url) != waiting.url {
            return false;
        }
        let settled = waiting.last.as_deref().is_some_and(|last| change::unchanged(&sig, last));
        waiting.last = Some(sig.clone());
        if change::unchanged(&sig, &base) || !settled {
            return true;
        }
        !hand_may_ask(waiting)
    }

    /// Lets the run do one kind of action that cannot be taken back on its own, from now on, and
    /// tells the model so.
    pub fn allow(&self, id: &str, kind: Irreversible) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        s.allow(kind, Allowance::Auto);
        Ok(())
    }

    /// The yes answers the person gave since the last call, to questions that asked leave: the
    /// address of the page each was asked on, and the kind. The runner keeps them for the next
    /// run (`grants.rs`).
    pub fn take_grants(&self, id: &str) -> Vec<(String, String, Irreversible)> {
        match self.session(id) {
            Some(session) => std::mem::take(&mut session.lock().unwrap().granted),
            None => Vec::new(),
        }
    }

    /// Keeps the run from one kind of action that cannot be taken back: the person does it
    /// themselves, and the run ends ready for them when nothing else is left.
    pub fn forbid(&self, id: &str, kind: Irreversible) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        s.allow(kind, Allowance::Never);
        Ok(())
    }

    /// Ends the run on a draft answer written from a web search (`lookup.rs`) when this look's
    /// map holds it, as the decision model reads it (`confirm_draft`): the lines the draft was read
    /// from are borne out by the map, and carry everything the answer states. The step ends the run done with no call to the driving model:
    /// the answer is the draft's, its source the lines as the map numbers them, the page that
    /// held them is kept for the next run on the site, and the first line is scrolled onto the
    /// screen for the person. When the map does not hold it, nothing ends; with `last`, the
    /// model reads the draft with its next look, as a lead to check on the page.
    pub fn check_draft(&self, id: &str, obs: &Observation, draft: &Draft, last: bool) -> Result<Option<Step>, StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        if s.finished {
            return Err(StepError::SessionOver);
        }
        // The map is read in every mode: the app builds it at each look and sends it, and a run whose model sees only
        // pictures still looks the draft up in it (the model is never shown the map). A look that came with none has
        // nothing to check a draft in.
        let page = obs.page.as_ref();
        let found = page.and_then(|page| self.confirm_draft(&s, draft, obs, page));
        let (Some(page), Some(found)) = (page, found.clone().filter(Confirmation::confirmed)) else {
            if last {
                s.notes.push(draft_note(draft, found.as_ref()));
            }
            return Ok(None);
        };
        s.seq += 1;
        s.step_started = SystemTime::now();
        let number = s.step + 1;
        s.step = number;
        let first = found.held.first().and_then(|(id, _)| page.nodes.iter().find(|node| node.id == *id));
        let actions: Vec<Action> = first
            .and_then(|node| scroll_into_view(node, page, &obs.viewport))
            .map(|kind| vec![Action::new(format!("s{number}a1"), kind)])
            .unwrap_or_default();
        s.source = found.held.iter().map(|(id, line)| format!("[{id}] {line}")).collect();
        s.source_unconfirmed.clear();
        let goal = s.task.goal.lines().next().unwrap_or("").trim().to_string();
        s.learned = vec![model::clip_text(&format!("The page that answered {goal:?} is {}", observe::without_fragment(&obs.url)), MAX_LEARNED_CHARS)];
        let title = if obs.title.trim().is_empty() { observe::without_fragment(&obs.url).to_string() } else { obs.title.trim().to_string() };
        let message = format!("Checked on the page: {title}");
        s.message = message.clone();
        s.finished = true;
        s.stopped_for = message.clone();
        s.last_status = Status::Done;
        s.last_stop = None;
        let mut entry = entry_for(&s, obs, 0);
        entry.step = number;
        entry.source = trace::SOURCE_SEARCH.to_string();
        entry.observation = format!("A web search drafted the answer from {}; this page holds every line it was read from.", draft.url);
        entry.status = Status::Done;
        entry.message = message.clone();
        entry.answer = Some(draft.answer.clone());
        entry.usage = s.usage;
        self.record(&mut s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &actions, Vec::new());
        let report = s.report(Status::Done, None);
        Ok(Some(Step { status: Status::Done, message, answer: Some(draft.answer.clone()), actions, number, usage: s.usage, report: Some(report), ..Default::default() }))
    }

    /// Answers one look with the next actions.
    pub fn step(&self, id: &str, obs: Observation) -> Result<Step, StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        let url = obs.url.clone();
        let mut step = self.step_locked(&mut s, obs)?;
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

    fn step_locked(&self, s: &mut Session, mut obs: Observation) -> Result<Step, StepError> {
        s.touch();
        if s.finished {
            return Err(StepError::SessionOver);
        }
        s.seq += 1;
        s.step_started = SystemTime::now();
        if !obs.viewport.has_size() {
            return Err(self.refuse(s, &obs, "the viewport has no size".to_string()));
        }
        let (sig, width, height) = match look_signature(&obs, s.task.dom_mode()) {
            Ok(read) => read,
            Err(why) => return Err(self.refuse(s, &obs, why)),
        };
        // The model measures coordinates in the image it is shown. If the image is not the size
        // the viewport says, every point it gives would land somewhere else on the page.
        if width.abs_diff(obs.viewport.width) > change::SIZE_TOLERANCE || height.abs_diff(obs.viewport.height) > change::SIZE_TOLERANCE {
            let why = format!("the screenshot is {width}x{height} pixels but the viewport says {}x{}", obs.viewport.width, obs.viewport.height);
            return Err(self.refuse(s, &obs, why));
        }
        s.viewport = obs.viewport;
        if crate::recipes::site_of(&s.home).is_empty() {
            s.home = obs.url.clone();
        }
        // The controls that have twins on the page are told from them in the map the model reads,
        // and the map is kept to find again what a plan names.
        if let Some(page) = obs.page.as_mut() {
            page.annotate();
        }
        s.page = obs.page.clone();
        s.see_page(&obs.url);
        // The map of each tab the run looks at is kept, to look an answer's lines up in a tab it has left.
        s.see_tab(&obs);
        s.keep_page_seen(&obs);
        // The plan the run carried out is followed to what it did to the page (`plans.rs`).
        self.settle_plan_origin(s, obs.page.as_ref());
        s.cover.see(&obs.url, &obs.viewport);
        s.forget_settled_if_stale(&obs);
        s.check_settled(obs.viewport.scroll_y, obs.viewport.height, &sig);
        s.see_survey(&obs);
        // The actions the browser held back because the page changed its structure under the batch
        // did not fail, and did not run: they are taken apart from what the others did.
        let held: Vec<ActionResult> = {
            let (held, ran): (Vec<ActionResult>, Vec<ActionResult>) = std::mem::take(&mut obs.results).into_iter().partition(|result| result.held);
            obs.results = ran;
            held
        };
        // They are not lost to whatever comes first: the plan keeps them at its front.
        self.requeue_held(s, &held);
        // The photos of the zones the plan just filled are reviewed on the side, and the reviews
        // that ended are taken in: what they found wrong is told to the model.
        for shot in review::accept_zone_shots(&obs) {
            self.start_review(s, shot);
        }
        self.collect_reviews(s);
        // The check of the batch before, made while this one ran, is taken in: a "no" ends the plan here.
        self.settle_check(s);
        // So is the check of what the model said it saw on its last look, made against that page's text: what it found is a note.
        self.settle_audit(s);
        // So is the check of the milestone the model last said was done: one the page does not show done is "now" again.
        if let Some(note) = self.settle_stage(s, crate::milestones::STAGE_LOOK_WAIT, false) {
            self.abandon(s, "The milestone you reported done is not shown done on the page, so the rest of your plan did not run.");
            s.notes.push(note);
        }
        // And a new plan of the milestones, once it has come: waited for, at most 6 s, at the look after a stage failed.
        self.settle_replan(s);
        // A click that reached no control: the model is told where it clicked and how to aim, and
        // the field goes to the survey that follows.
        let unreached = focus::unreached_notes(&obs.results, &s.by_id);
        s.notes.extend(unreached);
        s.note_unreached_fields(&obs.results);
        // What happened to every action sent since the model last looked, which may be several
        // batches of one plan. Whether the click that sends the page went through, and whether
        // the page then refused it, is read before anything else is decided.
        let results: Vec<ActionResult> = s.carried.iter().cloned().chain(obs.results.iter().cloned()).collect();
        s.note_commit_results(&obs.results);
        s.note_recipes(&obs.results, &crate::recipes::site_of(&obs.url), &trace::rfc3339(SystemTime::now())[..10]);
        s.note_filled(&obs.results, &obs);
        self.note_refused_send(s, &obs);
        // A control the run keeps changing: told to the model once, with the screen, and the run
        // ends when it goes on.
        for trip in s.note_progress(&obs.results, self.config.repeat_warn, self.config.repeat_stop) {
            match trip {
                progress::Trip::Warn { label, times, history } => {
                    s.notes.push(progress::warning(&label, times, &history));
                    if s.task.hybrid() {
                        s.picture_due = Some(format!("{label} was changed {times} times"));
                    }
                    // The next step is planned by the stronger model, when there is one.
                    s.escalate_next = self.escalation.is_some();
                }
                progress::Trip::Stop { label, times, history } => {
                    return Ok(self.end_run(
                        s,
                        &obs,
                        0,
                        Status::Stuck,
                        format!("The run changed {label} {times} times and it would not settle ({history})."),
                        StopInfo {
                            reason: StopReason::NoProgress,
                            problem: format!("The run kept changing {label} and the page would not settle on it: {history}."),
                            action: "Set that control yourself on the page, then let the run go on.".to_string(),
                        },
                    ));
                }
            }
        }
        // A run that waits for the person's answer to a question for a detail of theirs goes on only when
        // something came from them: the answer, or any message, which the model reads with this look. When the
        // runner says nothing came in time, the run ends as the model asked to when it had nothing else left.
        // A run that waits for the person's own hand on the page goes on once the page moved on from what was handed over
        // (`hand_done`), or a message came; the model is told the person worked on the page meanwhile.
        if let Some(mut waiting) = s.awaiting.clone() {
            if !s.inbox.is_empty() {
                s.awaiting = None;
                s.wait_over = false;
                if waiting.hand {
                    s.notes.push(handed_note(&waiting.stop));
                    s.forget_plan();
                }
            } else if s.wait_over {
                return Ok(self.end_waiting(s, &obs, waiting));
            } else if waiting.hand {
                if !self.hand_done(s, &obs, &sig, &mut waiting) {
                    let step = Step { status: Status::Working, message: s.message.clone(), number: s.step, usage: s.usage, hand: Some(waiting.stop.clone()), ..Default::default() };
                    s.awaiting = Some(waiting);
                    return Ok(self.step_without_model(s, &obs, s.stale, step, trace::SOURCE_ANSWER));
                }
                s.awaiting = None;
                s.notes.push(handed_note(&waiting.stop));
                s.forget_plan();
            } else {
                let step = Step { status: Status::Working, message: s.message.clone(), number: s.step, usage: s.usage, awaiting: Some(waiting.question), ..Default::default() };
                return Ok(self.step_without_model(s, &obs, s.stale, step, trace::SOURCE_ANSWER));
            }
        }
        // The time given for the task, when it has one: the model is told as it runs down, and at the end the run gives the best-supported
        // answer it has, not none.
        if let Some(budget) = self.config.budget.filter(|budget| !budget.is_zero()) {
            let used = s.created.elapsed().unwrap_or_default().as_secs_f64() / budget.as_secs_f64();
            if used >= self.config.budget_end_at {
                self.log_event(s, "deadline", serde_json::json!({"used": used, "ended": true}));
                return Ok(self.end_run(
                    s,
                    &obs,
                    0,
                    Status::Stuck,
                    format!("The time given for this task ({} s) was used up.", budget.as_secs()),
                    StopInfo {
                        reason: StopReason::TimeLimit,
                        problem: format!("The {} seconds given for this task ran out, so the run stopped with the best answer it had.", budget.as_secs()),
                        action: "Let the run go on with more time, or finish the rest yourself.".to_string(),
                    },
                ));
            }
            if used >= self.config.budget_last_at && !s.time_told_last {
                s.time_told_last = true;
                self.log_event(s, "deadline", serde_json::json!({"used": used, "told": "last"}));
                s.notes.push(format!(
                    "Little time is left for this task (about {:.0} s of {} s). Finish now: read the answer from what you already have, report \"done\" with it, and say in the answer what you could not confirm. An answer given in time is worth more than a better one that comes too late.",
                    (budget.as_secs_f64() * (1.0 - used)).max(0.0),
                    budget.as_secs()
                ));
            } else if used >= self.config.budget_converge_at && !s.time_told_half {
                s.time_told_half = true;
                self.log_event(s, "deadline", serde_json::json!({"used": used, "told": "half"}));
                s.notes.push(format!(
                    "About half of the {} s given for this task is used. Begin to converge: stop widening the search for what is already supported, pick the strongest candidate, and check it.",
                    budget.as_secs()
                ));
            }
        }
        if s.at_step_limit() {
            return Ok(self.end_run(
                s,
                &obs,
                0,
                Status::Stuck,
                format!("The run reached its limit of {} steps.", s.step_limit),
                StopInfo {
                    reason: StopReason::StepLimit,
                    problem: format!("This task took more than {} steps, so the run stopped.", s.step_limit),
                    action: "Finish the rest yourself, or let the run go on with more steps.".to_string(),
                },
            ));
        }
        // A page that has drawn nothing never gets here while it can still come: the browser holds the look until it draws (`PageLoad`).
        // The browser knows that of its own work, so nothing on the page is counted, and the finished page that a count once held
        // for six waits has drawn, and is not held. One that comes here undrawn came to nothing, or to something the browser's
        // word does not cover: the decision model looks at the picture. A blank one is loaded once more with no model call, when the
        // browser had finished with it; then the model is told, with the browser's reason.
        //
        // A page that is still loading is waited for here, not shown to the model, which took such a page for one that had no form to
        // show and went back to the address it came from. The decision model says whether it is (`Agent::page_loading`), looking at the
        // page as a person would: nothing on it is counted (a count of the words and controls outside a page's header called a finished
        // search page, whose form sits in its header, a page still loading, and waited for it six times). It is asked at the looks the
        // model is to answer; a look a check of the plan waits to judge is judged by that check, which asks it too. A page that stays so is
        // told to the model, with a picture, once the waits run out. A page it cannot be asked about is the model's to look at.
        let mut hollow_told = false;
        // Whether a note of this look says something went wrong that the model is to read before anything else (a page that looks
        // unfinished, an error the site reports, a picture to look at closely): a step with such a note is never answered by a replay.
        let mut uneasy = false;
        // The browser's own blank page (before the run has gone anywhere) is not a page that is loading: nothing comes by waiting, and
        // the model is shown it at once, to go to an address.
        let blank = obs.url.is_empty() || obs.url.starts_with("about:");
        if let Some(load) = obs.load.as_ref().filter(|load| load.held_ms > 0 || !load.drawn) {
            self.log_stream(
                s,
                crate::ask::STREAM_LOADS,
                serde_json::json!({"tab": obs.tab_here(), "url": obs.url, "drawn": load.drawn, "heldMs": load.held_ms, "open": load.open, "idle": load.idle, "stalled": load.stalled, "why": load.why, "stages": load.stages}),
            );
        }
        let undrawn = obs.load.clone().filter(|load| !load.drawn && !blank && s.seen_drawn.as_deref() != Some(obs.url.as_str()));
        let mut undrawn_told = None;
        let mut undrawn_seen = None;
        let no_map = crate::page::PageMap::default();
        if let Some(page) = obs.page.as_ref().or(undrawn.as_ref().map(|_| &no_map)) {
            let asked = !blank && s.inbox.is_empty() && (s.verify.is_empty() || undrawn.is_some());
            let loading = if asked { self.page_loading(s, &obs, page) } else { None };
            if let Some(load) = undrawn.as_ref().filter(|_| loading != Some(false)) {
                // A page that came to nothing is loaded once more, when the decision model sees it blank and the browser had nothing left
                // to do for it. By its address, as a person would: a page that came from a form is not sent again.
                if loading == Some(true) && load.stalled && s.loaded_again.as_deref() != Some(obs.url.as_str()) {
                    s.loaded_again = Some(obs.url.clone());
                    // What this look says (that a page opened this tab, say) is for the look the model answers.
                    s.notes.extend(obs.notes.iter().cloned());
                    s.carried = results.clone();
                    s.last_plan_read_only = false;
                    s.last_plan_sent_back = false;
                    let again = Action::new(format!("s{}h0", s.step), Kind::Navigate { url: obs.url.clone() });
                    let step = Step { status: Status::Working, message: s.message.clone(), actions: vec![again], number: s.step, usage: s.usage, ..Default::default() };
                    return Ok(self.step_without_model(s, &obs, s.stale, step, trace::SOURCE_LOAD));
                }
                undrawn_told = Some(load.clone());
            } else if loading != Some(true) {
                if let Some(load) = undrawn.as_ref() {
                    s.seen_drawn = Some(obs.url.clone());
                    undrawn_seen = Some(load.clone());
                }
                s.hollow_waits = 0;
                s.hollow_told = false;
            } else if s.hollow_waits < self.config.hollow_waits {
                s.hollow_waits += 1;
                let ms = (self.config.hollow_wait_ms * s.hollow_waits as u64).min(self.config.hollow_wait_max_ms);
                self.log_stream(s, crate::ask::STREAM_STALLS, serde_json::json!({"kind": "loading_wait", "ms": ms, "wait": s.hollow_waits}));
                s.carried = results.clone();
                s.last_plan_read_only = false;
                s.last_plan_sent_back = false;
                let wait = Action::new(format!("s{}h{}", s.step, s.hollow_waits), Kind::Wait { ms });
                let step = Step { status: Status::Working, message: s.message.clone(), actions: vec![wait], number: s.step, usage: s.usage, ..Default::default() };
                return Ok(self.step_without_model(s, &obs, s.stale, step, trace::SOURCE_LOAD));
            } else {
                hollow_told = true;
                s.hollow_told = true;
            }
        }
        // A page that did not move after actions is evidence the model needs, and a run that
        // never moves is not worth more model calls. A survey scrolls the page and comes back:
        // the same screen again is expected, not a stall; so is the page after actions that
        // only read it.
        // The state of this look's picture, in a log of its own: whether it may be live (the page visible, focused, ticking), and whether it is
        // the same as the picture before after actions that should have changed it.
        self.log_stream(
            s,
            crate::ask::STREAM_FRAMES,
            serde_json::json!({
                "tab": obs.tab_here(),
                "tabs": obs.tabs.len(),
                "pictureBytes": obs.screenshot.len() * 3 / 4,
                "frame": obs.frame,
                "sameAsPrev": s.step > 0 && change::unchanged(&sig, s.last_signature.as_deref().unwrap_or(&[])),
                "actionsBetween": obs.results.len(),
            }),
        );
        let mut stale = 0;
        if s.step > 0 && obs.survey.is_empty() && !s.last_plan_read_only && change::unchanged(&sig, s.last_signature.as_deref().unwrap_or(&[])) {
            // The look after a reply the gate sent back (a pause in place of its plan) is the harness's, not a step of
            // the run's: it keeps the count as it was. A run of 2026-10-29 asked to stop four times, was sent back each
            // time with a pause, and was ended for a page that did not change, with no answer.
            stale = if s.last_plan_sent_back { s.stale } else { s.stale + 1 };
        }
        if stale >= self.config.max_stale {
            return Ok(self.end_run(
                s,
                &obs,
                stale,
                Status::Stuck,
                format!("The page did not change for {stale} steps in a row."),
                StopInfo {
                    reason: StopReason::NoChange,
                    problem: "The page stopped responding to the run's clicks and typing.".to_string(),
                    action: "Check the page for anything in the way, then let the run go on.".to_string(),
                },
            ));
        }
        // The person wrote: a plan running without the model stops here, so the model can change
        // course with their words in front of it.
        if !s.inbox.is_empty() && !s.verify.is_empty() {
            self.abandon(s, "The person wrote to you meanwhile, so the rest of your plan did not run; read their message below.");
        }
        // What the browser held back goes on here, found again on this look, with no model call: the
        // batch it belonged to is not done, and its check is not asked of it yet.
        if s.continuation
            && let Some(step) = self.resume_unchecked(s, &obs, &results)
        {
            s.stale = 0;
            s.last_signature = Some(sig.clone());
            return Ok(self.step_without_model(s, &obs, 0, step, trace::SOURCE_HELD));
        }
        // The model's plan may go on without it: when the checker confirms the screen after a
        // batch, the next batch goes out here and the model is not asked.
        if let Some(step) = self.continue_plan(s, &obs, &results, &sig, stale) {
            return Ok(self.step_without_model(s, &obs, stale, step, trace::SOURCE_CHECK));
        }
        // A plan refused whole, the same way, step after step, is a loop the model cannot see out
        // of: the page changes a little each time (a list opens, a cursor moves), so the
        // unchanged-screen count above never trips. The run ends before the model plans it again.
        // A page that goes back to how it looked two looks before, look after look, is a loop the model cannot see from
        // inside it: each step reads sensibly (open the list, close the list). It is told once this has happened a few
        // times, and the run ends when it goes on.
        if s.step > 0 && obs.survey.is_empty() && !s.last_plan_read_only && stale == 0 {
            let earlier = &s.recent_signatures;
            let n = earlier.len();
            if n >= 2 && change::unchanged(&sig, &earlier[n - 2]) && !change::unchanged(&sig, &earlier[n - 1]) {
                s.returns += 1;
            } else if !earlier.iter().any(|before| change::unchanged(&sig, before)) {
                s.returns = 0;
                s.returns_told = false;
            }
        }
        if self.config.repeat_stop > 0 && s.returns >= self.config.repeat_stop {
            let times = s.returns;
            return Ok(self.end_run(
                s,
                &obs,
                stale,
                Status::Stuck,
                format!("The page went back to how it looked two looks before {times} times."),
                StopInfo {
                    reason: StopReason::NoProgress,
                    problem: format!("The run went back and forth between the same screens {times} times: what it did in one step was undone in the next."),
                    action: "Do that part on the page yourself, then let the run go on.".to_string(),
                },
            ));
        }
        if self.config.repeat_warn > 0 && s.returns >= self.config.repeat_warn && !s.returns_told {
            s.returns_told = true;
            s.notes.push(progress::going_back(s.returns));
            // The next step is planned by the stronger model, when there is one.
            s.escalate_next = self.escalation.is_some();
        }
        let failure = first_failure(&results);
        let streak = if failure.is_empty() {
            0
        } else if failure == s.last_failure {
            s.failed_streak + 1
        } else {
            1
        };
        if self.config.max_failed_steps > 0 && streak >= self.config.max_failed_steps {
            return Ok(self.end_run(
                s,
                &obs,
                stale,
                Status::Stuck,
                format!("The same action failed {streak} steps in a row: {failure}"),
                StopInfo {
                    reason: StopReason::RepeatedFailure,
                    problem: format!("The run tried the same step {streak} times and the page would not take it: {failure}"),
                    action: "Do that part on the page yourself, then let the run go on.".to_string(),
                },
            ));
        }
        let number = s.step + 1;
        // Whether the checker is wired in at all. The prompt and the schema follow this for the
        // whole run, so a check that fails along the way does not change the cached prompt.
        let checks = self.checks_available();

        let mut notes = s.notes.clone();
        if s.parts > 1 && s.sent == s.planned && s.notes.is_empty() && !s.resumed_unchecked {
            notes.push(format!("Your plan ran in {} parts. After each part but the last, a checker confirmed the screen showed what you expected.", s.parts));
        }
        let reach = s.cover.line(&obs.viewport);
        if !reach.is_empty() {
            notes.push(reach);
        }
        if !obs.survey.is_empty() {
            for note in [s.settled_note(), s.fields_note(&obs)] {
                if !note.is_empty() {
                    notes.push(note);
                }
            }
        }
        // What the page itself says is required and still holds no answer, as the browser read it
        // from the page: the page's red marks stay after a fix, and the map shows no value for
        // a list the page draws, so this is the list to work from.
        self.read_lists(s, &mut obs);
        let empty_required = obs.required_empty();
        let empty_optional = obs.optional_empty();
        if !empty_optional.is_empty() && obs.required.iter().any(|f| !f.optional) {
            notes.push(format!(
                "Optional fields of this form that are still empty: {}. For each one, look in the person's details: when they hold an answer for it, fill it now; leave the others empty.",
                empty_optional.iter().map(|label| format!("{label:?}")).collect::<Vec<_>>().join(", ")
            ));
        }
        let shown = obs.drawn_shown();
        if !shown.is_empty() {
            notes.push(format!(
                "What the lists this page draws show now (the map has no value for them): {}.",
                shown.iter().map(|(label, text)| format!("{label:?} shows {text:?}")).collect::<Vec<_>>().join("; ")
            ));
        }
        if obs.required.iter().any(|f| !f.optional) {
            // From the second look that carries the list on, a stop is not sent back to find it.
            s.fields_told = s.fields_told_next;
            s.fields_told_next = true;
            notes.push(if empty_required.is_empty() {
                "Every field the page marks as required holds an answer.".to_string()
            } else {
                format!(
                    "Fields the page marks as required that hold no answer now (read from the page, whatever its red marks say): {}.",
                    empty_required.iter().map(|label| format!("{label:?}")).collect::<Vec<_>>().join(", ")
                )
            });
        }
        // In DOM mode the model reads the page map and no picture; a page the browser could not
        // map is one this mode cannot read, and the run says so rather than guessing. In hybrid
        // mode a picture of the screen joins the map at every look, as a person sees a page: what
        // the map has no node for (the rows of a list the page draws over itself) is read off the
        // picture by the browser and comes in the map as `seen` lines. A sign that the map was not
        // enough (an action that missed what it aimed at, a drag, a check the checker could not
        // tell twice, no map at all) says in a note what to look at closely.
        let dom = s.task.dom_mode();
        let hybrid = s.task.hybrid();
        // Pages a read_pages read out of sight come below the page in view, and are kept so an
        // answer's lines can be looked up in them. A document read as text (a PDF) is words, not
        // a map: it is kept and told in every mode, as a note where there is no map to put it under.
        if dom {
            s.keep_read(&obs.pages_read);
        } else {
            let documents: Vec<observe::ReadPage> = obs.pages_read.iter().filter(|page| page.page.is_none()).cloned().collect();
            s.keep_read(&documents);
            let told = read_text(&documents);
            if !told.is_empty() {
                notes.push(told);
            }
        }
        let read = if dom { read_text(&obs.pages_read) } else { String::new() };
        let view_map = if dom { obs.page.as_ref().map(|page| page.text(&obs.viewport)) } else { None };
        let map = view_map.as_deref().map(|view| prompt::MapText { view, read: &read });
        let unmapped = obs.page.as_ref().is_none_or(|page| page.mapped() == 0);
        if hybrid {
            // An action that failed (not one that was skipped, held or reached no control) is a sign the map and the screen disagree.
            if let Some(missed) = obs.results.iter().find(|r| !r.ok && !r.skipped && !r.held && !r.unreached) {
                s.picture_due = Some(format!("an action failed ({})", missed.error));
            }
            let failure = obs.results.iter().find(|r| !r.ok).map(|r| r.error.clone());
            if let Some(error) = failure.as_ref().filter(|error| s.last_error.as_ref() == Some(*error)) {
                s.picture_due = Some(format!("the same action failed twice in a row ({error})"));
            }
            s.last_error = failure;
            if unmapped {
                s.picture_due = Some("the browser sent no map for this page".to_string());
            }
            if hollow_told {
                s.picture_due = Some("the page has looked unfinished since the waits began".to_string());
            }
            if undrawn_told.is_some() || undrawn_seen.is_some() {
                s.picture_due = Some("the browser reports that the page drew nothing".to_string());
            }
            // Controls in view that the map could read nothing from: what they show is only in the
            // picture, which comes when one first comes into view and after the run acts on one.
            let unreadable = obs.page.as_ref().map(|page| page.unreadable_in_view(&obs.viewport)).unwrap_or_default();
            if !unreadable.is_empty() {
                let acted_on = obs.results.iter().filter_map(|result| s.by_id.get(&result.id)).filter_map(|action| action.target.as_ref()).any(|target| unreadable.iter().any(|(identity, _)| *identity == target.identity()));
                let fresh = unreadable.iter().any(|(identity, _)| !s.unreadable_seen.contains(identity));
                if acted_on || fresh {
                    s.unreadable_seen.extend(unreadable.iter().map(|(identity, _)| identity.clone()));
                    let numbers = unreadable.iter().take(4).map(|(_, id)| format!("[{id}]")).collect::<Vec<_>>().join(", ");
                    s.picture_due.get_or_insert_with(|| format!("the map cannot read {numbers}: what they show is only in the picture"));
                }
            }
        }
        if hollow_told {
            uneasy = true;
            notes.push(format!(
                "The page looked unfinished (still loading, or blank) to the checker for {} looks over several seconds, though it was waited for. It may be slow or broken. Do not go back to an address you left, or reload, unless the screen shows the page is broken: loading it again clears what the page had.",
                s.hollow_waits
            ));
        }
        if let Some(load) = undrawn_told.as_ref() {
            uneasy = true;
            let again = if s.loaded_again.as_deref() == Some(obs.url.as_str()) { ", and it was loaded once more" } else { "" };
            notes.push(format!(
                "The browser reports that this page drew no text or picture in all the time it was given{again}: {}. A page that drew nothing says nothing: it does not show that what you came for is gone, closed, expired or unavailable, so neither say so nor act as if it were, and count nothing as done because of it. It could not be loaded: leave it, go on with the rest of the task if there is a rest, and say in your report that this page could not be loaded.",
                load.why
            ));
        }
        if let Some(load) = undrawn_seen.as_ref() {
            uneasy = true;
            notes.push(format!("The browser reports that this page's own document drew no text or picture ({}), though the screen seems to show something, which may live in a frame. Go by the picture.", load.why));
        }
        // An error the site reports of itself, which no field owns, is the site failing and not a wrong answer. It is looked for when the
        // run is held up, not by reading the page's words: a button that sends or goes on was pressed and the screen did not change.
        if s.site_error_seen.as_deref().is_some_and(|seen| seen != obs.url) {
            s.site_error_seen = None;
        }
        let pressed = obs.results.iter().filter_map(|r| s.by_id.get(&r.id)).any(|a| a.commit != crate::action::Commit::None);
        if pressed && stale > 0 && self.shows_site_error(s, &obs) {
            uneasy = true;
            if s.site_error_seen.as_deref() == Some(obs.url.as_str()) {
                notes.push("The same site error came back after the button was pressed again. Reload the page (navigate to its own address) and look at which answers it kept before you fill anything again.".to_string());
            } else {
                notes.push("The page reports an error that no field owns. That is the site failing, not an answer of yours being wrong, so do not look for a field to correct. Press the same button once more.".to_string());
            }
            s.site_error_seen = Some(obs.url.clone());
        }
        let picture = hybrid && !obs.screenshot.is_empty();
        if let Some(why) = s.picture_due.take()
            && picture
        {
            uneasy = true;
            notes.push(format!("Look at the picture of the screen closely this time, since {why}."));
        }
        if dom && unmapped && !picture {
            return Ok(self.end_run(
                s,
                &obs,
                stale,
                Status::Stuck,
                "The page could not be read in DOM mode: the browser sent no page map for it.".to_string(),
                StopInfo {
                    reason: StopReason::PageProblem,
                    problem: "This page cannot be read in DOM mode.".to_string(),
                    action: "Run the task in image mode, or do this page yourself and let the run go on.".to_string(),
                },
            ));
        }
        // The milestones as they stand and the saved sign-ins that fit this page come with this look alone, beside the table
        // of what was filled in and what the last check of a "done" found of the request: none of them is kept in the history.
        let shown_now = format!(
            "{}{}{}{}",
            s.milestones.text(s.replan.is_some()),
            prompt::signin_lines(&s.profile.vault, &obs.url),
            crate::ledger::table(&s.ledger),
            crate::gate::requirements_text(s, self.config.done_confirm)
        );
        let text = prompt::observation_text(number, s.step_limit, &obs, &results, &notes, &s.inbox, &s.memo, stale, map, &shown_now);
        // What the history keeps of this step once it is answered: the same, without its map.
        let kept_view = prompt::kept_text(number, s.step_limit, &obs, &results, &notes, &s.inbox, &s.memo, stale, map);
        // What the person wrote since the last answer is kept word for word past any fold.
        let person = s.inbox.clone();
        // A survey's screens go to the model with their numbers written on them; DOM mode sends
        // none, and hybrid mode the picture of the look.
        let images = if dom && !picture {
            Vec::new()
        } else if obs.survey.is_empty() {
            vec![obs.screenshot.clone()]
        } else {
            mark::badged_images(&obs)
        };
        let system = prompt::system_prompt(&s.task, &s.profile, &self.config, checks);
        // Fold the oldest turns before building the prompt when the history passes budget.
        let system_tokens = system.len() / 4;
        self.compact(s, system_tokens);
        let schema = model::reply_schema_full(s.task.survey, checks, dom, hybrid, &s.profile.vault, s.task.tabs, !s.task.milestones.is_empty(), !s.task.skills.is_empty());
        // The prompt may still be too long for the model; one overflow folds the history to its
        // most recent turn and the step is tried once more.
        let mut compacted_for_overflow = false;
        let mut calls: Vec<ModelCall> = Vec::new();
        // A page the person has had filled before, seen again in the same state: the plan that carried it on is made
        // again with this page's numbers, and the driving model is not asked (`plans.rs`). Not when there is
        // something to tell the model that went wrong (the notes the harness kept from the last step, a plan
        // that was cut, an error the site reported, a picture to look at closely, a page still empty); the
        // lines that only say what the page holds (its required fields) are no reason.
        let calm = s.notes.is_empty() && s.withheld.is_empty() && !uneasy;
        let replay = if calm { self.replay_answer(s, &obs, stale) } else { None };
        let replay_origin = replay.as_ref().map(|(_, origin)| origin.clone());
        let replay_origin_used = replay_origin.is_some();
        // Whether this step is the stronger model's to plan. It had its turn even when it failed and the driving model
        // answered for it (`gate::hold_stop` lets a stop that comes again with nothing done since stand only after it).
        let meant_stronger = self.escalation.is_some() && s.escalate_next && !replay_origin_used;
        let answer = if let Some((replayed, _)) = replay {
            replayed
        } else { loop {
            let mut messages = vec![Message { role: Role::System, text: system.clone(), cache: true, ..Default::default() }];
            messages.extend(s.memory.history(self.config.keep_images));
            // The prompt grows only at its end, so the provider caches up to the end of the history. One that
            // finds a cached prefix only where an earlier request marked one (the recorded runs read the system
            // prompt back and none of the history, though every message before the last look was the same
            // words as the call before) is given that place too: the end of the history the call before sent,
            // a turn back.
            let end = messages.len() - 1;
            messages[end].cache = true;
            if end >= 3 {
                messages[end - 2].cache = true;
            }
            messages.push(Message { role: Role::User, text: text.clone(), images: images.clone(), cache: false });
            let history_tokens = s.memory.budget_used(system.len() / 4);
            let driving = |made: &[recover::Call]| made.iter().map(|call| ModelCall::driving(call, history_tokens, self.config.history_tokens)).collect::<Vec<_>>();
            let escalated = self.escalation.is_some() && s.escalate_next;
            let planner: &(dyn Model + Send + Sync) = match (&self.escalation, escalated) {
                (Some(stronger), true) => stronger.as_ref(),
                _ => self.model.as_ref(),
            };
            match recover::ask(planner, messages, REPLY_SCHEMA_NAME, schema.clone()) {
                Ok(answer) => {
                    calls.extend(driving(&answer.calls));
                    break answer;
                }
                // The stronger model failed (a provider that does not know it, a reply that does not fit): the
                // driving model plans the step, as it would have.
                Err(recover::AskError::Model { calls: made, .. } | recover::AskError::Reply { calls: made, .. }) if escalated => {
                    calls.extend(driving(&made));
                    s.escalate_next = false;
                    continue;
                }
                Err(recover::AskError::Model { error, calls: made }) if error.kind == ErrorKind::ContextWindow && !compacted_for_overflow && !s.memory.is_empty() => {
                    calls.extend(driving(&made));
                    compacted_for_overflow = true;
                    s.folded_now += s.memory.fold_to(1);
                    continue;
                }
                Err(recover::AskError::Model { error, calls: made }) => {
                    calls.extend(driving(&made));
                    self.fail(s, &obs, stale, error.to_string(), calls);
                    return Err(StepError::Model(error));
                }
                Err(recover::AskError::Reply { why, usage, calls: made }) => {
                    s.usage.add(usage);
                    calls.extend(driving(&made));
                    self.fail(s, &obs, stale, why.clone(), calls);
                    return Err(StepError::Reply(why));
                }
            }
        } };
        s.usage.add(answer.usage);
        // The stronger model plans the one step, and the driving model goes on.
        s.by_stronger = meant_stronger;
        s.escalate_next = false;
        // The provider's own count of the request teaches the budget what a token is worth here.
        if let Some(reported) = answer.calls.iter().find_map(|call| call.response.as_ref().ok().map(|response| response.usage.input_tokens)) {
            let sent = s.memory.estimate(system_tokens) + text.len() / 4 + images.len() * memory::APPROX_IMAGE_TOKENS;
            s.memory.calibrate(sent, reported);
        }
        let content = answer.content.clone();
        let mut reply = answer.reply;
        // A step that is no plan leaves no plan to follow.
        s.plan_origin = None;

        // Only a step the model answered counts: a retry of a failed call sends the same screen.
        s.step = number;
        s.stale = stale;
        s.recent_signatures.push(sig.clone());
        if s.recent_signatures.len() > progress::RECENT_SCREENS {
            s.recent_signatures.remove(0);
        }
        s.last_signature = Some(sig);
        s.failed_streak = streak;
        s.last_failure = failure;
        s.carried.clear();
        s.notes.clear();
        s.inbox.clear();
        let earlier_memo = s.memo.clone();
        if let Some(memo) = reply.memo.take() {
            s.memo = model::clip_text(memo.trim(), model::MAX_MEMO_CHARS);
        }
        // What the model says it saw is put to the decision model against the page's text while the plan runs (`ask::start_audit`).
        if reply.status == Status::Working {
            self.start_audit(s, &obs, &reply.observation, &earlier_memo);
        }
        s.note_fields(&reply, &obs);
        // What the model assumed is kept as it comes, and once the run ends the lines that answer the same question are merged.
        if reply.assumed.is_some() || reply.status != Status::Working {
            let lines = reply.assumed.clone().unwrap_or_default();
            self.note_assumed(s, &lines, reply.status != Status::Working);
        }
        // What became of the milestone in progress: the list moves on, and the next look shows it. A stage said done is
        // checked on the page meanwhile, on a thread of its own; a stage that failed has the plan made again the same way.
        if let Some(report) = reply.milestone.take()
            && !s.task.milestones.is_empty()
            && let Some(id) = s.milestones.report(&report)
            && reply.status == Status::Working
        {
            if report.reached() == Some(true) {
                self.check_stage(s, &obs, id);
            } else {
                let why = format!("Milestone {} failed: {}", s.milestones.number_of(id), report.result.trim());
                self.start_replan(s, why, true, &obs.url, &obs.title);
            }
        }
        // A question for the person is kept, and sent with the step; the run goes on. One the
        // run already asked, in the same words or in others that mean it, is not asked again; nor
        // is a detail asked for before under the same name. A question for a detail keeps the page
        // it was asked on, which the run does not leave before the answer comes (`gate::hold_for_answer`).
        let mut questions: Vec<Question> = Vec::new();
        if let Some(asking) = reply.question.take() {
            let text = asking.text.trim().to_string();
            let about = model::clip_text(asking.about.as_deref().unwrap_or("").trim(), MAX_ABOUT_CHARS);
            if s.task.autonomy == Autonomy::Auto {
                // The person takes no part in auto mode and is not asked: the question is dropped, and the model is told, with its
                // next look, to leave the field and go on (ACN-44; the run asked in auto mode too before 2026-11-06).
                if !text.is_empty() {
                    s.notes.push(NO_QUESTION_IN_AUTO.to_string());
                }
            } else if !text.is_empty() && !self.asked_before(s, &text, &about) {
                questions.push(Question {
                    id: format!("q{}", s.questions.len() + 1),
                    text: model::clip_text(&text, MAX_MESSAGE_CHARS),
                    options: asking.options.unwrap_or_default().iter().map(|option| option.trim()).filter(|option| !option.is_empty()).take(MAX_QUESTION_OPTIONS).map(str::to_string).collect(),
                    private: asking.private == Some(true) && !about.is_empty(),
                    page: if about.is_empty() { String::new() } else { observe::without_fragment(&obs.url).to_string() },
                    about,
                    ..Default::default()
                });
            }
        }
        s.questions.extend(questions.iter().cloned());

        let screens: Vec<f64> = obs.survey.iter().map(|screen| screen.scroll_y).collect();
        let written = reply.actions.len();
        // Which control a label names, when it does not fit the number beside it, is the decision model's to say (`ask.rs`).
        let resolver: Box<dyn model::LabelResolver> = match self.decider_for(s) {
            Some(decider) if self.checks_on(s) => Box::new(crate::ask::LabelAsker::new(decider)),
            _ => Box::new(model::NoResolver),
        };
        let (planned, mut dropped) = model::check_actions(number, std::mem::take(&mut reply.actions), &obs.viewport, self.config.plan_limit(checks), &screens, obs.page.as_ref(), resolver.as_ref());
        // How many actions of the plan could not be carried out: the click that sends the page
        // waits for them.
        // A survey or a resume is a request the harness grants, not an action lost.
        let mut lost = written.saturating_sub(planned.len());
        let (mut planned, survey_asked) = without_survey(planned);
        // A saved answer the model asks to read comes with its next look.
        let (kept, recalls) = without_recall(planned);
        planned = kept;
        let recalled = reply.status == Status::Working && !recalls.is_empty();
        if reply.status == Status::Working {
            for key in &recalls {
                s.recall(key);
            }
        }
        // A skill the model asks to read comes with its next look, as a saved answer does.
        let (kept, skill_reads) = without_skill(planned);
        planned = kept;
        let skill_read = reply.status == Status::Working && !skill_reads.is_empty();
        if reply.status == Status::Working {
            for name in &skill_reads {
                s.read_skill(name);
            }
        }
        // A plan kept at an unsure check goes on where it stopped when the model says resume.
        let (kept, resume) = without_resume(planned);
        planned = kept;
        let resume = resume && reply.status == Status::Working && planned.is_empty() && !s.plan.is_empty();
        if !resume {
            s.plan.clear();
        }
        // A run that did not turn surveys on is not told they exist; one the model asks for anyway is ignored.
        let survey_asked = survey_asked && s.task.survey;
        action::inherit_zones(&mut planned);
        // What earlier runs learned of the kind of control a pick is made in goes with the pick.
        if let Some(page) = obs.page.as_ref() {
            crate::recipes::hint_choices(&mut planned, page, &crate::recipes::site_of(&obs.url), &s.task.recipes);
        }
        // Typing into a control the map cannot read is checked on the screen, whether or not the
        // model wrote a check for it.
        if s.task.hybrid()
            && !obs.screenshot.is_empty()
            && let Some(page) = obs.page.as_ref()
        {
            model::check_typing_into_unreadable(&mut planned, page);
        }
        let (kept, blue) = s.without_blue_scrolls(planned, &obs);
        planned = kept;
        if blue > 0 {
            lost += blue;
            dropped.push(format!("{} to a settled part of the page not made", prompt::count(blue, "scroll")));
            s.notes.push(map::BLUE_SCROLL_NOTE.to_string());
        }
        // Each labelled point of a plan made from a survey is checked against its label before
        // the plan runs; a doubt is told to the model, never acted on.
        if reply.status == Status::Working {
            self.check_plan_points(s, &planned, &obs);
        }
        // The gate: the one place the harness may stop, change, or question the plan.
        self.gate(s, &obs, &mut reply, &mut planned, &mut dropped, number, lost);
        // A plan that commits something (sends, pays, posts...) waits for the check of the milestone the model just said was
        // done, at most 1.5 s: one the page does not show done sends the plan back, and the model looks again.
        if reply.status == Status::Working
            && planned.iter().any(|action| action.commit.irreversible().is_some())
            && let Some(note) = self.settle_stage(s, crate::milestones::STAGE_COMMIT_WAIT, true)
        {
            dropped.push(format!("{} held: it commits, and the milestone said done before it is not shown done", prompt::count(planned.len(), "action")));
            planned = vec![Action::new(format!("s{number}a1"), Kind::Wait { ms: 300 })];
            s.notes.push(note);
            s.sent_back = true;
        }
        s.message = reply.message.trim().to_string();
        s.note_commit_planned(&planned, &obs);
        s.note_fills_planned(&planned);
        // What this plan fills in, by zone, for the reviews of its zones.
        s.plan_gen += 1;
        s.expect = BTreeMap::new();
        s.expect_url = observe::without_fragment(&obs.url).to_string();
        s.plan_scroll_y = obs.viewport.scroll_y;
        if let Some(settled) = &reply.settled {
            s.mark_settled(&obs, settled, &planned);
        }
        s.set_fence(&planned, &obs);
        // The line that stands for the step once it is folded names the whole plan, not only
        // the batch that goes out first.
        let summary = memory::summary_line(number, &s.message, &planned);

        let (actions, mut dropped) = if reply.status != Status::Working {
            // A run that ends may still scroll what the person must act on into view; and,
            // with none planned, brings the first line the answer was read from onto the
            // screen for them, which costs no call.
            s.forget_plan();
            let mut scrolls = scroll_only(planned, MAX_STOP_SCROLLS);
            let read_elsewhere = s.source_page.clone().filter(|url| observe::without_fragment(url) != observe::without_fragment(&obs.url));
            if scrolls.is_empty()
                && let Some(url) = read_elsewhere
            {
                // The answer was read in another tab of the run: the run goes to it, so it is the one
                // in front for the person. Or on a page read out of sight: that page is opened, so it
                // is the one left open for the person.
                let tab = obs.tabs.iter().find(|tab| tab.state != observe::TabState::Here && observe::without_fragment(&tab.url) == observe::without_fragment(&url)).map(|tab| tab.number);
                let kind = match tab {
                    Some(tab) => Kind::SwitchTab { tab },
                    None => Kind::Navigate { url },
                };
                scrolls.push(Action::new(format!("s{number}a1"), kind));
            } else if scrolls.is_empty() {
                // Each region of the page the answer was read from is brought into view in turn, up to `MAX_CLOSING_FRAMES`, and the
                // runner keeps a picture of each (`closing-N.jpg`).
                for (at, kind) in source_scrolls(s, &obs).into_iter().enumerate() {
                    scrolls.push(Action::new(format!("s{number}a{}", at + 1), kind));
                }
            }
            (scrolls, dropped)
        } else if let Some(hand) = s.awaiting.as_ref().map(|waiting| waiting.hand) {
            // The run waits for the person (`gate::hold_for_answer`, `gate::hold_for_hand`): nothing goes out meanwhile
            // but, for their hand, the scrolls that bring what they must act on into view; the plan is made again once
            // the wait is over.
            s.forget_plan();
            (if hand { scroll_only(planned, MAX_STOP_SCROLLS) } else { Vec::new() }, dropped)
        } else if resume {
            let plan = std::mem::take(&mut s.plan);
            self.send_batch(s, plan, dropped)
        } else {
            if planned.is_empty() && !survey_asked && !recalled && !skill_read {
                // A working run with nothing valid to do waits and looks again.
                dropped.push("no usable action; waiting before the next look".to_string());
                planned.push(Action::new(format!("s{number}a1"), Kind::Wait { ms: 1000 }));
            }
            // Where this plan came from: kept when it carries the page on, and counted against when a kept one does not hold.
            let site = crate::recipes::site_of(&obs.url);
            self.start_plan_chain(s, obs.page.as_ref());
            s.plan_origin = match replay_origin {
                Some(origin) => Some(origin),
                None if self.config.replay => obs.page.as_ref().and_then(|page| plans::origin_of(&site, &plans::page_key(page), &content, page, &s.profile, &s.task.resources)),
                None => None,
            };
            self.take_plan(s, planned, dropped)
        };

        s.memory.record(Turn { number, text: kept_view, images, answer: answer.content, summary, person });
        s.memory.release_images(self.config.keep_images);

        // The gate may have asked the person for leave: that question goes with the step too.
        let mut questions = questions;
        questions.extend(s.asked_now.drain(..));
        // What the harness held back since the model last looked, so the trace shows it.
        let mut withheld = std::mem::take(&mut s.withheld);
        withheld.append(&mut dropped);
        let dropped = withheld;
        let survey = reply.status == Status::Working && self.survey_next(s, survey_asked);
        s.last_plan_read_only = !actions.is_empty()
            && actions.iter().all(|a| matches!(a.kind, Kind::Read | Kind::Wait { .. } | Kind::ReadPages { .. } | Kind::Search { .. } | Kind::ReadDocument { .. } | Kind::MailCode { want: crate::action::Want::Code }));
        s.last_plan_sent_back = std::mem::take(&mut s.sent_back);
        if reply.status != Status::Working
            && let Some(learned) = &reply.learned
        {
            s.learned = learned.iter().map(|line| line.trim()).filter(|line| !line.is_empty()).take(MAX_LEARNED).map(|line| model::clip_text(line, MAX_LEARNED_CHARS)).collect();
        }
        if hybrid && actions.iter().any(|a| matches!(a.kind, Kind::Drag { .. })) {
            s.picture_due = Some("a drag was made, which the map cannot show the effect of".to_string());
        }
        // A "done" the gate let through is the last browser stage's "done when" met.
        if reply.status == Status::Done {
            s.milestones.finish_done();
        }
        let step = Step {
            status: reply.status,
            message: s.message.clone(),
            answer: if reply.status == Status::Working { None } else { reply.answer.as_deref().map(lookup::tidy).filter(|a| !a.is_empty()) },
            stop: if reply.status == Status::Working { None } else { reply.stop.clone() },
            actions,
            number,
            usage: s.usage,
            dropped,
            survey,
            survey_focus: Vec::new(),
            fields: Vec::new(),
            settled: None,
            questions,
            awaiting: s.awaiting.as_ref().filter(|waiting| !waiting.hand).map(|waiting| waiting.question.clone()),
            hand: s.awaiting.as_ref().filter(|waiting| waiting.hand).map(|waiting| waiting.stop.clone()),
            milestones: (!s.milestones.is_empty()).then(|| s.milestones.clone()),
            report: None,
        };
        if step.status != Status::Working {
            s.finished = true;
            s.stopped_for = step.message.clone();
        }
        let mut entry = entry_for(s, &obs, stale);
        entry.step = number;
        if replay_origin_used {
            entry.source = trace::SOURCE_REPLAY.to_string();
        }
        entry.observation = reply.observation.clone();
        entry.memo = s.memo.clone();
        entry.status = step.status;
        entry.message = step.message.clone();
        entry.answer = step.answer.clone();
        entry.stop = step.stop.clone();
        entry.dropped = step.dropped.clone();
        entry.check = s.last_check.take();
        entry.usage = s.usage;
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &step.actions, calls);
        s.remember_look(&obs, map.map(|map| map.joined()));
        Ok(step)
    }

    /// Answers a look without calling the model (a plan going on, a wait for a page to fill): the
    /// step is recorded in the trace as made by `source`, and the look is kept for the next.
    pub(crate) fn step_without_model(&self, s: &mut Session, obs: &Observation, stale: u32, step: Step, source: &str) -> Step {
        let mut entry = entry_for(s, obs, stale);
        entry.step = s.step;
        entry.source = source.to_string();
        entry.check = s.last_check.take();
        entry.status = step.status;
        entry.message = step.message.clone();
        entry.dropped = step.dropped.clone();
        entry.usage = s.usage;
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &step.actions, Vec::new());
        s.remember_look(obs, obs.page.as_ref().filter(|_| s.task.dom_mode()).map(|page| page.text(&obs.viewport)));
        step
    }

    /// Refuses a look the harness cannot read, and says so in the trace.
    fn refuse(&self, s: &mut Session, obs: &Observation, why: String) -> StepError {
        let mut entry = entry_for(s, obs, 0);
        entry.error = format!("bad observation: {why}");
        self.record(s, entry, &obs.screenshot, &[], obs.page.as_ref(), &[], Vec::new());
        StepError::BadObservation(why)
    }

    /// Records a step the model did not answer: the calls made and why it failed.
    fn fail(&self, s: &mut Session, obs: &Observation, stale: u32, error: String, calls: Vec<ModelCall>) {
        let mut entry = entry_for(s, obs, stale);
        entry.error = error;
        entry.usage = s.usage;
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &[], calls);
    }

    /// Ends the run with no actions: the person is told why and what they can do, and the trace
    /// why the harness gave up. The model has its last word first (`closing_answer`).
    fn end_run(&self, s: &mut Session, obs: &Observation, stale: u32, status: Status, message: String, stop: StopInfo) -> Step {
        let (closing, calls) = self.closing_answer(s, obs, stale, &message);
        s.finished = true;
        s.stopped_for = message.clone();
        let mut entry = entry_for(s, obs, stale);
        entry.status = status;
        entry.message = message.clone();
        entry.stop = Some(stop.clone());
        entry.answer = closing.clone();
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &[], calls);
        // Without a last word (the model could not be asked, or gave none), what the run found so far is its memo: a
        // finding it already had (a name confirmed, a figure read) is not lost with it.
        // An answer the model gave that the end check sent back is not lost to the clock: it is the best-supported one there is.
        let held = s.held_answer.clone().filter(|held| !held.trim().is_empty());
        let answer = closing.or(held).or_else(|| {
            let found = s.memo.trim();
            (!found.is_empty()).then(|| format!("What the run found so far, from its notes: {found}"))
        });
        Step { status, message, stop: Some(stop), number: s.step, usage: s.usage, answer, ..Default::default() }
    }

    /// Ends a run that waited for the person's answer to a question for a detail of theirs, when none came
    /// in time: as the model asked to when it had nothing else left, a stop for the missing detail with what
    /// it found so far. No model call: the model gave its last word when it stopped. The question stays
    /// open in the report, and an answer the person gives later goes on with the task.
    fn end_waiting(&self, s: &mut Session, obs: &Observation, waiting: Awaiting) -> Step {
        s.awaiting = None;
        s.wait_over = false;
        s.finished = true;
        s.stopped_for = waiting.message.clone();
        let mut entry = entry_for(s, obs, s.stale);
        entry.source = trace::SOURCE_ANSWER.to_string();
        entry.status = Status::NeedPerson;
        entry.message = waiting.message.clone();
        entry.stop = Some(waiting.stop.clone());
        entry.answer = waiting.answer.clone();
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &[], Vec::new());
        Step { status: Status::NeedPerson, message: waiting.message, stop: Some(waiting.stop), number: s.step, usage: s.usage, answer: waiting.answer, ..Default::default() }
    }

    /// Whether the person's own hand the run waits for has done its work, from this look: the page left for another
    /// address, or its screen moved from the one handed over and settled, and the checker no longer sees it waiting
    /// for them (or there is no checker to ask). The first look of a wait is the screen handed over; a page the checker
    /// still sees waiting becomes the screen the wait compares with.
    fn hand_done(&self, s: &mut Session, obs: &Observation, sig: &[u8], waiting: &mut Awaiting) -> bool {
        let Some(base) = waiting.base.clone() else {
            waiting.base = Some(sig.to_vec());
            waiting.last = Some(sig.to_vec());
            return false;
        };
        let settled = waiting.last.as_deref().is_some_and(|last| change::unchanged(sig, last));
        waiting.last = Some(sig.to_vec());
        if observe::without_fragment(&obs.url) != waiting.url {
            return true;
        }
        if change::unchanged(sig, &base) || !settled || !hand_may_ask(waiting) {
            return false;
        }
        waiting.asked += 1;
        waiting.asked_at = Some(Instant::now());
        match self.still_needed(s, obs, &waiting.stop) {
            Some(still) if still >= crate::gate::HAND_STILL_AT => {
                waiting.base = Some(sig.to_vec());
                false
            }
            _ => true,
        }
    }

    /// The run's last word, when the harness ends it (a page that stopped changing, a loop, the step limit): the model
    /// is asked once, with this look and a note that nothing it plans will be done, for its answer to the request from
    /// what the run found, the best-supported one with what is not confirmed when nothing settles it. A run ended so
    /// used to give its memo for an answer, which is notes on the way, not an answer. The run's status stays the
    /// harness's. Nothing comes
    /// back when the model could not be asked, or gave no answer; the calls go to the trace either way.
    fn closing_answer(&self, s: &mut Session, obs: &Observation, stale: u32, why: &str) -> (Option<String>, Vec<ModelCall>) {
        let checks = self.checks_available();
        let dom = s.task.dom_mode();
        let hybrid = s.task.hybrid();
        let read = if dom { read_text(&obs.pages_read) } else { String::new() };
        let view_map = if dom { obs.page.as_ref().map(|page| page.text(&obs.viewport)) } else { None };
        let map = view_map.as_deref().map(|view| prompt::MapText { view, read: &read });
        let mut notes = s.notes.clone();
        notes.push(format!(
            "The run is ending now: {why} No action you plan will be carried out. This is your last reply: give the person your answer to their request from what the run has found (this page, the pages read out of sight, your notes). When it answers the request, write it in \"answer\" with the lines it was read from in \"source\". When nothing settles it, write in \"answer\" the best-supported answer you have, and say what is not confirmed. Plan no actions."
        ));
        let shown_now = format!("{}{}", s.milestones.text(false), crate::ledger::table(&s.ledger));
        let text = prompt::observation_text(s.step + 1, s.step_limit, obs, &obs.results, &notes, &s.inbox, &s.memo, stale, map, &shown_now);
        let images = if !obs.screenshot.is_empty() && (!dom || hybrid) { vec![obs.screenshot.clone()] } else { Vec::new() };
        let system = prompt::system_prompt(&s.task, &s.profile, &self.config, checks);
        let mut messages = vec![Message { role: Role::System, text: system.clone(), cache: true, ..Default::default() }];
        messages.extend(s.memory.history(self.config.keep_images));
        let end = messages.len() - 1;
        messages[end].cache = true;
        messages.push(Message { role: Role::User, text, images, cache: false });
        let schema = model::reply_schema_full(s.task.survey, checks, dom, hybrid, &s.profile.vault, s.task.tabs, !s.task.milestones.is_empty(), !s.task.skills.is_empty());
        let history_tokens = s.memory.budget_used(system.len() / 4);
        let driving = |made: &[recover::Call]| made.iter().map(|call| ModelCall::driving(call, history_tokens, self.config.history_tokens)).collect::<Vec<_>>();
        match recover::ask(self.model.as_ref(), messages, REPLY_SCHEMA_NAME, schema) {
            Ok(answer) => {
                s.usage.add(answer.usage);
                let said = answer.reply.answer.as_deref().map(lookup::tidy).filter(|said| !said.is_empty());
                (said, driving(&answer.calls))
            }
            Err(recover::AskError::Model { calls, .. }) => (None, driving(&calls)),
            Err(recover::AskError::Reply { usage, calls, .. }) => {
                s.usage.add(usage);
                (None, driving(&calls))
            }
        }
    }
}

/// The bytes of pages read out of sight one look shows, in all, and the fewest one page gets.
const READ_BUDGET: usize = 30 * 1024;
const READ_PAGE_MIN_BUDGET: usize = 6 * 1024;

/// The pages a read_pages read out of sight, as the model reads them below the page in view:
/// each with its title and address, then its nodes in order, without numbers.
fn read_text(pages: &[observe::ReadPage]) -> String {
    if pages.is_empty() {
        return String::new();
    }
    let budget = (READ_BUDGET / pages.len()).max(READ_PAGE_MIN_BUDGET);
    let mut out = String::from("PAGES READ OUT OF SIGHT (as your read_pages or read_document asked, or ahead of your first look; they are closed again, and your actions still go to the page above):\n");
    for page in pages {
        let title = if page.title.trim().is_empty() { "(no title)" } else { page.title.trim() };
        match &page.page {
            Some(map) => {
                out.push_str(&format!("== {title} ({})\n", page.url));
                if !page.note.is_empty() {
                    out.push_str(&format!("({})\n", page.note));
                }
                out.push_str(&map.reading_text(budget));
            }
            None if !page.text.is_empty() => {
                // A document's words, as they are: a quote from them is quoted as any other line.
                out.push_str(&format!("== {title} ({}) (read as a document: its words, not a map)\n", page.url));
                if !page.note.is_empty() {
                    out.push_str(&format!("({})\n", page.note));
                }
                let words = page.text.trim();
                if words.len() > budget {
                    let end = words.char_indices().take_while(|(at, _)| *at < budget).last().map(|(at, c)| at + c.len_utf8()).unwrap_or(0);
                    out.push_str(words[..end].trim_end());
                    out.push_str("\n(the rest of the document did not fit)\n");
                } else {
                    out.push_str(words);
                    out.push('\n');
                }
            }
            None => out.push_str(&format!("== {} could not be read: {}\n", page.asked, if page.note.is_empty() { "the browser sent no map" } else { page.note.as_str() })),
        }
    }
    out
}

/// The most lines, and characters a line, a run may leave for the next run on the site.
const MAX_LEARNED: usize = 3;
const MAX_LEARNED_CHARS: usize = 240;
/// The entry of the trace for a look, before the step fills in what it decided.
fn entry_for(s: &Session, obs: &Observation, stale: u32) -> StepTrace {
    StepTrace {
        seq: s.seq,
        step: s.step + 1,
        mode: s.task.mode,
        at: trace::rfc3339(SystemTime::now()),
        url: obs.url.clone(),
        title: obs.title.clone(),
        viewport: obs.viewport,
        focus: obs.focus.clone(),
        notes: obs.notes.clone(),
        tab: obs.tab_here(),
        results: obs.results.clone(),
        stale,
        survey_screens: obs.survey.len(),
        memo: s.memo.clone(),
        usage: s.usage,
        ..Default::default()
    }
}

/// The most characters one message from the person keeps.
pub const MAX_MESSAGE_CHARS: usize = 4000;
/// The most characters the name of a detail asked for keeps (`Question::about`): the title it is kept under.
const MAX_ABOUT_CHARS: usize = 80;
/// The most answers a question offers as buttons: a page's longer list is answered in words.
const MAX_QUESTION_OPTIONS: usize = 12;
/// What a run in auto mode is told when it asks the person something anyway: the person takes no part there and is not asked
/// (`Persistence::relentless`, `gate::hold_for_answer`), so the question is not put to them, and the field is left.
const NO_QUESTION_IN_AUTO: &str = "In auto mode the person takes no part and is not asked anything, so your question was not put to them. Leave the field you wanted to ask about, do everything else the task asks, and say in your answer what you left and why.";

impl Agent {
    /// Whether the browser's next look is a survey of the whole page: when the model asked for
    /// one, or something found on the way needs the whole page looked at again. Never for a run
    /// without surveys.
    pub(crate) fn survey_next(&self, s: &mut Session, asked: bool) -> bool {
        if (asked || s.survey_again) && s.task.survey {
            s.survey_again = false;
            return true;
        }
        false
    }
}

/// The most scroll actions a step that ends the run may still carry, to bring what the person
/// must act on into view.
const MAX_STOP_SCROLLS: usize = 2;

/// The signature of a look's screen, with the picture's size. A look the browser could not photograph still carries
/// the page in DOM mode: the map stands in for the picture, for telling a page that did not change.
fn look_signature(obs: &Observation, dom: bool) -> Result<(change::Signature, u32, u32), String> {
    match change::signature(&obs.screenshot) {
        Ok(read) => Ok(read),
        Err(_) if obs.screenshot.is_empty() && dom && obs.page.is_some() => {
            Ok((change::text_signature(&obs.page.as_ref().map(|page| page.text(&obs.viewport)).unwrap_or_default()), obs.viewport.width, obs.viewport.height))
        }
        Err(why) => Err(why),
    }
}

/// What the model is told when a wait for the person's own hand on the page ends: they worked on it meanwhile.
fn handed_note(stop: &StopInfo) -> String {
    format!(
        "While the run waited, the person worked on the page for what you handed them: {} Go on from what the page shows now, and do not redo what they did.",
        stop.problem.trim()
    )
}

/// Whether the checker may be asked again, in this wait, whether the page still waits for the person's hand.
fn hand_may_ask(waiting: &Awaiting) -> bool {
    waiting.asked < crate::gate::HAND_ASKS_MAX && waiting.asked_at.is_none_or(|at| at.elapsed() >= crate::gate::HAND_ASK_EVERY)
}

/// Takes the resume requests out of a plan and says whether there was one.
fn without_resume(actions: Vec<Action>) -> (Vec<Action>, bool) {
    let mut asked = false;
    let kept = actions
        .into_iter()
        .filter(|action| {
            let is_resume = matches!(action.kind, Kind::Resume);
            asked |= is_resume;
            !is_resume
        })
        .collect();
    (kept, asked)
}

/// Takes the recall requests out of a plan and gives the ids they named.
fn without_recall(actions: Vec<Action>) -> (Vec<Action>, Vec<String>) {
    let mut named = Vec::new();
    let kept = actions
        .into_iter()
        .filter(|action| match &action.kind {
            Kind::Recall { key } => {
                named.push(key.clone());
                false
            }
            _ => true,
        })
        .collect();
    (kept, named)
}

/// Takes the skill requests out of a plan and gives the names they named.
fn without_skill(actions: Vec<Action>) -> (Vec<Action>, Vec<String>) {
    let mut named = Vec::new();
    let kept = actions
        .into_iter()
        .filter(|action| match &action.kind {
            Kind::Skill { name } => {
                named.push(name.clone());
                false
            }
            _ => true,
        })
        .collect();
    (kept, named)
}

/// Takes the survey requests out of a plan and says whether there was one.
fn without_survey(actions: Vec<Action>) -> (Vec<Action>, bool) {
    let mut asked = false;
    let kept = actions
        .into_iter()
        .filter(|action| {
            let is_survey = matches!(action.kind, Kind::Survey);
            asked |= is_survey;
            !is_survey
        })
        .collect();
    (kept, asked)
}

/// The first `max` scrolls of a plan, and nothing else.
fn scroll_only(actions: Vec<Action>, max: usize) -> Vec<Action> {
    actions.into_iter().filter(|action| matches!(action.kind, Kind::Scroll { .. })).take(max).collect()
}

/// The most regions of a page the run brings into view at its end for the lines its answer was read from: each is kept in a
/// picture of its own.
pub const MAX_CLOSING_FRAMES: usize = 3;

/// Where to scroll at the end so that each region of the page the answer was read from is on the screen for the person, a third of
/// the way down the view: one scroll for each distinct region (a node that is within half a screen of one already kept is in it), the
/// first lines first, up to `MAX_CLOSING_FRAMES`. The nodes are the ones the lines held were found on (`gate::hold_for_source`), not
/// the numbers the model wrote. None for a look with no map, and for lines already in view.
fn source_scrolls(s: &Session, obs: &Observation) -> Vec<Kind> {
    let Some(page) = obs.page.as_ref() else { return Vec::new() };
    let mut kept: Vec<f64> = Vec::new();
    let mut out = Vec::new();
    for id in &s.source_nodes {
        let Some(node) = page.nodes.iter().find(|node| node.id == *id) else { continue };
        let Some(to) = bring_into_view(node, &obs.viewport) else { continue };
        if kept.iter().any(|have| (have - to).abs() < obs.viewport.height as f64 / 2.0) {
            continue;
        }
        if let Some(kind) = scroll_into_view(node, page, &obs.viewport) {
            kept.push(to);
            out.push(kind);
        }
        if out.len() == MAX_CLOSING_FRAMES {
            break;
        }
    }
    out
}

/// The scroll that brings a node of the map onto the screen: the browser brings it into view in whatever part of the
/// page holds it (a list beside a map scrolls, the page does not), and the height, a third of the way down the view, is
/// for a node it cannot find again. A line read off the screen has no node behind it: the height alone. `None` when
/// the node is in view already.
fn scroll_into_view(node: &crate::page::PageNode, page: &crate::page::PageMap, viewport: &observe::Viewport) -> Option<Kind> {
    let to = bring_into_view(node, viewport)?;
    let target = (!node.is_seen()).then(|| crate::anchor::target_of(node, &page.identity(node.id).map(|(_, identity)| identity).unwrap_or_default()));
    Some(Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(to), node: target })
}

/// Where to scroll so a node is on the screen, a third of the way down the view; `None` when
/// it is in view already.
fn bring_into_view(node: &crate::page::PageNode, viewport: &observe::Viewport) -> Option<f64> {
    let top = viewport.scroll_y;
    let bottom = top + viewport.height as f64;
    if node.y >= top && node.y + node.h <= bottom {
        return None;
    }
    Some((node.y - viewport.height as f64 / 3.0).max(0.0))
}

/// What the model is told of a draft the page did not confirm: the draft, where it came from,
/// and what the map made of it.
fn draft_note(draft: &Draft, found: Option<&Confirmation>) -> String {
    let lines = draft.source.iter().map(|line| format!("{line:?}")).collect::<Vec<_>>().join(", ");
    let made = match found {
        None => "It could not be checked against this look's page.".to_string(),
        Some(found) => {
            let mut parts = vec![format!("of its lines the map bears out {} of {}", found.held.len(), draft.source.len())];
            if !found.missing.is_empty() {
                parts.push(format!("not {}", found.missing.iter().map(|line| format!("{line:?}")).collect::<Vec<_>>().join(", ")));
            }
            if found.unsupported && !found.held.is_empty() {
                parts.push("and the lines found do not carry all that the answer states".to_string());
            }
            format!("On this page, {}.", parts.join(", "))
        }
    };
    format!(
        "Before this look, a web search drafted an answer from {}: {:?}, read from these lines of the search's copy of that page: {lines}. {made} Treat it as a lead, not as the answer: read the answer from the map, quote its lines as the map has them, and where the page and the draft differ, the page is right.",
        draft.url, draft.answer
    )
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
        if step.status != Status::Working {
            return Ok(step);
        }
        results = browser.act(&step.actions).map_err(StepError::Browser)?;
        survey = step.survey;
    }
}

/// The error of the first action of the batch that failed, when nothing in it succeeded; empty
/// when something did, or nothing was planned. An action that reached no control is not a
/// failure of the batch, and what was skipped after a failure says nothing of its own.
fn first_failure(results: &[ActionResult]) -> String {
    let mut first = String::new();
    for result in results {
        if result.ok {
            return String::new();
        }
        if first.is_empty() && !result.unreached && !result.error.is_empty() {
            first = result.error.clone();
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observe::Viewport;
    use crate::ports::{ModelRequest, ModelResponse};

    struct Fixed(&'static str);

    impl Model for Fixed {
        fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
            Ok(ModelResponse { content: self.0.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "fixed"
        }
    }

    fn look() -> Observation {
        Observation {
            screenshot: change::test_screenshot(80, 60, false),
            viewport: Viewport { width: 80, height: 60, ..Default::default() },
            ..Default::default()
        }
    }

    #[test]
    fn a_screen_that_never_changes_ends_the_run() {
        let reply = r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#;
        let agent = Agent::new(Config { max_stale: 2, ..Config::default() }, Box::new(Fixed(reply)));
        let id = agent.start(Task::new("wait"), Profile::default());
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        let third = agent.step(&id, look()).unwrap();
        assert_eq!(third.status, Status::Stuck);
        assert_eq!(third.stop.unwrap().reason, StopReason::NoChange);
        let mut wrong = look();
        wrong.viewport.width = 500;
        let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
        let id = agent.start(Task::new("wait"), Profile::default());
        assert!(matches!(agent.step(&id, wrong), Err(StepError::BadObservation(_))));
    }

    /// A run the harness ends is asked once for its last word, which is its answer; a last word
    /// with no answer leaves the memo, as before.
    #[test]
    fn a_run_the_harness_ends_has_its_last_word_for_an_answer() {
        let wait = r#"{"status":"working","message":"","memo":"The price is on the page.","actions":[{"kind":"wait","ms":100}]}"#;
        let last = r#"{"status":"done","message":"Found.","answer":"$1,980","actions":[]}"#;
        let (model, seen) = crate::testing::Sequenced::new(&[wait, wait, last]);
        let agent = Agent::new(Config { max_stale: 2, ..Config::default() }, model);
        let id = agent.start(Task::new("find the price"), Profile::default());
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        let ended = agent.step(&id, look()).unwrap();
        assert_eq!(ended.status, Status::Stuck);
        assert_eq!(ended.stop.unwrap().reason, StopReason::NoChange);
        assert_eq!(ended.answer.as_deref(), Some("$1,980"));
        assert!(seen.lock().unwrap()[2].contains("The run is ending now: The page did not change for 2 steps in a row."));
        let agent = Agent::new(Config { max_stale: 2, ..Config::default() }, Box::new(Fixed(wait)));
        let id = agent.start(Task::new("find the price"), Profile::default());
        agent.step(&id, look()).unwrap();
        agent.step(&id, look()).unwrap();
        let ended = agent.step(&id, look()).unwrap();
        assert_eq!(ended.answer.as_deref(), Some("What the run found so far, from its notes: The price is on the page."));
    }

    /// A stop the gate sends back is answered with a pause, and the look after it is the harness's:
    /// it does not count toward a page that stopped changing, which ended runs that asked to stop
    /// with no answer. The same stop again on the same screen, with nothing done since, stands as
    /// the model's own stop, with what it found (not tested here: the gate's tests).
    #[test]
    fn a_stop_sent_back_does_not_count_toward_a_page_that_stopped_changing() {
        let stop = r#"{"status":"stuck","message":"Nothing works.","answer":"The list is not open yet.","stop":{"reason":"other","problem":"The link does nothing.","action":"Open it yourself."},"actions":[]}"#;
        let agent = Agent::new(Config { max_stale: 1, ..Config::default() }, Box::new(Fixed(stop)));
        let mut task = Task::new("open the list");
        task.autonomy = crate::task::Autonomy::Auto;
        task.persistence = crate::task::Persistence::relentless();
        let id = agent.start(task, Profile::default());
        let first = agent.step(&id, look()).unwrap();
        assert_eq!(first.status, Status::Working);
        assert!(matches!(first.actions[0].kind, Kind::Wait { .. }));
        // The look after the pause shows the same screen: the run ends on the model's stop, not on a page that did not change.
        let second = agent.step(&id, look()).unwrap();
        assert_eq!((second.status, second.stop.map(|stop| stop.reason)), (Status::Stuck, Some(StopReason::Other)));
        assert_eq!(second.answer.as_deref(), Some("The list is not open yet."));
    }

    /// A run read the options of a form one by one, six `read` actions in a row, and the stale
    /// count ended it as a page that stopped responding: a read leaves the page as it was.
    #[test]
    fn actions_that_only_read_the_page_do_not_count_as_a_page_that_never_changes() {
        use crate::page::{PageMap, PageNode};
        let reply = r#"{"status":"working","message":"Reading.","actions":[{"kind":"read","target":2}]}"#;
        let agent = Agent::new(Config { max_stale: 2, ..Config::default() }, Box::new(Fixed(reply)));
        let mut task = Task::new("read the options");
        task.mode = crate::task::Mode::Dom;
        let id = agent.start(task, Profile::default());
        let page = PageMap {
            nodes: vec![
                PageNode { id: 1, role: "button".into(), name: "Go".into(), x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() },
                PageNode { id: 2, role: "text".into(), name: "A paragraph cut short…".into(), y: 30.0, w: 50.0, h: 10.0, ..Default::default() },
            ],
        };
        for _ in 0..4 {
            let mut obs = look();
            obs.page = Some(page.clone());
            let step = agent.step(&id, obs).unwrap();
            assert_eq!(step.status, Status::Working);
            assert!(matches!(step.actions[0].kind, Kind::Read), "{:?}", step.actions);
        }
    }

    /// In hybrid mode a picture of the screen comes with every look, as a person sees the page; a sign that the
    /// map was not enough (an action that missed what it aimed at, a page with no map) adds a note saying what to
    /// look at closely. In DOM mode there is never one.
    #[test]
    fn in_hybrid_mode_a_picture_comes_with_every_look_and_a_signal_says_what_to_look_at() {
        use crate::observe::ActionResult;
        use crate::page::{PageMap, PageNode};
        use std::sync::{Arc, Mutex};
        struct Seeing(Arc<Mutex<Vec<(usize, String)>>>);
        impl Model for Seeing {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                let last = request.messages.last();
                self.0.lock().unwrap().push((last.map(|m| m.images.len()).unwrap_or(0), last.map(|m| m.text.clone()).unwrap_or_default()));
                Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "seeing"
            }
        }
        let page = PageMap {
            nodes: (1..=8).map(|i| PageNode { id: i, role: "button".into(), name: format!("Go {i}"), x: 10.0, y: 10.0 * i as f64, w: 20.0, h: 8.0, ..Default::default() }).collect(),
        };
        for (mode, wants) in [(crate::task::Mode::Hybrid, 1), (crate::task::Mode::Dom, 0)] {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Seeing(seen.clone())));
            let mut task = Task::new("press go");
            task.mode = mode;
            let id = agent.start(task, Profile::default());
            let mut obs = look();
            obs.page = Some(page.clone());
            assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
            let mut obs = look();
            obs.page = Some(page.clone());
            obs.results = vec![ActionResult { id: "s1a1".into(), ok: false, error: "[3] link \"1\" is covered by DIV".into(), ..Default::default() }];
            assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
            let mut obs = look();
            obs.page = Some(page.clone());
            assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
            let seen = seen.lock().unwrap();
            assert_eq!(seen.iter().map(|(images, _)| *images).collect::<Vec<_>>(), vec![wants; 3], "{mode:?}");
            // Only a look that has a sign of its own says what to look at.
            let told = |at: usize| seen[at].1.contains("Look at the picture of the screen closely this time");
            assert_eq!((told(0), told(1), told(2)), (false, wants == 1, false), "{mode:?}");
        }
        // No map at all: a DOM-mode run ends, a hybrid one looks at the picture.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Seeing(seen.clone())));
        let mut task = Task::new("press go");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let step = agent.step(&id, look()).unwrap();
        assert_eq!(step.status, Status::Working);
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].0, 1);
        assert!(seen[0].1.contains("the browser sent no map for this page"), "{}", seen[0].1);
    }

    /// Lines read off the screen are not the page's own: a map of one control with many words beside it lists them apart, and nothing
    /// counts the nodes of the map to say it is too thin.
    #[test]
    fn lines_read_off_the_screen_are_listed_apart_from_the_map_of_a_page() {
        use crate::page::{PageMap, PageNode, SEEN};
        use std::sync::{Arc, Mutex};
        struct Seeing(Arc<Mutex<Vec<String>>>);
        impl Model for Seeing {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                self.0.lock().unwrap().push(request.messages.last().map(|m| m.text.clone()).unwrap_or_default());
                Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "seeing"
            }
        }
        let words = |count: u32| -> Vec<PageNode> { (1..=count).map(|i| PageNode { id: 100 + i, role: SEEN.into(), name: format!("Row {i}"), x: 10.0, y: 40.0 + 20.0 * i as f64, w: 60.0, h: 12.0, ..Default::default() }).collect() };
        let texts = Arc::new(Mutex::new(Vec::new()));
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Seeing(texts.clone())));
        let mut task = Task::new("press go");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        let mut nodes = vec![PageNode { id: 1, role: "button".into(), name: "Go".into(), x: 10.0, y: 10.0, w: 20.0, h: 8.0, ..Default::default() }];
        nodes.extend(words(8));
        obs.page = Some(PageMap { nodes });
        assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
        let texts = texts.lock().unwrap();
        assert!(texts[0].contains("SEEN ON THE SCREEN") && texts[0].contains("seen[105] \"Row 5\""), "{}", texts[0]);
        assert!(!texts[0].contains("too thin"), "no count of the map's nodes says it is thin: {}", texts[0]);
    }

    /// The same failure twice in a row, and a choose on a list the page draws, say what to look at in the picture.
    #[test]
    fn in_hybrid_mode_a_repeated_failure_and_a_custom_dropdown_say_what_to_look_at() {
        use crate::observe::ActionResult;
        use crate::page::{PageMap, PageNode};
        use std::sync::{Arc, Mutex};
        struct Seeing(Arc<Mutex<Vec<(usize, String)>>>);
        impl Model for Seeing {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                let last = request.messages.last();
                self.0.lock().unwrap().push((last.map(|m| m.images.len()).unwrap_or(0), last.map(|m| m.text.clone()).unwrap_or_default()));
                Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "seeing"
            }
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Seeing(seen.clone())));
        let mut task = Task::new("press go");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let page = PageMap {
            nodes: (1..=8).map(|i| PageNode { id: i, role: "button".into(), name: format!("Go {i}"), x: 10.0, y: 10.0 * i as f64, w: 20.0, h: 8.0, ..Default::default() }).collect(),
        };
        let failed = |error: &str| vec![ActionResult { id: "s1a1".into(), ok: false, error: error.into(), ..Default::default() }];
        for (error, signal) in [
            (None, false),
            (Some("something broke"), false),
            (Some("something broke"), true),
            (Some("the focused control is not a dropdown (it is a textbox): click the option"), true),
            (None, false),
        ] {
            let mut obs = look();
            obs.page = Some(page.clone());
            obs.results = error.map(failed).unwrap_or_default();
            assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
            let (images, text) = seen.lock().unwrap().last().cloned().unwrap();
            assert_eq!(images, 1, "{error:?}: the picture comes every look");
            assert_eq!(text.contains("Look at the picture of the screen closely this time"), signal, "{error:?}");
        }
    }

    /// The browser could not photograph a page mid-navigation and the run ended with an error:
    /// in DOM mode the map carries the look, so it goes on; in image mode nothing does.
    #[test]
    fn a_look_without_a_picture_goes_on_in_dom_mode_and_is_refused_in_image_mode() {
        use crate::page::{PageMap, PageNode};
        let reply = r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#;
        let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
        let mut task = Task::new("wait");
        task.mode = crate::task::Mode::Dom;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.screenshot = String::new();
        obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "button".into(), name: "Go".into(), x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() }] });
        assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
        let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
        let id = agent.start(Task::new("wait"), Profile::default());
        let mut obs = look();
        obs.screenshot = String::new();
        assert!(matches!(agent.step(&id, obs), Err(StepError::BadObservation(_))));
    }

    #[test]
    fn a_step_names_the_actions_and_drops_points_off_screen() {
        let reply = r#"{"observation":"a form","memo":"first look","status":"working","message":"Filling the form.","stop":null,
            "actions":[{"kind":"click","x":10,"y":20},{"kind":"type","text":"hi"},{"kind":"click","x":900,"y":20}]}"#;
        let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
        let id = agent.start(Task::new("fill the form"), Profile::default());
        let step = agent.step(&id, look()).unwrap();
        assert_eq!(step.status, Status::Working);
        assert_eq!(step.number, 1);
        let ids: Vec<&str> = step.actions.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["s1a1", "s1a2"]);
        assert_eq!(step.dropped.len(), 1);
        assert!(agent.has(&id));
    }

    #[test]
    fn the_step_limit_ends_the_run_and_resume_adds_a_budget() {
        let reply = r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#;
        let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
        let mut task = Task::new("go on for ever");
        task.persistence.max_steps = 2;
        let id = agent.start(task, Profile::default());
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        let third = agent.step(&id, look()).unwrap();
        assert_eq!(third.status, Status::Stuck);
        assert_eq!(third.stop.unwrap().reason, StopReason::StepLimit);
        assert!(third.actions.is_empty());
        agent.resume(&id).unwrap();
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    }

    struct OverflowOnce {
        calls: std::sync::Mutex<u32>,
    }

    impl Model for OverflowOnce {
        fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
            let mut calls = self.calls.lock().unwrap();
            *calls += 1;
            if *calls == 2 {
                return Err(Error::new(ErrorKind::ContextWindow, "prompt too long"));
            }
            Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "overflow-once"
        }
    }

    #[test]
    fn a_context_overflow_folds_the_history_and_retries() {
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(OverflowOnce { calls: std::sync::Mutex::new(0) }));
        let id = agent.start(Task::new("go on"), Profile::default());
        // First step records a turn; second step overflows, folds, and succeeds on retry.
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    }

    #[test]
    fn the_same_failure_step_after_step_ends_the_run() {
        let reply = r#"{"status":"working","message":"","actions":[{"kind":"click","x":5,"y":5}]}"#;
        let agent = Agent::new(Config { max_failed_steps: 2, max_stale: 100, ..Config::default() }, Box::new(Fixed(reply)));
        let id = agent.start(Task::new("click"), Profile::default());
        let refused = |id: &str| ActionResult { id: id.into(), ok: false, error: "the page refused the click".into(), ..Default::default() };
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        let mut second = look();
        second.results = vec![refused("s1a1")];
        assert_eq!(agent.step(&id, second).unwrap().status, Status::Working);
        let mut third = look();
        third.results = vec![refused("s2a1")];
        let step = agent.step(&id, third).unwrap();
        assert_eq!(step.status, Status::Stuck);
        assert_eq!(step.stop.unwrap().reason, StopReason::RepeatedFailure);
        assert_eq!(first_failure(&[refused("a"), ActionResult { id: "b".into(), ok: true, ..Default::default() }]), "");
    }

    #[test]
    fn a_question_is_sent_with_the_step_and_its_answer_reaches_the_model() {
        let reply = r#"{"status":"working","message":"","question":"Which card should I use, the blue one or the red one?","actions":[{"kind":"wait","ms":100}]}"#;
        let (model, seen) = crate::testing::Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("buy a kettle"), Profile::default());
        let step = agent.step(&id, look()).unwrap();
        assert_eq!(step.questions, vec![Question { id: "q1".into(), text: "Which card should I use, the blue one or the red one?".into(), ..Default::default() }]);
        agent.answer(&id, "q1", "the blue one").unwrap();
        agent.answer(&id, "q9", "and no gift wrap").unwrap();
        assert!(agent.step(&id, look()).unwrap().questions.is_empty());
        let seen = seen.lock().unwrap();
        assert!(seen[1].contains("- Answer to your question \"Which card should I use, the blue one or the red one?\": the blue one\n- and no gift wrap\n"), "{}", seen[1]);
    }

    /// The model asks for a detail only the person has and, with nothing else left, stops for it.
    const ASKS_FOR_A_NUMBER: &str = r#"{"status":"need_person","message":"The form needs your mobile number.","question":{"text":"What is your mobile phone number?","about":"Mobile phone number","options":null,"private":false},"stop":{"reason":"missing_detail","problem":"The form needs a mobile number.","action":"Give it in the chat."},"actions":[]}"#;

    #[test]
    fn a_stop_for_a_missing_detail_waits_for_the_persons_answer_and_goes_on_with_it() {
        let typing = r#"{"status":"working","message":"Entering it.","actions":[{"kind":"wait","ms":100}]}"#;
        let (model, seen) = crate::testing::Sequenced::new(&[ASKS_FOR_A_NUMBER, typing]);
        let agent = Agent::new(Config { answer_waits: true, stop_passes: 0, max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("apply"), Profile::default());
        let step = agent.step(&id, look()).unwrap();
        assert_eq!((step.status, step.awaiting.as_deref(), step.actions.len()), (Status::Working, Some("q1"), 0));
        assert_eq!(step.questions[0].about, "Mobile phone number");
        // A look before anything came still waits, with no model call.
        assert_eq!(agent.step(&id, look()).unwrap().awaiting.as_deref(), Some("q1"));
        assert_eq!(seen.lock().unwrap().len(), 1);
        // The answer goes to the model with the next look, which plans with it.
        agent.answer(&id, "q1", "555-0100").unwrap();
        let next = agent.step(&id, look()).unwrap();
        assert_eq!((next.status, next.awaiting), (Status::Working, None));
        let seen = seen.lock().unwrap();
        assert!(seen[1].contains("The person answered your question \"What is your mobile phone number?\": 555-0100. It is their \"Mobile phone number\""), "{}", seen[1]);
    }

    #[test]
    fn a_wait_no_answer_comes_to_ends_the_run_for_the_detail_and_with_nobody_to_answer_the_stop_ends_it_at_once() {
        let (model, _) = crate::testing::Sequenced::new(&[ASKS_FOR_A_NUMBER]);
        let agent = Agent::new(Config { answer_waits: true, stop_passes: 0, ..Config::default() }, model);
        let id = agent.start(Task::new("apply"), Profile::default());
        assert!(agent.step(&id, look()).unwrap().awaiting.is_some());
        agent.stop_waiting(&id).unwrap();
        let end = agent.step(&id, look()).unwrap();
        assert_eq!(end.status, Status::NeedPerson);
        assert_eq!(end.stop.unwrap().reason, StopReason::MissingDetail);
        assert!(end.report.unwrap().questions[0].answer.is_none(), "the question stays open for an answer given later");
        // The bench and the command line have nobody to answer: the stop ends the run as it always did.
        let (model, _) = crate::testing::Sequenced::new(&[ASKS_FOR_A_NUMBER]);
        let agent = Agent::new(Config { stop_passes: 0, ..Config::default() }, model);
        let id = agent.start(Task::new("apply"), Profile::default());
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::NeedPerson);
    }

    /// In auto mode the person takes no part and is not asked (ACN-44): the question the model writes is dropped, its stop for the
    /// detail is sent back, the run does not wait, and the next look tells the model to leave the field and go on. Not run: the
    /// owner checks it in a mission.
    #[test]
    fn in_auto_mode_a_question_for_a_detail_is_not_put_to_the_person_and_the_run_does_not_wait() {
        let leaving = r#"{"status":"working","message":"Leaving it.","actions":[{"kind":"wait","ms":100}]}"#;
        let (model, seen) = crate::testing::Sequenced::new(&[ASKS_FOR_A_NUMBER, leaving]);
        let agent = Agent::new(Config { answer_waits: true, stop_passes: 0, max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("apply").with_autonomy(crate::task::Autonomy::Auto), Profile::default());
        let step = agent.step(&id, look()).unwrap();
        assert_eq!((step.status, step.awaiting.as_deref()), (Status::Working, None));
        assert!(step.questions.is_empty(), "the person is not asked in auto mode");
        agent.step(&id, look()).unwrap();
        let seen = seen.lock().unwrap();
        assert!(seen[1].contains("In auto mode the person takes no part and is not asked anything"), "{}", seen[1]);
    }

    #[test]
    fn dom_mode_sends_the_map_and_no_picture_and_cannot_go_on_without_a_map() {
        use crate::page::{PageMap, PageNode};
        use crate::ports::ModelRequest;
        struct Seeing(std::sync::Mutex<Vec<(usize, String, String)>>);
        impl Model for Seeing {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                let last = request.messages.last().unwrap();
                self.0.lock().unwrap().push((last.images.len(), last.text.clone(), request.messages[0].text.clone()));
                Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"click","target":1,"label":"Go","commit":null,"modifiers":null,"check":"url~=\"/next\""}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "seeing"
            }
        }
        let seen = std::sync::Arc::new(Seeing(std::sync::Mutex::new(Vec::new())));
        struct Shared(std::sync::Arc<Seeing>);
        impl Model for Shared {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                self.0.complete(request)
            }
            fn name(&self) -> &str {
                "seeing"
            }
        }
        let agent = Agent::new(Config::default(), Box::new(Shared(seen.clone())));
        let mut task = Task::new("go");
        task.mode = crate::task::Mode::Dom;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "button".into(), name: "Go".into(), x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() }] });
        let step = agent.step(&id, obs).unwrap();
        assert_eq!(step.status, Status::Working);
        assert_eq!(step.actions[0].target.as_ref().map(|t| t.id), Some(1));
        let calls = seen.0.lock().unwrap();
        assert_eq!(calls[0].0, 0, "no image in DOM mode");
        assert!(calls[0].1.contains("The map of the page") && calls[0].1.contains("button[1] \"Go\""), "{}", calls[0].1);
        assert!(calls[0].2.contains("# The map"), "the DOM prompt");
        drop(calls);
        // A look with no map ends the run rather than guessing from nothing.
        let stuck = agent.step(&id, look()).unwrap();
        assert_eq!(stuck.status, Status::Stuck);
        assert_eq!(stuck.stop.unwrap().reason, StopReason::PageProblem);
    }

    /// A decision model that says the page is still loading while the flag is set, and nothing else.
    struct LoadingWhile(std::sync::Arc<std::sync::atomic::AtomicBool>);

    impl crate::ports::Decider for LoadingWhile {
        fn decide(&self, decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, Error> {
            let loading = if self.0.load(std::sync::atomic::Ordering::SeqCst) { 0.95 } else { 0.02 };
            let answers = decision
                .questions
                .keys()
                .map(|key| (key.clone(), crate::ports::Answer { probability: Some(if key == crate::verify::ASK_LOADING { loading } else { 0.0 }), ..Default::default() }))
                .collect();
            Ok(crate::ports::Verdicts { answers, ..Default::default() })
        }
        fn name(&self) -> &str {
            "loading-while"
        }
    }

    #[test]
    fn a_page_the_decision_model_says_is_still_loading_is_waited_for_with_no_model_call_and_then_told_to_the_model_with_a_picture() {
        use crate::page::{PageMap, PageNode};
        struct Counting(std::sync::Arc<std::sync::Mutex<Vec<(usize, String)>>>);
        impl Model for Counting {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                let last = request.messages.last().unwrap();
                self.0.lock().unwrap().push((last.images.len(), last.text.clone()));
                Ok(ModelResponse { content: r#"{"status":"working","message":"Looking.","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "counting"
            }
        }
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let loading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let agent = Agent::new(Config { hollow_waits: 2, hollow_wait_ms: 100, max_stale: 100, ..Config::default() }, Box::new(Counting(calls.clone()))).with_decider(Box::new(LoadingWhile(loading.clone())));
        let mut task = Task::new("go");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() };
        let page = || {
            let mut obs = look();
            obs.url = "https://example.test/".to_string();
            obs.page = Some(PageMap { nodes: vec![node(1, "banner", "", 0), node(2, "link", "home", 1), node(3, "button", "Sign In", 1)] });
            obs
        };
        // The decision model says it is loading, twice: waited for, longer each time, and the model is not asked.
        assert_eq!(agent.step(&id, page()).unwrap().actions[0].kind, Kind::Wait { ms: 100 });
        assert_eq!(agent.step(&id, page()).unwrap().actions[0].kind, Kind::Wait { ms: 200 });
        assert!(calls.lock().unwrap().is_empty());
        // Still loading: the model is told, and in hybrid mode shown the screen.
        agent.step(&id, page()).unwrap();
        {
            let calls = calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].0, 1, "a picture comes with it");
            assert!(calls[0].1.contains("looked unfinished") && calls[0].1.contains("Look at the picture of the screen closely this time, since the page has looked unfinished"), "{}", calls[0].1);
        }
        // The decision model says it is ready: the count ends, and the model is asked as usual. The same map is not what decided it.
        loading.store(false, std::sync::atomic::Ordering::SeqCst);
        agent.step(&id, page()).unwrap();
        assert_eq!(agent.session(&id).unwrap().lock().unwrap().hollow_waits, 0);
        assert_eq!(calls.lock().unwrap().len(), 2);
    }

    /// The browser let a look go with nothing drawn. Blank to the decision model, the page is loaded once more with no model call, and then
    /// the model is told, with the browser's reason. A page the decision model sees something on is not asked about again.
    #[test]
    fn a_page_the_browser_says_drew_nothing_is_loaded_once_more_and_then_told_to_the_model_with_the_reason() {
        use crate::observe::PageLoad;
        use crate::page::PageMap;
        struct Counting(std::sync::Arc<std::sync::Mutex<Vec<(usize, String)>>>);
        impl Model for Counting {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                let last = request.messages.last().unwrap();
                self.0.lock().unwrap().push((last.images.len(), last.text.clone()));
                Ok(ModelResponse { content: r#"{"status":"working","message":"Looking.","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "counting"
            }
        }
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let loading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Counting(calls.clone()))).with_decider(Box::new(LoadingWhile(loading.clone())));
        let mut task = Task::new("go");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let page = |url: &str| {
            let mut obs = look();
            obs.url = url.to_string();
            obs.page = Some(PageMap::default());
            obs.load = Some(PageLoad { held_ms: 3_000, stalled: true, why: "its main script failed".to_string(), ..Default::default() });
            obs
        };
        let url = "https://example.test/one";
        assert_eq!(agent.step(&id, page(url)).unwrap().actions[0].kind, Kind::Navigate { url: url.to_string() });
        assert!(calls.lock().unwrap().is_empty());
        agent.step(&id, page(url)).unwrap();
        {
            let calls = calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].0, 1, "a picture comes with it");
            assert!(calls[0].1.contains("drew no text or picture") && calls[0].1.contains("its main script failed") && calls[0].1.contains("loaded once more"), "{}", calls[0].1);
        }
        // Something shows, in what the browser's word does not cover: the look goes on, and the page is not asked about again.
        loading.store(false, std::sync::atomic::Ordering::SeqCst);
        let other = "https://example.test/two";
        agent.step(&id, page(other)).unwrap();
        assert_eq!(agent.session(&id).unwrap().lock().unwrap().seen_drawn.as_deref(), Some(other));
        assert!(calls.lock().unwrap()[1].1.contains("Go by the picture"));
    }

    /// A page with next to nothing outside its header is not taken for one still loading by the look of what it holds: the decision model
    /// says it is ready (a search page, whose form sits in its header), and the model is asked at once.
    #[test]
    fn a_page_whose_form_sits_in_its_header_is_not_waited_for_when_the_decision_model_says_it_is_ready() {
        use crate::page::{PageMap, PageNode};
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let plan = r#"{"status":"working","message":"Searching.","actions":[{"kind":"wait","ms":100}]}"#;
        let loading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone()))).with_decider(Box::new(LoadingWhile(loading)));
        let id = agent.start(Task::new("search"), Profile::default());
        let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() };
        let mut obs = look();
        obs.url = "https://example.test/".to_string();
        obs.page = Some(PageMap { nodes: vec![node(1, "banner", "", 0), node(2, "textbox", "Search", 1), node(3, "button", "Search", 1), node(4, "text", "Find what you need", 0)] });
        let step = agent.step(&id, obs).unwrap();
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "the model looked at once");
        assert_eq!(step.status, Status::Working);
    }

    /// A model that plans the same thing every time and counts how often it was asked.
    struct Planning(&'static str, std::sync::Arc<std::sync::atomic::AtomicUsize>);

    impl Model for Planning {
        fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
            self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(ModelResponse { content: self.0.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "planning"
        }
    }

    fn buttons(first: u32, names: &[&str]) -> crate::page::PageMap {
        use crate::page::{PageMap, PageNode};
        let mut nodes = vec![PageNode { id: first, role: "heading".into(), name: "Application".into(), x: 10.0, y: 5.0, w: 100.0, h: 10.0, ..Default::default() }];
        nodes.extend(names.iter().enumerate().map(|(i, name)| PageNode { id: first + 1 + i as u32, role: "button".into(), name: name.to_string(), x: 10.0, y: 20.0 + 15.0 * i as f64, w: 30.0, h: 10.0, ..Default::default() }));
        PageMap { nodes }
    }

    #[test]
    fn what_the_browser_held_back_when_the_page_changed_goes_on_found_again_with_no_model_call() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let plan = r#"{"status":"working","message":"Clicking.","actions":[{"kind":"click","target":2,"label":"A"},{"kind":"click","target":3,"label":"B"},{"kind":"click","target":4,"label":"C"}]}"#;
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone())));
        let id = agent.start(Task::new("click them"), Profile::default());
        let mut obs = look();
        obs.page = Some(buttons(1, &["A", "B", "C"]));
        let first = agent.step(&id, obs).unwrap();
        // The browser is told to hold the rest when the page changes under an action; the first has nothing before it.
        assert_eq!(first.actions.iter().map(|a| (a.id.as_str(), a.hold_on_change)).collect::<Vec<_>>(), vec![("s1a1", false), ("s1a2", true), ("s1a3", true)]);
        // A redraw after the first click: the page is numbered afresh, ten higher, and the other two did not run.
        let mut obs = look();
        obs.page = Some(buttons(11, &["A", "B", "C"]));
        obs.results = vec![
            ActionResult { id: "s1a1".into(), ok: true, effect: "the page changed: 9 added (heading \"Work Experience 2\"), 0 removed".into(), ..Default::default() },
            ActionResult { id: "s1a2".into(), ok: false, held: true, error: "not run: the page changed after s1a1".into(), ..Default::default() },
            ActionResult { id: "s1a3".into(), ok: false, held: true, error: "not run: the page changed after s1a1".into(), ..Default::default() },
        ];
        let second = agent.step(&id, obs).unwrap();
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "no model call for what the browser held");
        assert_eq!(second.status, Status::Working);
        assert_eq!(second.actions.iter().map(|a| (a.id.as_str(), a.target.as_ref().map(|t| t.id), a.hold_on_change)).collect::<Vec<_>>(), vec![("s1a2", Some(13), false), ("s1a3", Some(14), true)]);
        // The look after those is the plan's last: the model is asked, and told what the redraw did.
        let mut obs = look();
        obs.page = Some(buttons(11, &["A", "B", "C"]));
        obs.results = vec![ActionResult { id: "s1a2".into(), ok: true, ..Default::default() }, ActionResult { id: "s1a3".into(), ok: true, ..Default::default() }];
        agent.step(&id, obs).unwrap();
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn what_the_browser_held_is_not_lost_to_a_page_still_loading_or_to_a_click_that_waits_behind_it() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let plan = r#"{"status":"working","message":"Clicking.","actions":[{"kind":"click","target":2,"label":"A"},{"kind":"click","target":3,"label":"B"},{"kind":"click","target":null,"x":null,"y":null,"label":"Mobile"}]}"#;
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone())));
        let mut task = Task::new("click them");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.page = Some(buttons(1, &["A", "B"]));
        // A and B go out; the click named by words waits behind them for the look after.
        let first = agent.step(&id, obs).unwrap();
        assert_eq!(first.actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["s1a1", "s1a2"]);
        let held = |ids: &[&str]| -> Vec<ActionResult> {
            let mut results = vec![ActionResult { id: "s1a1".into(), ok: true, effect: "the page changed: 3 added, 0 removed".into(), ..Default::default() }];
            results.extend(ids.iter().map(|id| ActionResult { id: id.to_string(), ok: false, held: true, error: "not run: the page changed after s1a1".into(), ..Default::default() }));
            results
        };
        // B was held, and the page is still loading (only its frame): it is waited for, and B is not lost.
        let mut obs = look();
        obs.page = Some(crate::page::PageMap { nodes: vec![crate::page::PageNode { id: 1, role: "banner".into(), x: 0.0, y: 0.0, w: 100.0, h: 10.0, ..Default::default() }] });
        obs.results = held(&["s1a2"]);
        let waiting = agent.step(&id, obs).unwrap();
        assert!(matches!(waiting.actions[0].kind, Kind::Wait { .. }), "{:?}", waiting.actions);
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        // The page is there: B goes out found again, with the click named by words still behind it, and the model is not asked.
        let mut obs = look();
        obs.page = Some(buttons(11, &["A", "B"]));
        let resumed = agent.step(&id, obs).unwrap();
        assert_eq!(resumed.actions.iter().map(|a| (a.id.as_str(), a.target.as_ref().map(|t| t.id))).collect::<Vec<_>>(), vec![("s1a2", Some(13))]);
        assert!(agent.session(&id).unwrap().lock().unwrap().continuation, "the click that waits is still to come");
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        // With the option on the map the click goes out bound to it, in the same plan, with no model call.
        let mut obs = look();
        let node = |id: u32, role: &str, name: &str, y: f64| crate::page::PageNode { id, role: role.into(), name: name.into(), x: 10.0, y, w: 30.0, h: 10.0, ..Default::default() };
        obs.page = Some(crate::page::PageMap { nodes: vec![node(11, "heading", "Application", 5.0), node(12, "button", "A", 20.0), node(13, "button", "B", 35.0), node(14, "option", "Mobile", 50.0)] });
        obs.results = vec![ActionResult { id: "s1a2".into(), ok: true, ..Default::default() }];
        let last = agent.step(&id, obs).unwrap();
        assert_eq!(last.actions.iter().map(|a| (a.id.as_str(), a.target.as_ref().map(|t| t.id))).collect::<Vec<_>>(), vec![("s1a3", Some(14))]);
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn a_click_named_by_words_is_never_sent_without_a_map_to_find_its_control_on() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let plan = r#"{"status":"working","message":"Choosing.","actions":[{"kind":"click","target":2,"label":"Phone Device Type"},{"kind":"click","target":null,"x":null,"y":null,"label":"Mobile"}]}"#;
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone())));
        let mut task = Task::new("fill the form");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.page = Some(buttons(1, &["Phone Device Type"]));
        agent.step(&id, obs).unwrap();
        // The look after the click carries no map: nothing is sent in place of the control, and the model looks.
        let mut obs = look();
        obs.results = vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }];
        let second = agent.step(&id, obs).unwrap();
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2, "the model is asked");
        assert!(second.actions.iter().all(|action| !matches!(action.kind, Kind::Click { x, y, .. } if x == 0.0 && y == 0.0)), "{:?}", second.actions);
    }

    #[test]
    fn a_click_named_by_words_for_a_control_the_map_does_not_have_waits_for_the_look_after_the_click_that_opens_it() {
        use crate::page::{PageMap, PageNode};
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let plan = r#"{"status":"working","message":"Choosing.","actions":[{"kind":"click","target":2,"label":"Phone Device Type"},{"kind":"click","target":null,"x":null,"y":null,"label":"Mobile"}]}"#;
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone())));
        let mut task = Task::new("fill the form");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.page = Some(buttons(1, &["Phone Device Type"]));
        let first = agent.step(&id, obs).unwrap();
        // Only the click that opens the list goes out: the option is in no map yet.
        assert_eq!(first.actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["s1a1"]);
        assert!(first.dropped.is_empty(), "{:?}", first.dropped);
        assert!(agent.session(&id).unwrap().lock().unwrap().continuation);
        // The list is open: the option is on the map, and the click goes out with no model call.
        let mut obs = look();
        let node = |id: u32, role: &str, name: &str, y: f64| PageNode { id, role: role.into(), name: name.into(), x: 10.0, y, w: 30.0, h: 10.0, ..Default::default() };
        obs.page = Some(PageMap { nodes: vec![node(1, "heading", "Application", 5.0), node(2, "button", "Phone Device Type", 20.0), node(3, "listbox", "", 35.0), node(4, "option", "Home", 40.0), node(5, "option", "Mobile", 52.0)] });
        obs.results = vec![ActionResult { id: "s1a1".into(), ok: true, effect: "the page changed: a list of 2 options opened".into(), ..Default::default() }];
        let second = agent.step(&id, obs).unwrap();
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(second.actions.iter().map(|a| (a.id.as_str(), a.target.as_ref().map(|t| (t.id, t.role.as_str())))).collect::<Vec<_>>(), vec![("s1a2", Some((5, "option")))]);
        assert!(!agent.session(&id).unwrap().lock().unwrap().continuation);
        // A click that opened nothing leaves the option unfound: the model looks, told which control is missing.
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Planning(plan, asked.clone())));
        let mut task = Task::new("fill the form");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let before = asked.load(std::sync::atomic::Ordering::SeqCst);
        let mut obs = look();
        obs.page = Some(buttons(1, &["Phone Device Type"]));
        agent.step(&id, obs).unwrap();
        let mut obs = look();
        obs.page = Some(buttons(1, &["Phone Device Type"]));
        obs.results = vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }];
        let third = agent.step(&id, obs).unwrap();
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), before + 2, "the model is asked again");
        assert!(third.dropped.iter().any(|line| line.contains("no control on the page is named \"Mobile\"")), "{:?}", third.dropped);
    }

    #[test]
    fn the_step_after_a_control_was_told_to_go_round_in_circles_is_planned_by_the_stronger_model_once() {
        use crate::page::{PageMap, PageNode};
        let (main_asked, stronger_asked) = (std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)), std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        let flip = r#"{"status":"working","message":"Ticking.","actions":[{"kind":"click","target":4,"label":"I currently work here"}]}"#;
        let wait = r#"{"status":"working","message":"Waiting.","actions":[{"kind":"wait","ms":100}]}"#;
        let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 5, max_stale: 100, ..Config::default() }, Box::new(Planning(flip, main_asked.clone()))).with_escalation(Box::new(Planning(wait, stronger_asked.clone())));
        let id = agent.start(Task::new("fill the form"), Profile::default());
        let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
        let look_with = |results: Vec<ActionResult>| {
            let mut obs = look();
            obs.page = Some(PageMap { nodes: vec![node(1, "group", "Work Experience 1", 0), node(2, "checkbox", "I currently work here", 1), node(3, "group", "Work Experience 2", 0), node(4, "checkbox", "I currently work here", 1)] });
            obs.results = results;
            obs
        };
        let flipped = |step: u32, was: &str, now: &str| vec![ActionResult { id: format!("s{step}a1"), ok: true, detail: format!("checked: {was} → {now}"), ..Default::default() }];
        let count = |asked: &std::sync::Arc<std::sync::atomic::AtomicUsize>| asked.load(std::sync::atomic::Ordering::SeqCst);
        agent.step(&id, look_with(Vec::new())).unwrap();
        agent.step(&id, look_with(flipped(1, "false", "true"))).unwrap();
        assert_eq!((count(&main_asked), count(&stronger_asked)), (2, 0));
        // The second flip is told, and the stronger model plans the step that follows it.
        let third = agent.step(&id, look_with(flipped(2, "true", "false"))).unwrap();
        assert_eq!((count(&main_asked), count(&stronger_asked)), (2, 1));
        assert_eq!(third.actions[0].kind, Kind::Wait { ms: 100 });
        // Then the driving model goes on.
        agent.step(&id, look_with(Vec::new())).unwrap();
        assert_eq!((count(&main_asked), count(&stronger_asked)), (3, 1));
    }

    /// A list opened and closed again and again is a loop each step of which reads sensibly: the page goes back to how it
    /// looked two looks before. The model is told when it has happened a few times, and the run ends when it goes on.
    #[test]
    fn a_page_that_keeps_going_back_to_how_it_looked_two_looks_before_is_told_and_then_the_run_ends() {
        use std::sync::{Arc, Mutex};
        struct Seeing(Arc<Mutex<Vec<String>>>);
        impl Model for Seeing {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                self.0.lock().unwrap().push(request.messages.last().map(|m| m.text.clone()).unwrap_or_default());
                Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "seeing"
            }
        }
        let texts = Arc::new(Mutex::new(Vec::new()));
        let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 4, max_stale: 100, ..Config::default() }, Box::new(Seeing(texts.clone())));
        let id = agent.start(Task::new("open the list"), Profile::default());
        let screen = |marked: bool| Observation { screenshot: change::test_screenshot(80, 60, marked), viewport: Viewport { width: 80, height: 60, ..Default::default() }, ..Default::default() };
        // Closed, open, closed, open: the third look is the first to be a return, the fourth the second (told), the sixth the fourth (ends).
        for (look_number, marked) in [(1, false), (2, true), (3, false)] {
            assert_eq!(agent.step(&id, screen(marked)).unwrap().status, Status::Working, "look {look_number}");
        }
        assert!(!texts.lock().unwrap().iter().any(|text| text.contains("gone back to how it looked")), "one return is not a loop");
        assert_eq!(agent.step(&id, screen(true)).unwrap().status, Status::Working);
        assert!(texts.lock().unwrap().last().unwrap().contains("gone back to how it looked two looks before, 2 times"), "{}", texts.lock().unwrap().last().unwrap());
        // Told once.
        assert_eq!(agent.step(&id, screen(false)).unwrap().status, Status::Working);
        assert!(!texts.lock().unwrap().last().unwrap().contains("gone back to how it looked"));
        let last = agent.step(&id, screen(true)).unwrap();
        assert_eq!(last.status, Status::Stuck);
        assert_eq!(last.stop.unwrap().reason, StopReason::NoProgress);
    }

    /// A page that goes somewhere new ends the count; one that was seen before, but not two looks ago, is not a return.
    #[test]
    fn a_page_that_goes_somewhere_new_clears_the_count_of_returns() {
        let reply = r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#;
        let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 3, max_stale: 100, ..Config::default() }, Box::new(Fixed(reply)));
        let id = agent.start(Task::new("go"), Profile::default());
        let screen = |corner: u8| Observation { screenshot: change::test_screenshot_in(80, 60, corner), viewport: Viewport { width: 80, height: 60, ..Default::default() }, ..Default::default() };
        let state = || {
            let session = agent.session(&id).unwrap();
            let session = session.lock().unwrap();
            (session.returns, session.returns_told)
        };
        // A, B, A, B: two returns, and the model was told.
        for corner in [0, 1, 0, 1] {
            assert_eq!(agent.step(&id, screen(corner)).unwrap().status, Status::Working);
        }
        assert_eq!(state(), (2, true));
        // A page never seen before: the count starts again.
        assert_eq!(agent.step(&id, screen(2)).unwrap().status, Status::Working);
        assert_eq!(state(), (0, false));
        // The first of the earlier pages again is not a return (two looks before was another), and the next that is, is the first.
        assert_eq!(agent.step(&id, screen(0)).unwrap().status, Status::Working);
        assert_eq!(state(), (0, false));
        assert_eq!(agent.step(&id, screen(2)).unwrap().status, Status::Working);
        assert_eq!(state(), (1, false));
    }

    #[test]
    fn a_stronger_model_that_fails_leaves_the_step_to_the_driving_model() {
        use crate::page::{PageMap, PageNode};
        struct Down;
        impl Model for Down {
            fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
                Err(Error::new(ErrorKind::Other, "the stronger model is not known to the provider"))
            }
            fn name(&self) -> &str {
                "down"
            }
        }
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let flip = r#"{"status":"working","message":"Ticking.","actions":[{"kind":"click","target":4,"label":"I currently work here"}]}"#;
        let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 5, max_stale: 100, ..Config::default() }, Box::new(Planning(flip, asked.clone()))).with_escalation(Box::new(Down));
        let id = agent.start(Task::new("fill the form"), Profile::default());
        let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
        let look_with = |results: Vec<ActionResult>| {
            let mut obs = look();
            obs.page = Some(PageMap { nodes: vec![node(1, "group", "Work Experience 1", 0), node(2, "checkbox", "I currently work here", 1), node(3, "group", "Work Experience 2", 0), node(4, "checkbox", "I currently work here", 1)] });
            obs.results = results;
            obs
        };
        let flipped = |step: u32, was: &str, now: &str| vec![ActionResult { id: format!("s{step}a1"), ok: true, detail: format!("checked: {was} → {now}"), ..Default::default() }];
        agent.step(&id, look_with(Vec::new())).unwrap();
        agent.step(&id, look_with(flipped(1, "false", "true"))).unwrap();
        // The second flip is told; the stronger model is down, and the driving model plans the step all the same.
        let third = agent.step(&id, look_with(flipped(2, "true", "false"))).unwrap();
        assert_eq!(third.status, Status::Working);
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[test]
    fn a_control_the_run_keeps_flipping_is_told_to_the_model_with_a_picture_and_then_ends_the_run() {
        use crate::page::{PageMap, PageNode};
        struct Seeing(std::sync::Arc<std::sync::Mutex<Vec<(usize, String)>>>);
        impl Model for Seeing {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                let last = request.messages.last().unwrap();
                self.0.lock().unwrap().push((last.images.len(), last.text.clone()));
                Ok(ModelResponse { content: r#"{"status":"working","message":"Ticking.","actions":[{"kind":"click","target":4,"label":"I currently work here"}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "seeing"
            }
        }
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let agent = Agent::new(Config { repeat_warn: 2, repeat_stop: 3, max_stale: 100, ..Config::default() }, Box::new(Seeing(calls.clone())));
        let mut task = Task::new("fill the form");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
        // The same checkbox in each of two entries: the model is told which one by its section.
        let page = || PageMap { nodes: vec![node(1, "group", "Work Experience 1", 0), node(2, "checkbox", "I currently work here", 1), node(3, "group", "Work Experience 2", 0), node(4, "checkbox", "I currently work here", 1)] };
        let flipped = |step: u32, now: &str, was: &str| vec![ActionResult { id: format!("s{step}a1"), ok: true, detail: format!("checked: {was} → {now}"), ..Default::default() }];
        let look_with = |results: Vec<ActionResult>| {
            let mut obs = look();
            obs.page = Some(page());
            obs.results = results;
            obs
        };
        agent.step(&id, look_with(Vec::new())).unwrap();
        // The second flip is the one told.
        agent.step(&id, look_with(flipped(1, "true", "false"))).unwrap();
        assert_eq!(calls.lock().unwrap().len(), 2);
        let third = agent.step(&id, look_with(flipped(2, "false", "true"))).unwrap();
        assert_eq!(third.status, Status::Working);
        {
            let calls = calls.lock().unwrap();
            assert!(!calls[1].1.contains("You have now changed"), "{}", calls[1].1);
            assert_eq!(calls[2].0, 1, "the screen comes with it");
            assert!(calls[2].1.contains("You have now changed checkbox \"I currently work here\" in \"Work Experience 2\" 2 times (false → true; true → false)"), "{}", calls[2].1);
        }
        // The flip after that ends the run, and says which control.
        let fourth = agent.step(&id, look_with(flipped(3, "true", "false"))).unwrap();
        assert_eq!(fourth.status, Status::Stuck);
        let stop = fourth.stop.unwrap();
        assert_eq!(stop.reason, StopReason::NoProgress);
        assert!(stop.problem.contains("I currently work here") && stop.problem.contains("would not settle"), "{}", stop.problem);
        // The step that ended it planned nothing: the one call made is for the run's last word.
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 4, "one model call, for the run's last word");
        assert!(calls[3].1.contains("The run is ending now: The run changed"), "{}", calls[3].1);
    }

    #[test]
    fn a_note_says_to_look_at_a_control_the_map_cannot_read_when_it_comes_into_view_and_after_the_run_acts_on_one() {
        use crate::page::{PageMap, PageNode};
        struct Seeing(std::sync::Arc<std::sync::Mutex<Vec<(usize, String)>>>);
        impl Model for Seeing {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                let last = request.messages.last().unwrap();
                self.0.lock().unwrap().push((last.images.len(), last.text.clone()));
                Ok(ModelResponse { content: r#"{"status":"working","message":"Filling.","actions":[{"kind":"click","target":2,"label":null}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "seeing"
            }
        }
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let agent = Agent::new(Config { max_stale: 100, repeat_stop: 0, repeat_warn: 0, ..Config::default() }, Box::new(Seeing(calls.clone())));
        let mut task = Task::new("fill the form");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let node = |id: u32, role: &str, name: &str, opaque: bool| PageNode { id, role: role.into(), name: name.into(), opaque, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
        let page = |readable_only: bool| {
            let mut nodes = vec![node(1, "heading", "Work Experience", false), node(3, "textbox", "Job Title", false), node(4, "textbox", "Company", false), node(5, "button", "Save", false), node(6, "button", "Back", false), node(7, "checkbox", "Current", false)];
            if !readable_only {
                nodes.insert(1, node(2, "clickable", "", true));
            }
            PageMap { nodes }
        };
        let look_with = |page: PageMap, results: Vec<ActionResult>| {
            let mut obs = look();
            obs.page = Some(page);
            obs.results = results;
            obs
        };
        let says = |at: usize| calls.lock().unwrap()[at].1.contains("since the map cannot read [2]");
        // A page the map reads wholly: the picture comes, with nothing to look at closely.
        agent.step(&id, look_with(page(true), Vec::new())).unwrap();
        assert_eq!(calls.lock().unwrap()[0].0, 1);
        assert!(!says(0));
        // An unreadable control comes into view: the note says which to look at.
        agent.step(&id, look_with(page(false), vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }])).unwrap();
        assert_eq!(calls.lock().unwrap()[1].0, 1);
        assert!(says(1), "{}", calls.lock().unwrap()[1].1);
        // The look after that, with nothing done to it, says nothing of it; one after the run clicked it does.
        agent.step(&id, look_with(page(false), Vec::new())).unwrap();
        assert_eq!(calls.lock().unwrap()[2].0, 1);
        assert!(!says(2));
        agent.step(&id, look_with(page(false), vec![ActionResult { id: "s3a1".into(), ok: true, ..Default::default() }])).unwrap();
        assert_eq!(calls.lock().unwrap()[3].0, 1);
        assert!(says(3));
    }

    fn hours_page() -> crate::page::PageMap {
        use crate::page::{PageMap, PageNode};
        let node = |id: u32, role: &str, name: &str, y: f64| PageNode { id, role: role.into(), name: name.into(), x: 10.0, y, w: 60.0, h: 10.0, ..Default::default() };
        PageMap {
            nodes: vec![
                node(1, "heading", "Opening hours by branch", 20.0),
                node(2, "rowheader", "Monday to Friday (all branches*)", 900.0),
                node(3, "cell", "9:00 to 20:00", 900.0),
                node(4, "cell", "10:00 to 16:00", 900.0),
            ],
        }
    }

    fn hours_draft() -> Draft {
        Draft {
            answer: "From Monday to Friday, the main branch opens 9:00 to 20:00 and the others 10:00 to 16:00.".into(),
            url: "https://library.example/visit/hours.html".into(),
            title: "Opening hours".into(),
            source: vec!["Monday to Friday (all branches*)".into(), "9:00 to 20:00".into(), "10:00 to 16:00".into()],
            usage: Usage::default(),
        }
    }

    #[test]
    fn a_draft_the_page_holds_ends_the_run_with_no_model_call() {
        let (model, seen) = crate::testing::Replying::new(r#"{"status":"working","message":"","actions":[]}"#);
        let agent = Agent::new(Config::default(), model).with_decider(crate::testing::Sure::of(&[("s0", 0.95), ("s1", 0.95), ("s2", 0.95), ("covers", 0.95)]));
        let mut task = Task::new("Find the opening hours of the town library");
        task.mode = crate::task::Mode::Dom;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.url = "https://library.example/visit/hours.html#weekdays".into();
        obs.title = "Opening hours | Town library".into();
        obs.page = Some(hours_page());
        let step = agent.check_draft(&id, &obs, &hours_draft(), true).unwrap().expect("the page holds the draft");
        assert_eq!(step.status, Status::Done);
        assert_eq!(step.answer.as_deref(), Some(hours_draft().answer.as_str()));
        assert_eq!(step.message, "Checked on the page: Opening hours | Town library");
        // The first line is below the 60 px view: it is scrolled to, a third of the way down.
        assert!(matches!(step.actions[0].kind, Kind::Scroll { to: Some(to), .. } if to == 880.0), "{:?}", step.actions);
        let report = step.report.unwrap();
        assert_eq!(report.source, vec!["[2] Monday to Friday (all branches*)", "[3] 9:00 to 20:00", "[4] 10:00 to 16:00"]);
        assert_eq!(report.learned, vec!["The page that answered \"Find the opening hours of the town library\" is https://library.example/visit/hours.html"]);
        assert!(seen.lock().unwrap().is_empty(), "no call to the driving model");
        assert!(matches!(agent.step(&id, look()), Err(StepError::SessionOver)));
    }

    #[test]
    fn a_draft_the_page_does_not_hold_is_a_lead_for_the_model() {
        let (model, seen) = crate::testing::Replying::new(r#"{"status":"working","message":"","actions":[]}"#);
        // The decision model bears the lines out, and says they do not carry all the answer states.
        let agent = Agent::new(Config::default(), model).with_decider(crate::testing::Sure::of(&[("s0", 0.95), ("s1", 0.95), ("s2", 0.95), ("covers", 0.05)]));
        let mut task = Task::new("Find the opening hours of the town library");
        task.mode = crate::task::Mode::Dom;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.page = Some(hours_page());
        let mut draft = hours_draft();
        draft.answer.push_str(" A visit may last 32 minutes at most.");
        // Not the last try: nothing is told yet.
        assert!(agent.check_draft(&id, &obs, &draft, false).unwrap().is_none());
        assert!(agent.check_draft(&id, &obs, &draft, true).unwrap().is_none());
        let step = agent.step(&id, obs).unwrap();
        assert_eq!(step.status, Status::Working);
        let told = seen.lock().unwrap();
        assert_eq!(told[0].matches("a web search drafted an answer").count(), 1, "{}", told[0]);
        assert!(told[0].contains("the lines found do not carry all that the answer states"), "{}", told[0]);
        drop(told);
        // A run whose model sees only pictures checks the draft in the map the app sends with the look.
        let (model, _) = crate::testing::Replying::new(r#"{"status":"working","message":"","actions":[]}"#);
        let agent = Agent::new(Config::default(), model).with_decider(crate::testing::Sure::of(&[("s0", 0.95), ("s1", 0.95), ("s2", 0.95), ("covers", 0.95)]));
        let pictures = agent.start(Task::new("Find the opening hours"), Profile::default());
        let mut obs = look();
        obs.page = Some(hours_page());
        assert!(agent.check_draft(&pictures, &obs, &hours_draft(), true).unwrap().is_some());
        // A look that came with no map has nothing to check a draft in.
        let blind = agent.start(Task::new("Find the opening hours"), Profile::default());
        assert!(agent.check_draft(&blind, &look(), &hours_draft(), true).unwrap().is_none());
    }

    #[test]
    fn a_plain_yes_or_no_typed_while_leave_is_asked_answers_it_as_the_decision_model_reads_it() {
        let agent = Agent::new(Config::default(), Box::new(Fixed(r#"{"status":"working","message":"","actions":[]}"#))).with_decider(crate::testing::Chooses::of("yes"));
        let id = agent.start(Task::new("send the form"), Profile::default());
        // No question open: a message like any other.
        agent.say(&id, "yes").unwrap();
        {
            let session = agent.session(&id).unwrap();
            let mut s = session.lock().unwrap();
            assert_eq!(s.inbox, vec!["yes"]);
            s.inbox.clear();
            s.questions.push(Question { id: "q1".into(), text: "May the run send?".into(), allows: Some(Irreversible::Send), ..Default::default() });
        }
        // Words in any language: the decision model reads them, and no word is matched here.
        agent.say(&id, "네").unwrap();
        {
            let session = agent.session(&id).unwrap();
            let s = session.lock().unwrap();
            assert_eq!(s.task.allowance(Irreversible::Send), Allowance::Auto);
            assert_eq!(s.questions[0].answer.as_deref(), Some("네"), "the answer in the person's words");
            assert!(s.inbox[0].starts_with("The person allows you to send"), "{:?}", s.inbox);
        }
        // A no is a no, and what the decision model reads as anything else is a message: the question stays open.
        let agent = Agent::new(Config::default(), Box::new(Fixed(r#"{"status":"working","message":"","actions":[]}"#))).with_decider(crate::testing::Chooses::of("no"));
        let id = agent.start(Task::new("send the form"), Profile::default());
        agent.session(&id).unwrap().lock().unwrap().questions.push(Question { id: "q1".into(), text: "May the run send?".into(), allows: Some(Irreversible::Send), ..Default::default() });
        agent.say(&id, "아니요").unwrap();
        assert_eq!(agent.session(&id).unwrap().lock().unwrap().task.allowance(Irreversible::Send), Allowance::Never);
        let agent = Agent::new(Config::default(), Box::new(Fixed(r#"{"status":"working","message":"","actions":[]}"#))).with_decider(crate::testing::Chooses::of("other"));
        let id = agent.start(Task::new("send the form"), Profile::default());
        agent.session(&id).unwrap().lock().unwrap().questions.push(Question { id: "q1".into(), text: "May the run send?".into(), allows: Some(Irreversible::Send), ..Default::default() });
        agent.say(&id, "yes, but use the other address").unwrap();
        let session = agent.session(&id).unwrap();
        let s = session.lock().unwrap();
        assert!(s.questions[0].answer.is_none(), "a reply that is more than a yes or a no does not settle the leave");
        assert_eq!(s.inbox, vec!["yes, but use the other address"]);
        // With no decision model wired in, a reply is a message and leave is never taken for one that was not read.
        drop(s);
        let agent = Agent::new(Config::default(), Box::new(Fixed(r#"{"status":"working","message":"","actions":[]}"#)));
        let id = agent.start(Task::new("send the form"), Profile::default());
        agent.session(&id).unwrap().lock().unwrap().questions.push(Question { id: "q1".into(), text: "May the run send?".into(), allows: Some(Irreversible::Send), ..Default::default() });
        agent.say(&id, "yes").unwrap();
        assert_ne!(agent.session(&id).unwrap().lock().unwrap().task.allowance(Irreversible::Send), Allowance::Auto);
        // The person's decision as the app typed it, with the Allow button, is taken as it is.
        agent.answer_decided(&id, "q1", "yes", Some(true)).unwrap();
        assert_eq!(agent.session(&id).unwrap().lock().unwrap().task.allowance(Irreversible::Send), Allowance::Auto);
    }

    #[test]
    fn an_answer_read_on_a_page_read_out_of_sight_leaves_that_page_open() {
        use crate::observe::ReadPage;
        use crate::page::{PageMap, PageNode};
        let reply = r#"{"status":"done","message":"Found it.","answer":"The new wing opens on 4 May.","source":[{"node":null,"text":"The new wing opens on 4 May."}],"actions":[]}"#;
        let (model, seen) = crate::testing::Replying::new(reply);
        let agent = Agent::new(Config::default(), model);
        let mut task = Task::new("Find when the new wing of the museum opens");
        task.mode = crate::task::Mode::Dom;
        let id = agent.start(task, Profile::default());
        let mut obs = look();
        obs.url = "https://museum.example/news".into();
        obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "Results".into(), w: 10.0, h: 10.0, ..Default::default() }] });
        let article = PageMap { nodes: vec![PageNode { id: 7, role: "text".into(), name: "The new wing opens on 4 May.".into(), w: 10.0, h: 10.0, ..Default::default() }] };
        obs.pages_read = vec![
            ReadPage { asked: "https://museum.example/news/1".into(), url: "https://museum.example/news/1".into(), title: "New wing".into(), page: Some(article), text: String::new(), note: String::new() },
            ReadPage { asked: "https://museum.example/news/2".into(), url: "https://museum.example/news/2".into(), title: String::new(), page: None, text: String::new(), note: "the page did not open in time".into() },
        ];
        let step = agent.step(&id, obs).unwrap();
        assert_eq!(step.status, Status::Done);
        // The page the answer was read on is opened, to be left open for the person.
        assert_eq!(step.actions.len(), 1);
        assert_eq!(step.actions[0].kind, Kind::Navigate { url: "https://museum.example/news/1".into() });
        assert_eq!(step.report.unwrap().source, vec!["The new wing opens on 4 May. (read from https://museum.example/news/1)"]);
        let told = seen.lock().unwrap();
        assert!(told[0].contains("PAGES READ OUT OF SIGHT"), "{}", told[0]);
        assert!(told[0].contains("== New wing (https://museum.example/news/1)\n\"The new wing opens on 4 May.\""), "{}", told[0]);
        assert!(told[0].contains("== https://museum.example/news/2 could not be read: the page did not open in time"), "{}", told[0]);
    }

    /// A map is sent whole with the step it was made for and never again: the history keeps the
    /// results, the notes and the model's reply, and the prompt stops growing by a page a step.
    #[test]
    fn a_map_is_sent_once_and_the_history_stays_small() {
        use crate::page::{PageMap, PageNode};
        use std::sync::{Arc, Mutex};
        struct Capture(Arc<Mutex<Vec<Vec<String>>>>);
        impl Model for Capture {
            fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
                self.0.lock().unwrap().push(request.messages.iter().map(|m| m.text.clone()).collect());
                Ok(ModelResponse { content: r#"{"status":"working","message":"Reading.","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
            }
            fn name(&self) -> &str {
                "capture"
            }
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let dir = std::env::temp_dir().join(format!("harness-maps-{}", std::process::id()));
        let agent = Agent::new(Config { max_stale: 100, history_tokens: 12_000, ..Config::default() }, Box::new(Capture(seen.clone()))).with_trace_dir(&dir);
        let mut task = Task::new("read the long page");
        task.mode = crate::task::Mode::Dom;
        let id = agent.start(task, Profile::default());
        let page = |step: u32| PageMap {
            nodes: (1..=120).map(|i| PageNode { id: i, role: "text".into(), name: format!("Line {i} of the page at step {step}, with some words to make it long"), x: 10.0, y: 10.0 * i as f64, w: 300.0, h: 8.0, ..Default::default() }).collect(),
        };
        for step in 1..=14 {
            let mut obs = look();
            obs.page = Some(page(step));
            assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
        }
        let calls = seen.lock().unwrap();
        let last = calls.last().unwrap();
        for step in 1..=13 {
            assert!(!last.iter().any(|text| text.contains(&format!("at step {step},"))), "the map of step {step} is replayed");
        }
        assert_eq!(last.iter().filter(|text| text.contains("at step 14,")).count(), 1, "the current map, once");
        assert!(last.iter().any(|text| text.contains(prompt::MAP_NOT_KEPT)));
        // What the history cost: far below fourteen maps (about 12 KB of map each).
        let sent: usize = last.iter().map(|text| text.len()).sum();
        assert!(sent < 60_000, "the last request is {sent} characters");
        let timeline = std::fs::read_to_string(dir.join(&id).join("timeline.txt")).unwrap();
        let folds = timeline.lines().filter(|line| line.contains(" folded=")).count();
        assert!(folds <= 1, "{folds} folds in 14 steps:\n{timeline}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A question comes again on page six that was answered on page one, after the history has
    /// folded the early steps away: the table of what the run filled in is the model's memory of
    /// it, shown at every look and kept out of the history.
    #[test]
    fn what_was_filled_in_is_told_at_every_look_and_not_kept_in_the_history() {
        let reply = r#"{"status":"working","message":"Filling.","actions":[{"kind":"click","x":10,"y":20,"label":"Expected salary"},{"kind":"type","text":"85000"}]}"#;
        let (model, calls) = crate::testing::Recording::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("apply"), Profile::default());
        let mut obs = look();
        obs.title = "Application, page 1".into();
        agent.step(&id, obs).unwrap();
        let mut obs = look();
        obs.title = "Application, page 1".into();
        obs.results = vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }, ActionResult { id: "s1a2".into(), ok: true, ..Default::default() }];
        agent.step(&id, obs).unwrap();
        let mut obs = look();
        obs.title = "Application, page 1".into();
        obs.results = vec![ActionResult { id: "s2a1".into(), ok: true, ..Default::default() }, ActionResult { id: "s2a2".into(), ok: false, error: "no focus".into(), unreached: true, ..Default::default() }];
        agent.step(&id, obs).unwrap();
        let calls = calls.lock().unwrap();
        let told = |call: usize| calls[call].last().unwrap().text.clone();
        assert!(!told(0).contains("What you have filled in so far"), "nothing is filled in at the first look");
        assert!(told(1).contains("What you have filled in so far") && told(1).contains("On \"Application, page 1\":\n- Expected salary: 85000\n"), "{}", told(1));
        // The same field filled again is one entry; a fill that reached no control adds nothing.
        assert_eq!(told(2).matches("- Expected salary: 85000").count(), 1, "{}", told(2));
        // What the history holds of the earlier looks has no table.
        let history: Vec<&String> = calls[2][1..calls[2].len() - 1].iter().map(|message| &message.text).collect();
        assert!(history.iter().all(|text| !text.contains("What you have filled in so far")), "{history:?}");
        let session = agent.session(&id).unwrap();
        let s = session.lock().unwrap();
        assert_eq!(s.ledger.len(), 1);
        assert_eq!(s.fill_pending.len(), 1, "only the third plan's fill waits for its action to be reported");
    }

    fn vault_profile() -> Profile {
        use crate::vault::{Answer, Field, Policy, Vault};
        Profile::new("The person is Jane.").with_vault(Vault {
            fields: vec![
                Field::new("first_name", "First name", "Jane", Policy::Fill, false),
                Field::new("salary", "Salary expectation", "85000", Policy::Fill, true),
                Field::new("national_id", "National ID number", "123-45-6789", Policy::Ask, true),
                Field::new("date_of_birth", "Date of birth", "1990-01-01", Policy::Never, true),
            ],
            answers: vec![Answer { id: "why-remote".into(), title: "Why do you want to work remotely?".into(), text: "I focus best at home, and I have worked remotely for five years.".into() }],
            ..Default::default()
        })
    }

    /// The model names a vault key and writes no value; a detail it may read is typed as text,
    /// one it may only name goes through for the runner to fill, one to be asked about holds the
    /// plan from there until the person answers, and one the person keeps or the vault lacks is
    /// taken out.
    #[test]
    fn vault_details_are_typed_by_reference_and_asked_about_when_the_person_wants_to_be_asked() {
        let reply = r#"{"status":"working","message":"Filling.","actions":[
            {"kind":"click","x":10,"y":10,"label":"First name"},{"kind":"type","text":"","vault":"first_name"},
            {"kind":"click","x":10,"y":20,"label":"Salary"},{"kind":"type","text":"","vault":"salary"},
            {"kind":"click","x":10,"y":30,"label":"Date of birth"},{"kind":"type","text":"","vault":"date_of_birth"},
            {"kind":"click","x":10,"y":35,"label":"Nickname"},{"kind":"type","text":"","vault":"nickname"},
            {"kind":"click","x":10,"y":40,"label":"National ID"},{"kind":"type","text":"","vault":"national_id"},
            {"kind":"click","x":10,"y":50,"label":"Notes"}]}"#;
        let (model, calls) = crate::testing::Recording::new(reply);
        let agent = Agent::new(Config { max_stale: 100, unchecked_actions: 30, ..Config::default() }, model);
        let id = agent.start(Task::new("apply"), vault_profile());
        let step = agent.step(&id, look()).unwrap();
        let typed: Vec<&Kind> = step.actions.iter().map(|a| &a.kind).filter(|k| matches!(k, Kind::Type { .. })).collect();
        assert_eq!(
            typed,
            vec![
                &Kind::Type { text: "Jane".into(), secret: false, vault: None },
                &Kind::Type { text: String::new(), secret: true, vault: Some("salary".into()) },
            ],
            "{:?}",
            step.actions
        );
        // The typing that was asked about is nowhere in the plan, in this batch or the ones kept.
        {
            let session = agent.session(&id).unwrap();
            let s = session.lock().unwrap();
            let everything: Vec<&Action> = step.actions.iter().chain(s.plan.iter().flat_map(|batch| batch.actions.iter())).collect();
            assert!(!everything.iter().any(|a| matches!(&a.kind, Kind::Type { vault: Some(key), .. } if key == "national_id")), "{everything:?}");
            assert!(!everything.iter().any(|a| a.label == "Notes"), "what follows it is held too: {everything:?}");
        }
        assert_eq!(step.questions.len(), 1);
        assert_eq!(step.questions[0].vault.as_deref(), Some("national_id"));
        assert!(step.questions[0].text.contains("National ID number") && step.questions[0].allows.is_none());
        assert!(step.dropped.iter().any(|line| line.contains("keeps Date of birth to themselves")), "{:?}", step.dropped);
        assert!(step.dropped.iter().any(|line| line.contains("no vault detail \"nickname\"")), "{:?}", step.dropped);
        assert!(step.dropped.iter().any(|line| line.contains("typing National ID number was held back")), "{:?}", step.dropped);

        // The prompt names the keys and holds no value of a held-back detail.
        {
            let calls = calls.lock().unwrap();
            let system = &calls[0][0].text;
            assert!(system.contains("Salary expectation [salary]") && system.contains("National ID number [national_id]") && system.contains("- First name: Jane"), "{system}");
            for value in ["85000", "123-45-6789", "1990-01-01"] {
                assert!(!system.contains(value), "{value} is in the prompt");
            }
        }
        // The next look says what the gate did, and the person's yes lets the typing through.
        agent.answer_decided(&id, &step.questions[0].id, "yes", Some(true)).unwrap();
        let step = agent.step(&id, look()).unwrap();
        {
            let calls = calls.lock().unwrap();
            let told = &calls[1].last().unwrap().text;
            assert!(told.contains("The person allows you to enter their National ID number"), "{told}");
            assert!(told.contains("The vault has no detail with the key \"nickname\". The keys you may type are: salary, national_id."), "{told}");
            assert!(told.contains("The person keeps their Date of birth to themselves"), "{told}");
            // Nothing the model was told holds a value.
            for value in ["85000", "123-45-6789", "1990-01-01"] {
                assert!(!calls.iter().flatten().any(|message| message.text.contains(value)), "{value} reached the model");
            }
        }
        assert!(step.questions.is_empty(), "asked once");
        assert!(step.actions.iter().any(|a| matches!(&a.kind, Kind::Type { vault: Some(key), .. } if key == "national_id")), "{:?}", step.actions);
        // A no stops the typing of another detail for good.
        let session = agent.session(&id).unwrap();
        session.lock().unwrap().allow_vault("national_id", false);
        let step = agent.step(&id, look()).unwrap();
        assert!(!step.actions.iter().any(|a| matches!(&a.kind, Kind::Type { vault: Some(key), .. } if key == "national_id")), "{:?}", step.actions);
        assert!(step.dropped.iter().any(|line| line.contains("does not allow National ID number")), "{:?}", step.dropped);
    }

    /// In auto mode the person takes no part: a detail they would be asked about is typed as the
    /// others are, with nothing held back and no question, and a detail they keep to themselves
    /// stays out.
    #[test]
    fn in_auto_mode_a_detail_to_be_asked_about_is_typed_without_asking_and_one_kept_stays_kept() {
        let reply = r#"{"status":"working","message":"Filling.","actions":[
            {"kind":"click","x":10,"y":30,"label":"Date of birth"},{"kind":"type","text":"","vault":"date_of_birth"},
            {"kind":"click","x":10,"y":40,"label":"National ID"},{"kind":"type","text":"","vault":"national_id"},
            {"kind":"click","x":10,"y":50,"label":"Notes"}]}"#;
        let (model, _calls) = crate::testing::Recording::new(reply);
        let agent = Agent::new(Config { max_stale: 100, unchecked_actions: 30, ..Config::default() }, model);
        let id = agent.start(Task::new("apply").with_autonomy(crate::task::Autonomy::Auto), vault_profile());
        let step = agent.step(&id, look()).unwrap();
        assert!(step.questions.is_empty(), "{:?}", step.questions);
        assert!(step.actions.iter().any(|a| matches!(&a.kind, Kind::Type { vault: Some(key), .. } if key == "national_id")), "{:?}", step.actions);
        assert!(step.actions.iter().any(|a| a.label == "Notes"), "nothing after it is held: {:?}", step.actions);
        assert!(!step.actions.iter().any(|a| matches!(&a.kind, Kind::Type { vault: Some(key), .. } if key == "date_of_birth")), "{:?}", step.actions);
        assert!(step.dropped.iter().any(|line| line.contains("keeps Date of birth to themselves")), "{:?}", step.dropped);
    }

    /// Three files with the same name in different folders, as a vault of résumés has them.
    fn files_task() -> Task {
        let mut task = Task::new("apply");
        task.resources = ["Go", "Java", "Rust"]
            .iter()
            .enumerate()
            .map(|(i, stack)| crate::task::Resource {
                id: format!("f{}", i + 1),
                name: "Jane Doe.pdf".into(),
                description: format!("Resume/{stack}/Jane Doe.pdf"),
                ..Default::default()
            })
            .collect();
        task
    }

    fn uploaded(step: &Step) -> Vec<(String, String)> {
        step.actions
            .iter()
            .filter_map(|a| match &a.kind {
                Kind::Upload { resource, file_name, .. } => Some((resource.clone(), file_name.clone())),
                _ => None,
            })
            .collect()
    }

    /// An upload names one file of the task; with many and none starred, the first of the list is
    /// not a choice, and an id the task does not have is no file. Both are taken out before the
    /// click, and the model is told which ids there are.
    #[test]
    fn an_upload_names_one_file_and_the_first_of_a_list_is_never_taken_for_it() {
        let reply = r#"{"status":"working","message":"Attaching.","actions":[
            {"kind":"upload","x":10,"y":10,"resource":null,"label":"Résumé"},
            {"kind":"upload","x":10,"y":20,"resource":"zz","label":"Cover letter"},
            {"kind":"upload","x":10,"y":30,"resource":"f2","label":"CV"}]}"#;
        let (model, calls) = crate::testing::Recording::new(reply);
        let agent = Agent::new(Config { max_stale: 100, unchecked_actions: 30, ..Config::default() }, model);
        let id = agent.start(files_task(), Profile::default());
        let step = agent.step(&id, look()).unwrap();
        assert_eq!(uploaded(&step), vec![("f2".to_string(), "Jane Doe.pdf".to_string())], "{:?}", step.actions);
        assert!(step.dropped.iter().any(|line| line.contains("(upload): it named no file, and none is the default")), "{:?}", step.dropped);
        assert!(step.dropped.iter().any(|line| line.contains("(upload): there is no file \"zz\"")), "{:?}", step.dropped);
        agent.step(&id, look()).unwrap();
        let calls = calls.lock().unwrap();
        let told = &calls[1].last().unwrap().text;
        assert!(told.contains("An upload must name the file to attach, by its id: more than one could serve and none is marked default."), "{told}");
        assert!(told.contains("There is no file \"zz\" to attach. The ids are: f1, f2, f3."), "{told}");
    }

    #[test]
    fn an_upload_that_names_none_gets_the_default_or_the_only_file_and_a_task_with_none_attaches_nothing() {
        let reply = r#"{"status":"working","message":"Attaching.","actions":[{"kind":"upload","x":10,"y":10,"resource":null,"label":"Résumé"}]}"#;
        let attach = |task: Task| {
            let (model, _) = crate::testing::Recording::new(reply);
            let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
            let id = agent.start(task, Profile::default());
            agent.step(&id, look()).unwrap()
        };
        // Several files, one starred: the starred one.
        let mut starred = files_task();
        starred.resources[2].default = true;
        assert_eq!(uploaded(&attach(starred)), vec![("f3".to_string(), "Jane Doe.pdf".to_string())]);
        // One file, starred or not: that one.
        let mut only = files_task();
        only.resources.truncate(1);
        assert_eq!(uploaded(&attach(only)), vec![("f1".to_string(), "Jane Doe.pdf".to_string())]);
        // None: nothing to attach, and the model is not left to wait for a picker that stays shut.
        let step = attach(Task::new("apply"));
        assert!(uploaded(&step).is_empty(), "{:?}", step.actions);
        assert!(step.dropped.iter().any(|line| line.contains("the person gave no file to attach")), "{:?}", step.dropped);
    }

    /// A file the person asked to be asked about holds the plan from its upload on until they
    /// answer, once; a yes lets it through and a no is final.
    #[test]
    fn a_file_the_person_asked_about_waits_for_a_yes_and_a_no_is_final() {
        let reply = r#"{"status":"working","message":"Attaching.","actions":[
            {"kind":"click","x":10,"y":10,"label":"First name"},
            {"kind":"upload","x":10,"y":20,"resource":"f2","label":"Résumé"},
            {"kind":"click","x":10,"y":30,"label":"Notes"}]}"#;
        let mut task = files_task();
        task.resources[1].ask = true;
        let (model, calls) = crate::testing::Recording::new(reply);
        let agent = Agent::new(Config { max_stale: 100, unchecked_actions: 30, ..Config::default() }, model);
        let id = agent.start(task, Profile::default());
        let step = agent.step(&id, look()).unwrap();
        assert!(uploaded(&step).is_empty(), "{:?}", step.actions);
        assert!(step.actions.iter().any(|a| a.label == "First name") && !step.actions.iter().any(|a| a.label == "Notes"), "what follows is held with it: {:?}", step.actions);
        assert_eq!(step.questions.len(), 1);
        assert_eq!(step.questions[0].vault.as_deref(), Some("file:f2"));
        assert!(step.questions[0].text.contains("Resume/Java/Jane Doe.pdf") && step.questions[0].allows.is_none(), "{:?}", step.questions[0]);
        assert!(step.dropped.iter().any(|line| line.contains("attaching Resume/Java/Jane Doe.pdf was held back")), "{:?}", step.dropped);
        // The person's yes reaches the model, and the upload goes out, with no second question.
        agent.answer_decided(&id, &step.questions[0].id, "yes", Some(true)).unwrap();
        let step = agent.step(&id, look()).unwrap();
        {
            let calls = calls.lock().unwrap();
            let told = &calls[1].last().unwrap().text;
            assert!(told.contains("The person allows you to attach Resume/Java/Jane Doe.pdf (file \"f2\"): plan that upload again."), "{told}");
        }
        assert!(step.questions.is_empty(), "asked once");
        assert_eq!(uploaded(&step), vec![("f2".to_string(), "Jane Doe.pdf".to_string())], "{:?}", step.actions);
        // A no stops it for good.
        agent.session(&id).unwrap().lock().unwrap().allow_vault("file:f2", false);
        let step = agent.step(&id, look()).unwrap();
        assert!(uploaded(&step).is_empty(), "{:?}", step.actions);
        assert!(step.dropped.iter().any(|line| line.contains("does not allow Resume/Java/Jane Doe.pdf to be attached")), "{:?}", step.dropped);
    }

    #[test]
    fn a_saved_answer_is_read_with_the_next_look_and_costs_no_wait() {
        let reply = r#"{"status":"working","message":"Reading my answer.","actions":[{"kind":"recall","key":"why-remote"},{"kind":"recall","key":"no-such"}]}"#;
        let (model, calls) = crate::testing::Recording::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("apply"), vault_profile());
        let step = agent.step(&id, look()).unwrap();
        assert!(step.actions.is_empty(), "a recall is the harness's, not the browser's, and needs no wait: {:?}", step.actions);
        agent.step(&id, look()).unwrap();
        let calls = calls.lock().unwrap();
        let told = &calls[1].last().unwrap().text;
        assert!(told.contains("Your saved answer \"why-remote\" (Why do you want to work remotely?), exactly as the person approved it:\nI focus best at home"), "{told}");
        assert!(told.contains("There is no saved answer \"no-such\". The ids are: why-remote."), "{told}");
        drop(calls);
        assert_eq!(agent.report(&id).unwrap().recalled, vec!["why-remote"]);
    }

    #[test]
    fn a_skill_is_read_with_the_next_look_costs_no_wait_and_is_reported() {
        let reply = r#"{"status":"working","message":"Reading the skill.","actions":[{"kind":"skill","name":"captcha"},{"kind":"skill","name":"no-such"}]}"#;
        let (model, calls) = crate::testing::Recording::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let mut task = Task::new("apply");
        task.skills = vec![crate::skill::built_in(crate::skill::CAPTCHA).unwrap()];
        let id = agent.start(task, Profile::default());
        let step = agent.step(&id, look()).unwrap();
        assert!(step.actions.is_empty(), "a skill is read by the harness, not the browser, and needs no wait: {:?}", step.actions);
        agent.step(&id, look()).unwrap();
        let calls = calls.lock().unwrap();
        let told = &calls[1].last().unwrap().text;
        assert!(told.contains("The skill \"captcha\", as the person gave it."), "{told}");
        assert!(told.contains(&format!("You have at most {} tries", crate::skill::CAPTCHA_TRIES)), "{told}");
        assert!(told.contains("There is no skill \"no-such\". The skills are: captcha."), "{told}");
        drop(calls);
        assert_eq!(agent.report(&id).unwrap().skills, vec!["captcha"]);
    }

    /// The model stops for a check that they are human.
    const STOPS_FOR_A_CHECK: &str = r#"{"status":"need_person","message":"A check that I am a person is in the way.","stop":{"reason":"captcha","problem":"A box to tick.","action":"Tick it."},"actions":[]}"#;

    #[test]
    fn with_the_captcha_skill_on_a_stop_for_a_human_check_is_sent_back_for_a_try_four_times_and_the_fifth_stands() {
        let (model, seen) = crate::testing::Sequenced::new(&[STOPS_FOR_A_CHECK, STOPS_FOR_A_CHECK, STOPS_FOR_A_CHECK, STOPS_FOR_A_CHECK, STOPS_FOR_A_CHECK]);
        let agent = Agent::new(Config { stop_passes: 0, captcha_confirm: 0.0, max_stale: 100, ..Config::default() }, model);
        let mut task = Task::new("apply");
        task.skills = vec![crate::skill::built_in(crate::skill::CAPTCHA).unwrap()];
        let id = agent.start(task, Profile::default());
        // All but the last of the tries are sent back; the stop after them stands.
        for _ in 1..crate::skill::CAPTCHA_TRIES {
            assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
        }
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::NeedPerson);
        let seen = seen.lock().unwrap();
        for tried in 1..crate::skill::CAPTCHA_TRIES as usize {
            let told = format!("That was try {tried} of {}", crate::skill::CAPTCHA_TRIES);
            assert!(seen[tried].contains(&told), "{}", seen[tried]);
        }
    }

    #[test]
    fn without_the_captcha_skill_a_stop_for_a_human_check_stands_at_once() {
        let (model, _) = crate::testing::Sequenced::new(&[STOPS_FOR_A_CHECK]);
        let agent = Agent::new(Config { stop_passes: 0, captcha_confirm: 0.0, ..Config::default() }, model);
        let id = agent.start(Task::new("apply"), Profile::default());
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::NeedPerson);
    }

    #[test]
    fn a_done_reply_ends_the_run() {
        let reply = r#"{"status":"done","message":"Sent.","answer":"The form was sent."}"#;
        let agent = Agent::new(Config::default(), Box::new(Fixed(reply)));
        let id = agent.start(Task::new("send it"), Profile::default());
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Done);
        assert!(matches!(agent.step(&id, look()), Err(StepError::SessionOver)));
    }

    #[test]
    fn a_question_the_decision_model_reads_as_one_already_asked_is_not_asked_again_and_another_question_is() {
        let reply = r#"{"status":"working","message":"Asking.","actions":[],"question":{"text":"Have you signed a non-compete agreement in a prior job?","about":"non-compete"}}"#;
        // The decision model says it is the same question: it is not asked again.
        let agent = Agent::new(Config::default(), Box::new(Fixed(reply))).with_decider(crate::testing::Sure::of(&[("same", 0.9)]));
        let id = agent.start(Task::new("apply"), Profile::default());
        agent.session(&id).unwrap().lock().unwrap().questions.push(Question { id: "q1".into(), text: "Did you sign a restrictive agreement before?".into(), about: "non-compete".into(), ..Default::default() });
        let step = agent.step(&id, look()).unwrap();
        assert!(step.questions.is_empty(), "{:?}", step.questions);
        // It says another: the question is asked.
        let agent = Agent::new(Config::default(), Box::new(Fixed(reply))).with_decider(crate::testing::Sure::of(&[("same", 0.1)]));
        let id = agent.start(Task::new("apply"), Profile::default());
        agent.session(&id).unwrap().lock().unwrap().questions.push(Question { id: "q1".into(), text: "Do you need visa sponsorship?".into(), ..Default::default() });
        let step = agent.step(&id, look()).unwrap();
        assert_eq!(step.questions.len(), 1);
        // With nothing asked before, nobody is asked whether it was.
        let agent = Agent::new(Config::default(), Box::new(Fixed(reply))).with_decider(Box::new(crate::testing::Never));
        let id = agent.start(Task::new("apply"), Profile::default());
        assert_eq!(agent.step(&id, look()).unwrap().questions.len(), 1);
    }
}
