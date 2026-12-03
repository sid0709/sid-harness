//! The task as the harness understands it: the goal, what "done" looks like, the resources
//! given, and how hard to push before stopping. Built from the chat message that started the run.
//!
//! A sentence in the prompt is advice, not a guard. What the person said about the task ("create
//! an account if you must", "do not stop unless you have to") lives here as numbers and lists the
//! gates read, so the run keeps the promise whether or not the model remembers it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::grants::Grants;

/// One task, as given in chat and read into shape.
#[derive(Clone, Debug)]
pub struct Task {
    /// The goal in the person's words.
    pub goal: String,
    /// Where to begin. `None` means the page the browser is on.
    pub start_url: Option<String>,
    /// What the screen shows when the task is done, in words. Written at the start, by the
    /// person or by the model from the goal. A "done" from the model is checked against it.
    pub done_when: String,
    /// What the request asks for, one requirement a line, in the request's own words: each condition the result
    /// must meet, the means the request names, and what the person gets. Written at the start, by the person or by
    /// the model from the goal (`intake.rs`); the end of the run is read against each of them (`gate::hold_done`).
    /// Empty when none was written, and then the request itself is the one requirement (`Task::requirements_or_goal`).
    pub requirements: Vec<String>,
    /// How to go about the task, a few conditional lines written as conditions on the screen, and
    /// what to watch out for. Written at the start, by the person or by the model from the goal; a
    /// model with no reasoning of its own does far better when the thinking was done before the
    /// run. Empty leaves the model to its own judgment.
    pub approach: Vec<String>,
    pub watch_out: Vec<String>,
    /// The stages of the task, in order, when what one finds decides what the next does (`docs/milestones-plan.md`):
    /// written at the start by the intake, empty for most tasks. Fixed for the whole run, like the rest of what the
    /// standing instruction holds: it decides once whether the model is told of milestones and asked about them, so the
    /// prompt the provider caches stays the same; the stages as the run goes are the session's.
    pub milestones: Vec<Milestone>,
    /// Files the task may use. The model sees ids, names and descriptions; the bytes stay here
    /// and go to the browser only at an upload.
    pub resources: Vec<Resource>,
    /// How hard to push before the run ends for the person.
    pub persistence: Persistence,
    /// What the run may do on its own among the actions that commit something beyond the page.
    /// A kind not listed follows the mode: asked about in ask mode, let go in auto mode.
    pub allowances: BTreeMap<Irreversible, Allowance>,
    /// How many of the task's decisions the person leaves to the run: ask mode (the default) asks
    /// before what commits them and remembers a yes; auto mode hands every decision to the run,
    /// and the person's own words are its only limit.
    pub autonomy: Autonomy,
    /// What the person allowed on earlier runs, by site and kind (`grants.rs`): in ask mode, a
    /// kind they said yes to on this site is not asked about again.
    pub grants: Grants,
    /// Whether the run may look at a whole long page as several screenshots (a survey) and plan
    /// it at once. Off, the model sees one screen at a time, as a person does. Never in DOM mode.
    pub survey: bool,
    /// How the model sees the page: as a screenshot, or as the page map and no picture.
    pub mode: Mode,
    /// What earlier runs learned of the site the task is on: the address of the page that
    /// answered, a control that mattered, a trap. Shown to the model, which trusts the page
    /// over them. Empty for a first run.
    pub site_notes: Vec<String>,
    /// Whether the request asks to be shown the page ("show me", "show the page that says
    /// so"): only then must what shows the task done be on the screen at the end, and a checker
    /// reads the screen for it. Otherwise the answer and its source, read from the page, end
    /// the run, and the screen is left as it is.
    pub show_screen: bool,
    /// What a web search returned for the request before the run, one line per page (its
    /// title, address and a few words of it), when the route allowed a search (`route.rs`):
    /// pages to consider, which the model opens and reads before it relies on them.
    pub web_results: Vec<String>,
    /// Searches written for the request once the run was to begin with a search engine
    /// (`queries.rs`), the best first: what to ask it, in place of the request's own words. Empty
    /// when the run did not begin with one.
    pub search_queries: Vec<String>,
    /// What those searches pointed to, one line each, for the model to check on the pages
    /// themselves: a search's own summary of what the pages say, and the candidates the pages
    /// named with how each was checked. Leads, never answers.
    pub leads: Vec<String>,
    /// What earlier runs learned of how to work a kind of control on a site (`recipes.rs`), given
    /// with the task; empty when none was kept.
    pub recipes: crate::recipes::Recipes,
    /// The plans that carried a page of this site on in earlier runs (`plans.rs`): a page seen again in the
    /// same state is not planned again by the driving model. Empty for a first run.
    pub plans: crate::plans::Plans,
    /// What was said and done earlier in this conversation (`thread.rs`), as the run is told it:
    /// a record, within a budget, fixed for the whole run so that the prompt the provider caches
    /// is the same at every step. Empty when the chat has no earlier turn, or the run was given
    /// no thread.
    pub conversation: String,
    /// The language the person wants to be answered in, by its name in English ("Korean"); empty for the language they
    /// write in. Fixed for the whole run, like the rest of what the standing instruction holds.
    pub language: String,
    /// Whether the browser the run works in has tabs the run can go between: a page may open one,
    /// and the model is told of the tab actions and the list of tabs (`Observation::tabs`). Fixed for
    /// the whole run, like the rest of what the standing instruction holds, so that the prompt the
    /// provider caches is the same at every step. The runner sets it for the app's browser; a task
    /// read from a file never has it.
    pub tabs: bool,
    /// The skills the person turned on (`skill.rs`): the standing instruction holds a line for each, its name and when to read
    /// it, and its text comes with a look only when the model asks for it with a `skill` action. Fixed for the whole run, like the
    /// rest of what the standing instruction holds, so that the prompt the provider caches is the same at every step.
    pub skills: Vec<crate::skill::Skill>,
}

/// One stage of a task: what it is called for the person, what shows it done, and who does it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Milestone {
    pub title: String,
    pub done_when: String,
    #[serde(default)]
    pub by: By,
}

/// Who does a stage: the run, on web pages; or the connected apps (the person's mail or calendar), after the run, since
/// what they read never reaches the model that drives the browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    #[default]
    Browser,
    Apps,
}

/// How many of a task's decisions the person leaves to the run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Autonomy {
    /// A kind of action that commits the person beyond the page (send, post, make an account,
    /// agree or certify in their name) is asked about first, unless the request allows it or the
    /// person said yes to it on this site before; a yes is kept for the next run.
    #[default]
    Ask,
    /// The person handed the run every decision: a kind of action the request does not rule out
    /// goes out without asking, the model is told so, and it stops only for what it cannot do
    /// itself (a CAPTCHA, a code, a sign-in or a document it was not given).
    Auto,
}

impl Autonomy {
    /// The mode named by a setting or a flag: `ask` or `auto`.
    pub fn of(name: &str) -> Option<Autonomy> {
        match name.trim().to_lowercase().as_str() {
            "ask" => Some(Autonomy::Ask),
            "auto" => Some(Autonomy::Auto),
            _ => None,
        }
    }
}

/// The two ways the model sees a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// A screenshot each step; points are pixels of it.
    #[default]
    Image,
    /// The page map each step (`page.rs`) and no picture; actions name nodes by number.
    Dom,
    /// The page map each step, and a picture of the screen beside it at every look, as a person
    /// sees the page; a sign that the map was not enough (a check the checker could not tell
    /// twice, a click that missed or was covered, a drag, a page with no map at all) says what
    /// to look at closely. What the screen shows and the map has no
    /// node for is read off the picture and comes as `seen` lines. Actions name nodes by number,
    /// or a point when neither the map nor the screen's lines have what the picture shows.
    Hybrid,
}

impl Task {
    /// A task with a goal and the defaults: 150 steps, stops where a person is needed, asks
    /// before anything irreversible, surveys on.
    pub fn new(goal: impl Into<String>) -> Self {
        Task {
            goal: goal.into(),
            start_url: None,
            done_when: String::new(),
            requirements: Vec::new(),
            approach: Vec::new(),
            watch_out: Vec::new(),
            milestones: Vec::new(),
            resources: Vec::new(),
            persistence: Persistence::default(),
            allowances: BTreeMap::new(),
            autonomy: Autonomy::Ask,
            grants: Grants::default(),
            survey: true,
            mode: Mode::Image,
            site_notes: Vec::new(),
            show_screen: false,
            web_results: Vec::new(),
            search_queries: Vec::new(),
            leads: Vec::new(),
            recipes: crate::recipes::Recipes::default(),
            plans: crate::plans::Plans::default(),
            conversation: String::new(),
            language: String::new(),
            tabs: false,
            skills: Vec::new(),
        }
    }

    /// Whether the model sees the page map and no picture.
    /// Whether the model reads the page map (DOM mode, or hybrid mode, which adds a picture on
    /// a signal).
    pub fn dom_mode(&self) -> bool {
        matches!(self.mode, Mode::Dom | Mode::Hybrid)
    }

    /// Whether a picture of the screen comes with the map at every look.
    pub fn hybrid(&self) -> bool {
        self.mode == Mode::Hybrid
    }

    /// What the end of the run is read against: the requirements written for the task, else the request itself.
    pub fn requirements_or_goal(&self) -> Vec<String> {
        let written: Vec<String> = self.requirements.iter().map(|line| line.trim()).filter(|line| !line.is_empty()).map(str::to_string).collect();
        if written.is_empty() { vec![self.goal.trim().to_string()] } else { written }
    }

    /// Sets what the run may do on its own for one kind of irreversible action.
    pub fn allow(mut self, kind: Irreversible, allowance: Allowance) -> Self {
        self.allowances.insert(kind, allowance);
        self
    }

    /// Sets how many of the task's decisions the run takes. Auto mode pushes to the end: the run
    /// stops only for what a person alone can do, and a decision is its own to take.
    pub fn set_autonomy(&mut self, autonomy: Autonomy) {
        self.autonomy = autonomy;
        if autonomy == Autonomy::Auto {
            self.persistence = Persistence { max_steps: self.persistence.max_steps, ..Persistence::relentless() };
        }
    }

    /// The task in the given mode.
    pub fn with_autonomy(mut self, autonomy: Autonomy) -> Self {
        self.set_autonomy(autonomy);
        self
    }

    /// What the run may do for one kind of irreversible action: what was set, else what the mode
    /// says (ask mode asks first, auto mode goes ahead).
    pub fn allowance(&self, kind: Irreversible) -> Allowance {
        self.allowances.get(&kind).copied().unwrap_or(match self.autonomy {
            Autonomy::Ask => Allowance::Ask,
            Autonomy::Auto => Allowance::Auto,
        })
    }

    /// The same, on the page the run is on, in a run that began on `from`: a kind the run would ask about is let go
    /// when the person said yes to it on this site before (from the same site, `grants.rs`). A "never" stays never.
    pub fn allowance_on(&self, url: &str, from: &str, kind: Irreversible) -> Allowance {
        match self.allowance(kind) {
            Allowance::Ask if self.grants.allows(url, from, kind) => Allowance::Auto,
            other => other,
        }
    }

    /// Whether the run may end for the person for this reason. The harness's own reasons (the
    /// page stopped responding, the step limit) always may; the model's are policy.
    pub fn may_stop_for(&self, reason: StopReason) -> bool {
        reason.is_harness_own() || self.persistence.stop_for.contains(&reason)
    }

    /// The resource with this id, when the task has one.
    pub fn resource(&self, id: &str) -> Option<&Resource> {
        self.resources.iter().find(|r| r.id == id)
    }

    /// The skill of this name, when the run was given it.
    pub fn skill(&self, name: &str) -> Option<&crate::skill::Skill> {
        self.skills.iter().find(|skill| skill.name == name)
    }

    /// The file an upload that names none gets: the one the person starred, else the only one
    /// the task has. With several and no star there is no obvious file, and none is taken: the
    /// first of the list is not a choice.
    pub fn default_resource(&self) -> Option<&Resource> {
        self.resources.iter().find(|r| r.default).or_else(|| if self.resources.len() == 1 { self.resources.first() } else { None })
    }
}

/// A file the task may use.
#[derive(Clone, Default)]
pub struct Resource {
    /// How the model names it.
    pub id: String,
    /// The file name the page gets.
    pub name: String,
    /// The media type (`application/pdf`, ...).
    pub media_type: String,
    /// What it is, in words, for the model to choose by: for a file of the vault, where it is
    /// kept (`Resume - Stanley/Go + Rust/Stanley Wang.pdf`).
    pub description: String,
    /// A short note of what is in it, written by a model when the person asked for their files
    /// to be described. It follows the description as far as the standing instruction has room
    /// for notes (`prompt::files_section`), and is what the model reads, never an instruction.
    pub memo: String,
    pub bytes: Vec<u8>,
    /// The file an upload that names none gets: the one the person starred.
    pub default: bool,
    /// The person is asked first, each run, before it is attached.
    pub ask: bool,
}

impl fmt::Debug for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resource")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("description", &self.description)
            .field("memo", &self.memo)
            .field("bytes", &format_args!("{} bytes", self.bytes.len()))
            .field("default", &self.default)
            .field("ask", &self.ask)
            .finish()
    }
}

/// How hard the run pushes before it ends for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Persistence {
    /// The most steps the run may take before it ends as stuck.
    pub max_steps: u32,
    /// The reasons the model may end the run for the person. A stop for any other reason is sent
    /// back with a note to keep going.
    pub stop_for: BTreeSet<StopReason>,
}

impl Persistence {
    pub const DEFAULT_MAX_STEPS: u32 = 150;

    /// Push to the end: stop only for what a person alone can do (a CAPTCHA, a code, an
    /// identity, money, credentials the run does not have, a site that refuses the account, a
    /// task the page says cannot be done here). A detail only the person has is not a reason to
    /// stop: this is the policy of a person who takes no part (auto mode) or who said not to be
    /// asked, so the field is left, the rest is done, and the answer says what was left.
    pub fn relentless() -> Self {
        let mut stop_for = StopReason::unavoidable();
        stop_for.remove(&StopReason::MissingDetail);
        Persistence { max_steps: Self::DEFAULT_MAX_STEPS, stop_for }
    }
}

impl Default for Persistence {
    /// Stop for what a person alone can do, for a page that would not take what was asked of it,
    /// and for a decision or anything else the model judges the person must see.
    fn default() -> Self {
        let mut stop_for = StopReason::unavoidable();
        stop_for.insert(StopReason::PageProblem);
        stop_for.insert(StopReason::Decision);
        stop_for.insert(StopReason::Other);
        Persistence { max_steps: Self::DEFAULT_MAX_STEPS, stop_for }
    }
}

/// Why a run ends without being done. The model names the first twelve; the harness itself the
/// rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// A human check on the page.
    Captcha,
    /// A code sent to a phone or an inbox the run cannot read.
    VerificationCode,
    /// A link in an email the person must open.
    VerificationLink,
    /// An identity number, a document, or a legal signature.
    Identity,
    /// Money.
    Payment,
    /// A sign-in the run has no credentials for.
    Credentials,
    /// The site refused the sign-in, the new account, and the password reset.
    AccountRejected,
    /// The page shows the task cannot be done here (closed, offline only, the wrong page).
    Unavailable,
    /// A choice only the person can make.
    Decision,
    /// A required field the person's details do not answer, and nothing can reasonably infer.
    MissingDetail,
    /// The page would not take what was asked of it.
    PageProblem,
    Other,
    /// The screen did not change for too many steps in a row.
    NoChange,
    /// The run reached its step limit.
    StepLimit,
    /// The time given for the task was used up (`Config::budget`).
    TimeLimit,
    /// The same action failed too many steps in a row.
    RepeatedFailure,
    /// The run kept changing the same control and it would not settle (`progress.rs`).
    NoProgress,
    /// The model said done, but the screen never confirmed it.
    NotConfirmed,
    /// An action the person reserved for themselves was all that was left: the run ends ready
    /// for them to do it.
    Reserved,
}

impl StopReason {
    /// The reasons a person alone can deal with: the floor of any persistence policy.
    pub fn unavoidable() -> BTreeSet<StopReason> {
        [
            StopReason::Captcha,
            StopReason::VerificationCode,
            StopReason::VerificationLink,
            StopReason::Identity,
            StopReason::Payment,
            StopReason::Credentials,
            StopReason::AccountRejected,
            StopReason::Unavailable,
            StopReason::MissingDetail,
        ]
        .into_iter()
        .collect()
    }

    /// Whether the harness, not the model, names this reason: these end the run whatever the
    /// policy says, because the harness has already judged the run cannot go on.
    pub fn is_harness_own(self) -> bool {
        matches!(
            self,
            StopReason::NoChange | StopReason::StepLimit | StopReason::TimeLimit | StopReason::RepeatedFailure | StopReason::NoProgress | StopReason::NotConfirmed | StopReason::Reserved
        )
    }
}

/// An action that commits something beyond the page and cannot be taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Irreversible {
    /// Sends or submits to someone: an application, a message, an order.
    Send,
    Pay,
    /// Publishes where others see it.
    Post,
    Delete,
    CreateAccount,
    /// Agrees, certifies, consents or signs in the person's name: a box that says "I certify that
    /// all of this is true", terms accepted, an electronic signature.
    Attest,
}

impl Irreversible {
    /// The action as a verb phrase: "send or submit", "pay", ...
    pub fn verb(self) -> &'static str {
        match self {
            Irreversible::Send => "send or submit",
            Irreversible::Pay => "pay",
            Irreversible::Post => "post",
            Irreversible::Delete => "delete",
            Irreversible::CreateAccount => "create an account",
            Irreversible::Attest => "agree, certify or sign",
        }
    }

    /// Whether a yes to this kind is kept for the next run (`grants.rs`). Money and deletion are
    /// not: each one is its own decision, with its own amount or its own thing.
    pub fn remembered(self) -> bool {
        !matches!(self, Irreversible::Pay | Irreversible::Delete)
    }
}

/// What the run may do on its own for one kind of irreversible action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Allowance {
    /// Do it without asking.
    Auto,
    /// Ask the person first; go on with the rest of the task while waiting.
    #[default]
    Ask,
    /// Never do it; when nothing else is left, end the run as ready for the person to do it.
    Never,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_not_listed_follows_the_mode_and_a_kind_listed_stays_as_listed() {
        assert_eq!(Task::new("apply").allowance(Irreversible::Attest), Allowance::Ask);
        let auto = Task::new("apply").allow(Irreversible::Delete, Allowance::Never).with_autonomy(Autonomy::Auto);
        assert_eq!(auto.allowance(Irreversible::Attest), Allowance::Auto);
        assert_eq!(auto.allowance(Irreversible::Pay), Allowance::Auto);
        assert_eq!(auto.allowance(Irreversible::Delete), Allowance::Never);
        // Auto mode stops only for what a person alone can do; ask mode also for a decision.
        assert_eq!(auto.persistence.stop_for, Persistence::relentless().stop_for);
        assert!(!auto.may_stop_for(StopReason::Decision));
        assert!(Task::new("apply").may_stop_for(StopReason::Decision));
        // A person who takes no part is not asked for a detail they have: the run leaves the field. Ask mode still asks.
        assert!(!auto.may_stop_for(StopReason::MissingDetail));
        assert!(Task::new("apply").may_stop_for(StopReason::MissingDetail));
        assert_eq!(Autonomy::of(" Auto "), Some(Autonomy::Auto));
        assert_eq!(Autonomy::of("whatever"), None);
    }

    #[test]
    fn a_yes_kept_for_a_site_lets_an_ask_go_there_and_a_never_stays_never() {
        let mut task = Task::new("apply");
        task.grants.remember("https://acme.myworkdayjobs.com/apply", "", Irreversible::Attest, "2026-10-27", "apply");
        let (other, elsewhere) = ("https://other.myworkdayjobs.com/x", "https://other.example.com/x");
        assert_eq!(task.allowance_on(other, other, Irreversible::Attest), Allowance::Auto);
        assert_eq!(task.allowance_on(elsewhere, elsewhere, Irreversible::Attest), Allowance::Ask);
        assert_eq!(task.allowance_on(other, other, Irreversible::Pay), Allowance::Ask);
        let task = task.allow(Irreversible::Attest, Allowance::Never);
        assert_eq!(task.allowance_on(other, other, Irreversible::Attest), Allowance::Never);
    }
}
