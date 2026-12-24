//! One run of one task: the task, the profile it acts as, the model's memory, and the run's state.

mod failing;
mod runtime;

pub use failing::Failing;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use crate::action::{Action, Batch};
use crate::change::Signature;
use crate::focus::FocusTarget;
use crate::gate::{FieldHold, ListHold};
use crate::gate::refusal::{Pressed, Refusal};
use crate::fold::Prepared;
use crate::ledger::{Fill, Filled};
use crate::map::{Coverage, Settled};
use crate::memory::Memory;
use crate::observe::{ActionResult, Observation, Viewport};
use crate::ports::Usage;
use crate::profile::Profile;
use crate::review::{Expectation, Reviews};
use crate::run::{Question, Status, StopInfo};
use crate::task::{Allowance, Irreversible, Task};
use crate::todo::FieldState;
use crate::trace::{CheckTrace, ModelCall};

/// A run that waits for the person: to answer a question for a detail of theirs, or, with `hand`, to do on the
/// page what only their own hand can (a check that they are a person, a code sent to them, a sign-in only they can
/// complete: `gate::hold_for_hand`). What the run ends with when nothing comes in time (the stop the model asked
/// for, its message, and what it found so far); for a hand, the page it waits on, its screen when the wait began
/// (`base`, taken at the first look of the wait) and at the look before (`last`), and how often the checker was
/// asked whether the hand is still needed.
#[derive(Clone, Debug, PartialEq)]
pub struct Awaiting {
    /// The question waited for; empty for a hand.
    pub question: String,
    pub stop: StopInfo,
    pub message: String,
    pub answer: Option<String>,
    pub hand: bool,
    pub url: String,
    pub base: Option<Signature>,
    pub last: Option<Signature>,
    pub asked: u32,
    pub asked_at: Option<Instant>,
}

/// The most pages read out of sight a run keeps for looking an answer's lines up in.
const MAX_READ_KEPT: usize = 80;
/// The most tabs whose last map a run keeps for the same.
const MAX_TABS_KEPT: usize = 40;

/// One application of the harness to one task, from the first look to the end.
/// A look kept for the done check of the next: where it was and what it showed.
#[derive(Clone, Debug, Default)]
pub struct LastLook {
    pub url: String,
    /// The map's text in DOM mode; `None` in image mode, where the picture stands for it.
    pub map: Option<String>,
    pub screenshot: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct FailedAttempt {
    pub error: String,
    pub page: String,
    pub tab: Option<u32>,
    pub action: Option<u64>,
}

/// The most characters of a look's map kept for the next look's done check.
const LAST_LOOK_MAP_CHARS: usize = crate::TEXT_CHARS;

#[derive(Debug)]
pub struct Session {
    pub id: String,
    pub task: Task,
    pub profile: Profile,
    pub created: SystemTime,
    /// When the run last did anything, for expiring idle sessions.
    pub touched: Instant,
    /// When the harness got the look being answered, for the trace's timing.
    pub step_started: SystemTime,
    /// The decision model's calls made since the last trace entry, which carries them; and the
    /// last checkpoint as the trace shows it, until an entry carries it.
    pub pending_calls: Vec<ModelCall>,
    /// What the run typed as secret, which none of its files is to hold.
    pub(crate) unsaid: crate::trace::Unsaid,
    /// How many turns of the history were folded since the last trace entry, which carries it;
    /// and how many in all.
    pub folded_now: usize,
    pub folds_total: usize,
    pub last_check: Option<CheckTrace>,
    /// Counts every step asked, the failed ones included; names the trace entries.
    pub seq: u32,
    /// Counts the steps the model took.
    pub step: u32,
    /// The most steps the run may take so far. Going on after the limit adds a whole budget, so
    /// a run the person is still helping is not cut off again at once.
    pub step_limit: u32,
    /// Set once a step ended the run; `stopped_for` is why, in the words of the step, and
    /// `last_status` and `last_stop` how that step ended it.
    pub finished: bool,
    pub stopped_for: String,
    pub last_status: Status,
    pub last_stop: Option<StopInfo>,
    /// What the model said it assumed for the person, each line once, for the report.
    pub assumed: Vec<String>,
    /// The task's milestones as the run goes (`milestones.rs`): empty for a task with none. And the check of the stage the
    /// model last said was done, while it is made on a thread of its own.
    pub milestones: crate::milestones::Milestones,
    pub stage_check: Option<crate::milestones::PendingStage>,
    /// The new plan of the milestones while it is made on a thread of its own (`replan.rs`), and how many were asked for.
    pub replan: Option<crate::replan::PendingReplan>,
    pub replans: u32,
    /// How many "done" answers were sent back because the screen did not confirm them; how many
    /// stops for the person were sent back to finish the page first; how many stops for a human
    /// check were sent back because the screen showed none; and the last stop sent back for the
    /// fields read as empty.
    pub done_passes: u32,
    pub stop_passes: u32,
    pub captcha_passes: u32,
    /// Preserved for older saved sessions. Verification no longer consumes retry steps.
    pub captcha_tries: u32,
    pub field_hold: FieldHold,
    /// Set once a "done" without an answer, without a source, or with a source the page does
    /// not hold was sent back: the second is let through, and the report says what was not held.
    pub answer_asked: bool,
    /// How many times a "done" was sent back for required fields the page shows empty.
    pub required_holds: u32,
    /// What the decision model said of each list the page draws, by its label and the words of
    /// its box: whether the box holds an answer. A box that reads the same is not asked twice.
    pub list_reads: std::collections::HashMap<String, bool>,
    /// Whether a look already told the model which fields of the page are empty.
    pub fields_told: bool,
    pub fields_told_next: bool,
    /// The lines the answer was read from, as the model quoted them and the map held them;
    /// and the quotes the map did not hold.
    pub source: Vec<String>,
    pub source_unconfirmed: Vec<String>,
    /// The pages `read_pages` read out of sight in this run, newest last, kept so an answer's
    /// lines can be looked up in them; and the page the last answer's lines were found on
    /// when it was one of those and not the page in view: the run opens it at its end.
    pub read_pages: Vec<crate::observe::ReadPage>,
    pub source_page: Option<String>,
    /// The last map of each tab the run has looked at, by the tab's number (`Observation::tabs`), kept so
    /// that an answer's lines can be looked up in a tab the run has since left or closed.
    pub tab_maps: BTreeMap<u32, crate::observe::ReadPage>,
    /// The map of each page the run looked at, the newest `evidence::MAX_SEEN_PAGES` of them, kept so that an answer's lines can be
    /// looked up in a page the run has left (`evidence.rs`).
    pub seen_pages: Vec<crate::observe::ReadPage>,
    /// Every page other than the one in view that the last answer's lines were found on, in the order
    /// they were quoted: the tabs the run leaves open at its end (`source_page` is the first of them).
    pub source_pages: Vec<String>,
    /// The nodes of the page in view that the lines held of the last answer's source were found on, in the order they were quoted
    /// (`gate::hold_for_source`): the run scrolls each region into view at its end.
    pub source_nodes: Vec<u32>,
    /// What the end check read of each requirement, the surest it ever was: a requirement confirmed once stays met, since the page that
    /// showed it is not always the one in view when the run ends (`gate::hold_done`).
    pub requirements_best: BTreeMap<String, f64>,
    /// The fewest requirements the end check ever found unmet with something shown against them: only a check that finds fewer is a
    /// run that moves, and gives the "done"s their passes back.
    pub best_unmet: Option<usize>,
    /// How many times a "done" was sent back for requirements not met, in all the run.
    pub done_sendbacks: u32,
    /// The answer of the last "done" that the end check sent back: delivered if the run ends before it is confirmed.
    pub held_answer: Option<String>,
    /// How long each step took, in milliseconds, for the log of where time went (`stalls.jsonl`).
    pub step_ms: Vec<i64>,
    /// Whether the model was told that half, and that little, of the time given for the task is left.
    pub time_told_half: bool,
    pub time_told_last: bool,
    /// Whether the last actions sent only read the page (`read`), which leaves it as it was:
    /// the look after them is not a page that failed to change.
    pub last_plan_read_only: bool,
    pub(crate) research: crate::conduct::checkpoint::Research,
    pub(crate) research_status: std::collections::BTreeMap<String, (bool, bool)>,
    pub(crate) repeat_eval: Option<(u64, u32)>,
    /// Whether the gate sent the model's reply back on this step (a stop, a done, an answer held),
    /// with a pause in place of its plan; and whether the last plan sent was such a pause. The look
    /// after it is the harness's, not a step of the run's: it neither adds to the count of a page
    /// that did not change nor clears it.
    pub sent_back: bool,
    pub last_plan_sent_back: bool,
    /// In hybrid mode, what the model is told to look at closely in the picture that comes with every look, when a
    /// sign asked for it; taken when the look is made.
    pub picture_due: Option<String>,
    /// The error of the first action that failed in the last look, so the same failure twice
    /// in a row (a sign the model is repeating what cannot work) can ask for a picture.
    pub last_error: Option<String>,
    /// What the model said, at the end, a run on this site should know next time.
    pub learned: Vec<String>,
    /// The look before this one: its address and, in DOM mode, its map's text, in image mode
    /// its picture. A "done" whose proof spans two pages (a list sorted and its top item named
    /// there, that item open here) is checked against both.
    pub last_look: Option<LastLook>,
    /// How many checks in a row the checker could not tell: the second asks for a picture.
    pub unsure_checks: u32,
    /// The last click that sent the page or went on, until the page answers it, and the refusal the
    /// page answered with, until it takes the click (`gate::refusal`); how many times a send was held on
    /// this page for the to-do list; and that the page refused an answer, so the next send is held for
    /// one look.
    pub(crate) pressed: Option<Pressed>,
    pub(crate) refusal: Option<Refusal>,
    pub list_hold: ListHold,
    pub send_refused: bool,
    /// What the person wrote since the model last looked, oldest first.
    pub inbox: Vec<String>,
    /// Every question the run asked the person, with the answer when one came; the ones the gate
    /// asked this step, for the step to carry; and the kinds of action it already asked leave for.
    pub questions: Vec<Question>,
    pub asked_now: Vec<Question>,
    pub asked_for: BTreeSet<Irreversible>,
    /// The address of the page each such question was asked on, and the yes answers the runner has
    /// not yet taken to keep for the next run (`grants.rs`): the page's address and the kind.
    pub asked_at: BTreeMap<Irreversible, String>,
    pub granted: Vec<(String, String, Irreversible)>,
    /// The first address of the run that is on a site: a yes given on a page of another site is kept with it
    /// (`grants.rs`, `via`).
    pub home: String,
    /// What the person said to the questions that asked leave to type a vault detail, by key; and
    /// the keys already asked about, so each is asked once.
    pub vault_leave: BTreeMap<String, bool>,
    pub vault_asked: BTreeSet<String>,
    /// The question for a detail of the person's that the run waits for them to answer, with nothing
    /// else left to do (`gate::hold_for_answer`); that the runner said none came in time, so the next
    /// look ends the run; and that a stop for a detail the model did not ask for first was sent back
    /// once, to ask for it.
    pub awaiting: Option<Awaiting>,
    pub wait_over: bool,
    pub asked_before_stop: bool,
    /// The skills whose site the person was asked to sign in to in this run (`run/sign_in.rs`): each is asked once.
    pub sign_in_asked: Vec<&'static str>,
    /// The kind of action the person reserved for themselves that the gate held on this page:
    /// when nothing else is left, the run ends ready for them.
    pub held_reserved: Option<Irreversible>,
    /// What the run has filled in, field by field, and the fills of the plan still waiting to be
    /// reported done (`ledger.rs`).
    pub ledger: Vec<Filled>,
    pub fill_pending: Vec<Fill>,
    /// The files of the chat (`Agent::with_files`).
    pub(crate) files: Option<crate::work::Workspace>,
    /// The ids of the person's saved answers the run read (`recall`), for the ranking by use.
    pub recalled: Vec<String>,
    /// The names of the skills the run read (`skill`): for the report, and for the most it may read (`skill::MAX_READ`).
    pub skills_read: Vec<String>,
    /// The skills whose text the next look puts in front of the model (`read_skill`): the turn of that look keeps them, and a fold
    /// keeps them past it (`kept`).
    pub skills_due: Vec<String>,
    /// The parts of the instruction the run was given with a look (`prompt::Guide`), by name: each is told once.
    pub guides_given: Vec<String>,
    pub(crate) reported_resource_actions: BTreeSet<String>,
    pub(crate) resource_events: Vec<crate::resource::ResourceEvent>,
    pub(crate) pending_tool: Option<crate::tools::PendingTool>,
    pub(crate) tool_running: bool,
    /// What the connected tools returned, a line each (the tool and a clipped result), for the checker of the end of the run: what
    /// a tool returned is evidence of what it did, as a page is (`gate::completion`).
    pub(crate) tool_evidence: Vec<String>,
    /// What the connected tools returned since the last reply, whole as the model was shown it, a line each (the tool and its result). What the
    /// model says it saw at that look is read against it as against the page (`ask::start_audit`): a run that reads a site through its tools
    /// has a page with nothing on it, and what it reports is not on that page.
    pub(crate) tool_fresh: Vec<String>,
    /// What the run's scripts returned (`Kind::Eval`), the newest `evidence::MAX_SEEN_PAGES` of them, each at the origin it ran at: an
    /// answer's lines are looked up in them as in a page (`evidence::sources`), though they are no page the run shows at its end.
    pub(crate) script_answers: Vec<crate::observe::ReadPage>,
    /// What the run's tools returned, each with its tool's title, for the same lookup (`evidence::keep_tool_answer`).
    pub(crate) tool_answers: Vec<(String, String)>,
    /// The tool call last asked for (its id and arguments) and how many times in a row it was asked: the same call answers the same
    /// way, so it is told at the third time and ends the run at the fifth (`tools::request_tool`, `run::look`).
    pub(crate) last_tool_call: String,
    pub(crate) tool_repeats: u32,
    /// The calls the model asked for together that are still to be made, in order (`Agent::step`), and those that wait for the actions
    /// planned beside them (`tools::after_plan`).
    pub(crate) queued_tools: std::collections::VecDeque<crate::tools::ToolChoice>,
    pub(crate) after_plan: std::collections::VecDeque<crate::tools::ToolChoice>,
    /// What the looks since the model was last asked told once (`run::unread`).
    pub(crate) unread: crate::run::Unread,
    /// The tool calls asked for since nothing changed (no tool that writes, no page acted on), with the step of each: the same
    /// call again among them answers as it did, with steps between or not (`tools::request_tool`).
    pub(crate) tool_seen: Vec<(String, u32)>,
    /// The sites a connected tool reaches that the run was told so of when it first went to a page of them, or whose tool failed: it
    /// is told once, and a page it asks for again is gone to (`run::reply`).
    pub(crate) tool_nudged: std::collections::BTreeSet<String>,
    /// What the person said, once and for the whole task, of the calls of the connected tools that change something, by tool ID
    /// (`Agent::offer_tool_grant`): asked and not answered yet, allowed, or not allowed.
    pub(crate) tool_grants: std::collections::BTreeMap<String, crate::tools::ToolGrant>,
    /// How the tools fared: the ones withdrawn after failing, and what a failure is told (`tools::health`).
    pub(crate) tool_health: crate::tools::health::ToolHealth,
    pub(crate) tool_verified_milestone: Option<u32>,
    /// The page the run was last looked at on, for the saved state.
    pub page_url: String,
    pub page_title: String,
    /// What the driving models' providers read back from their caches, and the instruction as the requests of the run begin with it.
    pub(crate) reads: crate::fold::Reads,
    pub(crate) instruction: crate::run::Instruction,
    /// The summary of the turns the next fold takes, being written ahead on a thread of its own.
    pub prepared: Option<Prepared>,
    /// The summary of turns a fold already took as lines, being written behind it (`fold::Behind`).
    pub summary_behind: Option<crate::fold::Behind>,
    /// The model's own notes to itself, carried from step to step and shown with each look.
    pub memo: String,
    /// The model's latest line for the person, shown again while its plan runs on without it.
    pub message: String,
    /// What the models have cost the run so far.
    pub usage: Usage,
    /// Things the model is told on its next look, about what its plan did.
    pub notes: Vec<String>,
    /// The run's history of turns, folded and compacted as it grows.
    pub memory: Memory,
    /// Results of actions sent since the model last looked, which may be several batches.
    pub carried: Vec<ActionResult>,
    /// What the model planned and has not yet been sent, one batch per check; and what of the
    /// plan has been sent, in order, which the reviews are built from.
    pub plan: Vec<Batch>,
    pub sent_actions: Vec<Action>,
    /// Actions the harness held back since the model last looked, with why: they go out with the
    /// next step as dropped, so the trace shows them.
    pub withheld: Vec<String>,
    /// The points the checker has doubted on this page (by position and label): a doubt it has
    /// raised before is not raised again, and does not ask for another survey.
    pub doubted: BTreeSet<String>,
    pub doubted_url: String,
    /// What the screen should show after the batch just sent, until that batch is checked.
    pub verify: String,
    /// The check of the screen after the batch before, made on a thread of its own while the next
    /// batch runs (`verify::defer_check`); taken in at the next look.
    pub pending_check: Option<crate::verify::PendingCheck>,
    /// The check of what the model said it saw on its last look against the text of that page, made on a thread of its own while the plan
    /// runs (`ask::start_audit`); taken in at the next look.
    pub pending_audit: Option<crate::ask::PendingAudit>,
    /// The text of the page the last audit read, whole.
    pub audited_map: Option<String>,
    /// An audit that came in after the model had answered the look after it found something wrong.
    pub audit_doubt: bool,
    /// A plan was just made on this look and has not been sent: its numbers are exact on the map it
    /// runs on (`anchor::bind_exact`).
    pub plan_fresh: bool,
    /// The last reason a plan was cut short by a control that could not be found, and how many plans in a
    /// row it has cut: the same refusal again and again is told to the model for what it is.
    pub unbound_why: String,
    pub unbound_times: u32,
    /// The error the site reported on the last look, when it was one no field owns, so that it is told once.
    pub site_error_seen: Option<String>,
    /// The actions of the model's latest plan by id, to match a result to its action.
    pub by_id: HashMap<String, Action>,
    /// How many actions the model's latest plan held, how many of them went out, and in how
    /// many batches.
    pub planned: usize,
    pub sent: usize,
    pub parts: usize,
    /// Waits in a row for a loading page, with no model call.
    pub load_waits: u32,
    /// Looks in a row that showed a page with nothing on it but its frame, and were waited out
    /// with no model call; and whether the waits ran out with the page still as it was, which
    /// the next look the model gets says.
    pub hollow_waits: u32,
    pub hollow_told: bool,
    /// How many looks in a row a DOM-mode page had no map after it was waited for: a page of that kind is told to the model, and ends the run
    /// only when the looks go on (`run::model_step`).
    pub unmapped_looks: u32,
    /// The address the browser said drew nothing and the decision model saw something on, in what the browser's word does not cover
    /// (a frame of another site): it is not asked again at each look of that page.
    pub seen_drawn: Option<String>,
    /// The address last loaded again because it drew nothing: a page is loaded again once.
    pub loaded_again: Option<String>,
    /// The tab and address the decision model last found loaded: a look of it after a step that did nothing to it is not asked again.
    pub loaded_look: Option<(Option<u32>, String)>,
    /// Whether the model was told, at its first "done", of the picks that never took.
    pub unresolved_told: bool,
    /// Whether the draft of a document the run pasted was read against the request before it was written (`gate::hold_draft`): once a run.
    pub draft_checked: bool,
    /// Whether an "unavailable" stop was sent back, to do first what the site does offer
    /// (`gate::hold_stop`): once a run.
    pub unavailable_told: u32,
    /// What the run has done to each control, to tell a run going round in circles (`progress.rs`).
    pub progress: crate::progress::Progress,
    /// The map of the last look, for finding again what a plan names on a page that was
    /// redrawn since.
    pub page: Option<crate::page::PageMap>,
    /// Whether the next step is planned by the stronger model (`Agent::with_escalation`): a control the
    /// run keeps changing was just told to the driving model, or the gate sent back a stop or a "done";
    /// and whether the step being answered was given to it (it may have failed, and the driving model
    /// answered for it).
    pub escalate_next: bool,
    pub by_stronger: bool,
    /// The screen a stop was last sent back on (`gate::hold_stop`): the same stop again on it, with
    /// nothing done since, is a run that is not moving.
    pub stop_back_at: Option<Signature>,
    /// What the last check of a "done" found of each requirement of the request, with how sure the
    /// checker was that it is met, and the step it was read at (`gate::hold_done`): shown with every
    /// look after it (`gate::requirements_text`).
    pub requirements_check: Vec<(String, f64)>,
    pub requirements_step: u32,
    /// Of those not confirmed, the ones something shown spoke against at that check: the work a "done" was sent back for.
    pub requirements_gaps: Vec<String>,
    /// For each of those, what was shown against it, in words (`gate::hold_done`).
    pub requirements_why: BTreeMap<String, String>,
    /// What a "done" that stands leaves not confirmed, of the requirements; and whether nobody could read it against them, so
    /// that it is the model's word alone (`gate::hold_done`). Told with the run's end (`Report`).
    pub not_confirmed: Vec<String>,
    pub done_unchecked: bool,
    /// What the run learned of how to work a kind of control (`recipes.rs`); the kinds of control a
    /// pick needed Enter on that the browser did not press it in; and whether the model has pressed
    /// Enter since.
    pub recipes_learned: Vec<crate::recipes::Recipe>,
    /// Where the plan being carried out came from (`plans.rs`); the plans that carried a page on, or did not
    /// hold, in this run, for the runner to keep; and the pages whose kept plan did not hold in this run, which
    /// are not made again from it.
    pub plan_origin: Option<crate::plans::PlanOrigin>,
    /// The plans that were sent whole on this page since it last changed (a page is often planned in two or
    /// three looks), and whether the last of them ended with the click that goes on: when the page then changes
    /// to one that went right, they carried it on, and are kept.
    pub plan_chain: Vec<crate::plans::PlanOrigin>,
    pub chain_closed: bool,
    pub plans_learned: Vec<crate::plans::Plan>,
    pub replay_blocked: BTreeSet<String>,
    pub wants_enter: BTreeSet<String>,
    pub enter_pressed: bool,
    /// Set when a batch was cut before a click that names its control by the model's words, since
    /// the map has no such control yet: the rest of the plan goes on at the next look, with no
    /// check in between, for the click before it was to bring the control.
    pub continuation: bool,
    /// Set when that rest of the plan goes on because the browser proves what the batch before it did
    /// (`Kind::proves_itself`) and not because a click waits for its control: it goes on only if every action that
    /// needs a proof brought one (`resume_unchecked`).
    pub proof_needed: bool,
    /// Whether a part of the plan went on with no check in between (a batch the page changed under, or
    /// one cut before a click that waits for a control): "a checker confirmed each part" is then not
    /// said of it.
    pub resumed_unchecked: bool,
    /// The controls the map could read nothing from that the model was already shown a picture
    /// of, by identity: the model is told to look at one when it comes into view, and after the run acts on one.
    pub unreadable_seen: BTreeSet<String>,
    /// How the checks of the screen and the driving model have been failing: the checks rest for it, and the driving model does
    /// while another stands in for it (`Agent::with_stand_in`).
    pub checker: Failing,
    pub driver: Failing,
    /// The window as the last look saw it, to check the pictures sent mid-batch against.
    pub viewport: Viewport,
    /// Counts the plans the model has made, and what the current one fills in, by zone, for the
    /// reviews of its zones; the page it was made on, and where the page was scrolled then.
    pub plan_gen: u32,
    pub expect: BTreeMap<u32, Vec<Expectation>>,
    pub expect_url: String,
    pub plan_scroll_y: f64,
    /// The fields whose fill did not verify since the model last looked, for the survey that
    /// follows to show whole.
    pub retry: Vec<FocusTarget>,
    /// The reviews running beside the plan, shared with the threads that run them; by zone,
    /// whether the photo of each zone of the plan being carried out showed every field as
    /// planned; and what the reviews taken in since the last look found wrong, for its note.
    pub reviews: Arc<Reviews>,
    pub reviewed: BTreeMap<u32, bool>,
    pub review_wrong: Vec<String>,
    /// The labels of the fields the reviews found filled as planned on `confirmed_url`, for the
    /// stretches settled row by row.
    pub confirmed: Vec<String>,
    pub confirmed_url: String,
    /// Asks for the next look to be a survey: something was found that the model must see the
    /// whole page again to put right.
    pub survey_again: bool,
    /// The form's to-do list as the model read it on the page's last survey, kept up to date by
    /// the reviews; the page it is of, and whether the browser has not been sent it since it
    /// changed.
    pub fields: Vec<FieldState>,
    pub fields_url: String,
    pub fields_changed: bool,
    /// Counts the changes to the list, so a wait for a newer list (`Agent::wait_fields`) knows one.
    pub fields_version: u32,
    /// The parts of the page the model will not come back to, and what the run has looked at on
    /// the page it is on.
    pub settled: Settled,
    pub cover: Coverage,
    /// The previous screenshot's signature, for telling whether the page changed.
    pub last_signature: Option<Signature>,
    pub(super) last_tab: Option<u32>,
    /// The signatures of the last few screens the model planned from, newest last, and how many times a look went
    /// back to the screen of two looks before (a list opened and closed, a box ticked and cleared), which the model
    /// cannot see from inside the loop; whether it was told.
    pub recent_signatures: Vec<Signature>,
    pub returns: u32,
    pub returns_told: bool,
    /// Steps in a row where the screen did not change.
    pub stale: u32,
    /// Model steps in a row whose every action failed the same way, and that failure. A plan
    /// refused whole, step after step, is a loop the model cannot see out of.
    pub failed_streak: u32,
    pub(super) last_failure: Option<FailedAttempt>,
    /// Model answers in a row that kept the run working with nothing to do: the harness only waited after each, and says so.
    pub idle_replies: u32,
}
