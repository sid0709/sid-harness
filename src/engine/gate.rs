//! The one place between the model's reply and the browser where the harness may stop, change,
//! or question the plan. It may change the reply's status and message, take actions out of the
//! plan, and say why in `dropped`. The rules, in the order they run:
//!
//! - "Done" is read against the request, not taken on the model's word. A model can say done
//!   without that being so: a recorded run stopped with the form still open and nothing
//!   submitted, because it had decided the task did not apply. The sheet takes the request apart
//!   into its requirements (`Task::requirements`), and the decision model reads each of them
//!   against the end of the run: the page as the browser shows it (with the look before, when the
//!   run came from another page), and the answer with the lines it was read from. A "done" that
//!   leaves one unmet is sent back naming it, so the model fixes that one and keeps what already
//!   meets the others, and what the check found is shown with every look after it, so the work
//!   left does not hang on the model's notes. The passes begin again whenever a check finds fewer
//!   unmet than the one before; once they are used up with none fewer the "done" stands, and the
//!   run's report names what the check could not confirm, so the person reads it under the answer.
//! - The person is asked last. A model that stops for them (a CAPTCHA, a code, a document) has
//!   often done so with fillable fields still empty: the optional ones the person's details
//!   answer, a part of the page it never scrolled to, or the rest of the step it stopped on. So a
//!   stop is not accepted at once: a reason the task's own policy does not allow is sent back (in
//!   auto mode, where the person takes no part, for as long as the run moves, with the step after
//!   it planned by the stronger model);
//!   when the model read fields as empty on its last survey, the decision model is asked which of
//!   them only the person can fill, and the stop is sent back with the rest named, as many times
//!   as a pass fills some of them; a stop for a human check the screen does not show is sent back
//!   once, to press the button that sends the page first; otherwise the first stop of a run is
//!   sent back once, to go through the whole page, and later ones while parts of it are unseen.
//! - An action that cannot be taken back goes out only as the person allows. The model names
//!   what each click commits (`Action::commit`), and where the person is to be asked the decision
//!   model reads the clicks it named nothing of (`effect.rs`); the task's allowances say, per kind, whether
//!   the run may do it on its own, must ask first, or never may. A click to ask about is held
//!   with what follows it, a question goes to the person, and the rest of the plan goes on; the
//!   answer sets the allowance and tells the model. A click the person reserved for themselves
//!   is held, and when nothing else is left the run ends ready for them.
//! - The fixed rules, whatever the person allows. A click that sends the page or goes on is
//!   held when part of the plan could not be carried out: a recorded run pressed Submit with a
//!   required field it had not filled, which turned every unanswered question red. It is held
//!   while the to-do list still has a required field empty on the page, even one the same plan
//!   fills, a few times per page: the click goes out on a later look, once a survey shows the
//!   list clear. And when the page refused the click that sent it for an answer, the next such
//!   click is held for one look, so what the page asked for is set first.
//! - What became of a click that sends the page or goes on is read from the page's own words, once
//!   it has settled (`refusal.rs`): a refusal is quoted to the model with whether it is about an
//!   answer, a cause the page does not state is told as a guess, and a stop for a refusal that no
//!   answer can put right stands, with the page's sentence in it.

mod commit;
mod completion;
mod draft;
mod effect;
mod form;
pub(crate) mod refusal;
mod stop;

use commit::{hold_commits_lost, hold_for_list, hold_refused_send, or_none, quoted};
use completion::{ANSWER_PASS_MESSAGE, hold_unresolved};
pub use draft::DRAFT_PASS_MESSAGE;
use form::{REQUIRED_PASS_MESSAGE, hold_for_required, hold_upload, hold_vault};
pub(crate) use form::FILE_KEY;
pub use form::MAX_REQUIRED_HOLDS;
pub(crate) use completion::requirements_text;
pub(crate) use commit::page_state;

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use crate::action::{Action, Commit, Kind};
use crate::model::Reply;
use crate::observe::{Observation, without_fragment};
use crate::ports::{Decision, Part, Question};
use crate::prompt;
use crate::run::{Agent, Question as Asked, Status, StopInfo};
use crate::session::{Awaiting, Session};
use crate::task::{Allowance, Autonomy, StopReason};
use crate::vault::Policy;
use crate::trace::ModelCall;

/// What the person sees while the harness makes the model look again.
pub const DONE_PASS_MESSAGE: &str = "A part of the request is not met on the page yet; looking again.";
/// What the person sees while the harness finishes before asking them.
pub const STOP_PASS_MESSAGE: &str = "Finishing everything else on the page before asking you.";
/// What the person sees while the model is told of the picks that never took.
pub const UNRESOLVED_PASS_MESSAGE: &str = "Some choices did not take; going back to them.";
/// How long the model waits before it looks again, as the page may still be moving.
pub const PASS_WAIT_MS: u64 = 300;
/// The start of the key of the question whether a requirement of the request is met: `r1`, `r2`, ...
const ASK_REQUIREMENT_PREFIX: &str = "r";
/// The start of the key of the question whether what is shown speaks against a requirement the check could not confirm: `g1`, ...
const ASK_GAP_PREFIX: &str = "g";
/// How sure the checker must be that what is shown speaks against a requirement for a "done" to be sent back for it.
const GAP_AT: f64 = 0.5;
/// The key of the question whether the screen shows a check the person must pass.
const ASK_HUMAN_CHECK: &str = "human_check";
/// The start of the key of the question about a numbered empty field: `f1`, `f2`, ...
const ASK_PERSON_FIELD_PREFIX: &str = "f";
/// How many times on one page the click that sends it or goes on is held for fields the to-do
/// list still has empty: a field the model cannot fill does not keep the page from being sent
/// for ever.
pub const MAX_LIST_HOLDS: u32 = 3;

/// How many times the click that sends the page was held on one page for the to-do list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListHold {
    pub url: String,
    pub count: u32,
}

/// A stop sent back for the fields the model read as empty: the page it was on and the fields
/// that were left to fill, so a pass that filled none of them is not sent back again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldHold {
    pub url: String,
    pub left: Vec<String>,
}

/// Told with a stop sent back for a reason the task does not allow: an undoable step is the run's own to take.
const UNDOABLE_IS_YOURS: &str = " A step that can be undone (adding an item to a cart, opening a menu, a filter, a sort, a saved draft) is yours to take when the task needs it: only the kinds under \"Actions that cannot be taken back\" wait for the person.";

/// Told with a stop sent back in auto mode, where the person takes no part: the run ends when the request is met, when
/// only the person can go on, or when its steps or its time run out, and what is left until then is the run's to do. It
/// replaces a count of two passes, whose second said it was the last and to put what the pages showed in the answer: a
/// recorded run read that as the end, stopped at step 11 of 150 with a fifth of its time spent, and named as the person's
/// to do the next step it could have taken itself.
const AUTO_RUN_ENDS: &str = " The run ends only when what the request asks for is met, when something only the person can do stands in the way (the reasons the rules list), or when its steps or its time run out: until then, what is left is yours to do.";

/// Told with the last time a stop is sent back in ask mode: the stop stands if it comes again, and what it carries is all the person gets.
const LAST_PASS: &str = " This is the last time you are sent back: if you stop again, the run ends. Put what the pages did show in \"answer\" and name what you could not do, so that the person has something to read.";

/// Told with a stop sent back while the page has not changed after the run's last actions: the same actions would
/// meet the same page, so the note names other ways a person would reach the same end.
const ANOTHER_WAY: &str = " The page has not changed since your last actions, so do not do them again: reach the same end another way, as a person would. Give the control the keyboard and press Enter or Space; open the address a link goes to; use another control that does the same, or another page of the site that leads there.";

/// Told with every stop sent back: what the run may decide is a choice, never a fact it was asked to find.
const FACT_FROM_PAGE: &str = " A fact the task asks you to find is read from a page, never decided.";

/// The most headings of the page told to the checker as shown at an earlier look (`hold_done`).
const MAX_SHOWN_HEADINGS: usize = 12;
/// The most characters of the model's own message, and of its answer, told to the checker (`account_text`).
const MAX_ACCOUNT_CHARS: usize = 400;
const MAX_ANSWER_CHARS: usize = crate::TEXT_CHARS;

/// What the person and the model are told when a check of an observation came in after the model had gone on from it.
const AUDIT_PASS_MESSAGE: &str = "Checking what was read once more.";
const AUDIT_CAME_LATE: &str = "Your last answer was not carried out: the check above, of the observation before it, came in only then. Put right what rests on it, or give the same answer again when nothing does.";

/// Sends the model's reply back with a note: its plan becomes a pause, and the model looks again. That look is the
/// harness's, not a step of the run's (`Session::sent_back`): it does not count toward a page that stopped changing.
fn send_back(s: &mut Session, reply: &mut Reply, planned: &mut Vec<Action>, number: u32, message: &str, note: String) {
    reply.status = Status::Working;
    reply.message = message.to_string();
    *planned = vec![Action::new(format!("s{number}a1"), Kind::Wait { ms: PASS_WAIT_MS })];
    s.notes.push(note);
    s.sent_back = true;
}

/// The stops that the person's own hand settles on the page, for which a run with someone there waits on the page
/// instead of ending (`hold_for_hand`): a check that they are a person, a code or a link sent to them, a sign-in only
/// they can complete. A run that ended on one was a run the person had to start again, told what had been done, once
/// they had passed the check in the tab.
const HAND_REASONS: [StopReason; 4] = [StopReason::Captcha, StopReason::VerificationCode, StopReason::VerificationLink, StopReason::Credentials];
/// The key of the question whether the page still waits for the person's hand; how sure the checker must be that it
/// does for the wait to go on; how often it may be asked, and how many times in one wait: a page that animates
/// (a spinner, a carousel) changes at every look, and must not cost a call every few seconds for a quarter of an hour.
/// The most times a "done" is sent back for requirements not met, in all a run, whatever the run does between: the run then ends
/// with the best-supported answer and the requirements named that were not confirmed.
const MAX_DONE_SENDBACKS: u32 = 3;
/// How many times a stop for "unavailable" is sent back, while the decision model reads the screen as one that still offers
/// something to try.
const MAX_UNAVAILABLE_PASSES: u32 = 3;
const ASK_HAND: &str = "hand";
pub(crate) const HAND_STILL_AT: f64 = 0.5;
pub(crate) const HAND_ASK_EVERY: Duration = Duration::from_secs(8);
pub(crate) const HAND_ASKS_MAX: u32 = 20;

/// What the person sees, and what the model is told, when it stops for a detail it did not ask for first (`hold_for_answer`).
const ASK_FIRST_MESSAGE: &str = "Asking you for the detail the page needs.";
const ASK_FIRST_NOTE: &str = "You stopped for a detail only the person can give without asking them for it. Ask now, with \"question\": one short, friendly sentence in \"text\"; in \"about\", the detail in a few words, as their details would name it; in \"options\", the answers the page offers when it offers a list; \"private\" true for an identity, government, account or licence number. The run waits for their answer and goes on with it, and the answer is kept with their details for later runs. Do everything else on the page in this same answer.";

/// Whether a click goes on from the page it is on: to the next step, or by sending, paying, posting or making an
/// account. A tick that agrees or certifies stays on the page, and so does a deletion of a part of it.
fn leaves_page(commit: Commit) -> bool {
    matches!(commit, Commit::Next | Commit::Send | Commit::Pay | Commit::Post | Commit::CreateAccount)
}

/// The run waits for the person's answer to `question` (`gate::hold_for_answer`): no action goes out, the look after
/// it is the harness's (it does not count toward a page that stopped changing), and what the run ends with when no
/// answer comes is kept: the model's stop for the missing detail, or one in the run's words when it was a click that
/// was held.
fn wait_for_answer(s: &mut Session, reply: &mut Reply, planned: &mut Vec<Action>, question: Asked) {
    let stopped = reply.status == Status::NeedPerson;
    let stop = reply.stop.clone().filter(|stop| stop.reason == StopReason::MissingDetail).unwrap_or_else(|| StopInfo {
        reason: StopReason::MissingDetail,
        problem: format!("The page needs your {}, which your details do not have.", question.about),
        action: "Answer the question in the chat, or fill it in on the page yourself.".to_string(),
    });
    s.awaiting = Some(Awaiting {
        question: question.id.clone(),
        message: if stopped && !reply.message.trim().is_empty() { reply.message.trim().to_string() } else { format!("Waiting for your {}.", question.about) },
        answer: if stopped { reply.answer.clone() } else { None },
        stop,
        hand: false,
        url: String::new(),
        base: None,
        last: None,
        asked: 0,
        asked_at: None,
    });
    s.wait_over = false;
    reply.status = Status::Working;
    reply.message = format!("Waiting for your answer: {}", question.text);
    reply.stop = None;
    planned.clear();
    s.sent_back = true;
}

impl Agent {
    /// Applies the rules to the model's reply before its plan goes out. `number` names the step,
    /// for an action the gate puts in.
    pub(crate) fn gate(&self, s: &mut Session, obs: &Observation, reply: &mut Reply, planned: &mut Vec<Action>, dropped: &mut Vec<String>, number: u32, lost: usize) {
        if reply.status == Status::Done {
            s.audit_doubt |= self.settle_audit(s, true);
        }
        let commits = reply.status == Status::Working && planned.iter().any(|action| action.commit.irreversible().is_some());
        if std::mem::take(&mut s.audit_doubt) && (reply.status == Status::Done || commits) {
            self.log_event(s, "sent_back", serde_json::json!({"kind": "audit"}));
            send_back(s, reply, planned, number, AUDIT_PASS_MESSAGE, AUDIT_CAME_LATE.to_string());
        }
        if reply.status == Status::Working {
            self.read_effects(s, obs, planned);
            hold_vault(s, &obs.url, planned, dropped);
            hold_upload(s, planned, dropped);
            hold_commits_lost(s, planned, dropped, lost);
            hold_for_list(s, obs, planned, dropped);
        }
        let held = if reply.status == Status::Working { self.hold_irreversible(s, &obs.url, planned, dropped) } else { None };
        if reply.status == Status::Working {
            hold_refused_send(s, planned, dropped);
        }
        if reply.status == Status::Working
            && let Some(note) = self.hold_draft(s, planned)
        {
            self.log_event(s, "sent_back", serde_json::json!({"kind": "draft", "note": crate::ask::clip(&note, 300)}));
            send_back(s, reply, planned, number, DRAFT_PASS_MESSAGE, note);
        }
        // A request to supply one of the already disclosed blank cells is
        // a partial delivery candidate. Run every ordinary completion check.
        if s.task.autonomy == Autonomy::Auto && planned.is_empty() && s.held_reserved.is_none()
            && matches!(reply.status, Status::Stuck | Status::NeedPerson)
            && let Some(stop) = &reply.stop
            && stop.reason == StopReason::PageProblem && s.research.names_gap(&stop.problem, &stop.action)
            && let Some(summary) = s.research.summary(crate::conduct::checkpoint::korean(&s.task))
        {
            reply.status = Status::Done;
            reply.message = summary.lines().next().unwrap_or_default().into();
            reply.answer = Some(summary);
            reply.stop = None;
            reply.question = None;
            self.log_event(s,"research_partial",serde_json::json!({"from":"page_problem"}));
        }
        // The click the person reserved for themselves was all that was left: the run ends
        // ready for them, and no confirmation of "done" is asked of the screen.
        if let Some(kind) = s.held_reserved
            && (reply.status == Status::Done || (held == Some(Allowance::Never) && planned.is_empty()))
        {
            reply.status = Status::NeedPerson;
            reply.message = format!("Ready: everything else is done, and the click to {} was left for you.", kind.verb());
            reply.stop = Some(StopInfo {
                reason: StopReason::Reserved,
                problem: format!("Under your settings the run does not {} on its own.", kind.verb()),
                action: "Do that on the page yourself.".to_string(),
            });
            planned.clear();
        }
        if let Some(note) = hold_for_required(s, obs, reply) {
            self.log_event(s, "sent_back", serde_json::json!({"kind": "required", "note": crate::ask::clip(&note, 300)}));
            send_back(s, reply, planned, number, REQUIRED_PASS_MESSAGE, note);
        }
        if let Some(note) = hold_unresolved(s, reply) {
            self.log_event(s, "sent_back", serde_json::json!({"kind": "unresolved", "note": crate::ask::clip(&note, 300)}));
            send_back(s, reply, planned, number, UNRESOLVED_PASS_MESSAGE, note);
        }
        // The answer's lines are looked up first, with no model: the check of the requirements reads them.
        if let Some(note) = self.hold_for_source(s, obs, reply) {
            self.log_event(s, "sent_back", serde_json::json!({"kind": "source", "note": crate::ask::clip(&note, 300)}));
            send_back(s, reply, planned, number, ANSWER_PASS_MESSAGE, note);
        }
        if reply.status == Status::Done && s.research.has_gaps()
            && let Some(summary) = s.research.summary(crate::conduct::checkpoint::korean(&s.task))
        {
            let answer = reply.answer.get_or_insert_with(String::new);
            if !answer.contains(&summary) {
                if !answer.is_empty() {answer.push_str("\n\n");}
                answer.push_str(&summary);
            }
        }
        if let Some(note) = self.hold_done(s, obs, reply) {
            self.log_event(s, "sent_back", serde_json::json!({"kind": "done", "note": crate::ask::clip(&note, 300)}));
            send_back(s, reply, planned, number, DONE_PASS_MESSAGE, note);
        }
        if let Some(note) = self.hold_stop(s, obs, reply) {
            self.log_event(s, "sent_back", serde_json::json!({"kind": "stop", "note": crate::ask::clip(&note, 300)}));
            send_back(s, reply, planned, number, STOP_PASS_MESSAGE, note);
        }
        s.quote_refusal(obs, reply);
        self.hold_for_hand(s, obs, reply);
        self.hold_for_answer(s, obs, reply, planned, dropped, number);
    }

    /// Makes a run with someone there (`Config::answer_waits`) wait on the page for the person's own hand instead of
    /// ending, when the stop that stands (`hold_stop` has had its say) is one their hand settles there
    /// (`HAND_REASONS`): they do it in the tab, and the run goes on from what the page then shows, in the same session,
    /// with its notes, its stages and its tabs. Nothing goes out but the scrolls that bring what they must act on into
    /// view (`run.rs`); the runner looks again quietly until the page moves on (`Agent::waiting_unchanged`), a message
    /// comes, or the wait is over and the run ends with the stop the model asked for (`Agent::stop_waiting`).
    fn hold_for_hand(&self, s: &mut Session, obs: &Observation, reply: &mut Reply) {
        if !self.config.answer_waits || reply.status != Status::NeedPerson {
            return;
        }
        let Some(stop) = reply.stop.clone().filter(|stop| HAND_REASONS.contains(&stop.reason)) else { return };
        let message = if reply.message.trim().is_empty() { stop.problem.trim().to_string() } else { reply.message.trim().to_string() };
        reply.status = Status::Working;
        reply.message = format!("Waiting for you: {}", stop.action.trim());
        reply.stop = None;
        s.awaiting = Some(Awaiting {
            question: String::new(),
            message,
            answer: reply.answer.clone(),
            stop,
            hand: true,
            url: without_fragment(&obs.url).to_string(),
            base: None,
            last: None,
            asked: 0,
            asked_at: None,
        });
        s.wait_over = false;
        s.sent_back = true;
    }

    /// Asks the decision model whether the page still waits for the person's own hand, for the reason the run handed
    /// it to them (`hold_for_hand`), and how sure it is; nothing when it could not answer.
    pub(crate) fn still_needed(&self, s: &mut Session, obs: &Observation, stop: &StopInfo) -> Option<f64> {
        if !self.checks_on(s) {
            return None;
        }
        let decider = self.decider_for(s)?;
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_HAND.to_string(),
            Question::yes_no(format!(
                "A helper handed this page to the person because: {} Does the page still show that, waiting for their own hand (the same check, code box or sign-in, not yet passed)? Answer no when it has moved on: the check is passed, the code went in, the person is signed in, or another page or step shows.",
                stop.problem.trim()
            )),
        );
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state: page_state(obs, s.task.dom_mode(), s.task.hybrid()), questions, rule: "hand" });
        s.pending_calls.push(ModelCall::decision("the page still waits for the person's hand", answered.as_ref(), started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        verdicts.yes(ASK_HAND)
    }

    /// Makes the run wait for the person's answer to a question for a detail of theirs (`Question::about`),
    /// when someone is there to give it (`Config::answer_waits`), instead of ending for it or leaving the
    /// page without it:
    ///
    /// - a stop for a missing detail that stands (nothing else is left: `hold_stop` has had its say) waits
    ///   for the answer to the detail asked last; one with no such question open is sent back once, to ask
    ///   for it first, so that the person is asked something they can answer and the answer is kept;
    /// - a click that would leave the page the question was asked on (one that goes on, sends, pays, posts
    ///   or makes an account) is held with what follows it; with nothing else left to do, the run waits.
    ///
    /// The model asked and went on with the rest of the page meanwhile, as its rules say: only what cannot
    /// be done without the answer waits for it. A recorded run (`20261029-125153`) ended stuck at a
    /// required box, and the person wanted to be asked, in auto mode too, rather than a run that ends.
    ///
    /// Not in auto mode since 2026-11-06 (ACN-44): the person takes no part there and is not asked, the model is told so, and a
    /// question it writes anyway is dropped (`run.rs`); a stop for a detail that stands ends the run as the model's own.
    fn hold_for_answer(&self, s: &mut Session, obs: &Observation, reply: &mut Reply, planned: &mut Vec<Action>, dropped: &mut Vec<String>, number: u32) {
        if !self.config.answer_waits || s.task.autonomy == Autonomy::Auto {
            return;
        }
        let page = without_fragment(&obs.url).to_string();
        match reply.status {
            Status::NeedPerson if reply.stop.as_ref().is_some_and(|stop| stop.reason == StopReason::MissingDetail) => {
                match s.questions.iter().rev().find(|q| q.waits()).cloned() {
                    Some(question) => wait_for_answer(s, reply, planned, question),
                    None if !s.asked_before_stop => {
                        s.asked_before_stop = true;
                        send_back(s, reply, planned, number, ASK_FIRST_MESSAGE, ASK_FIRST_NOTE.to_string());
                    }
                    None => {}
                }
            }
            // A reply the gate sent back above is a pause for the model to look again, not a plan to hold.
            Status::Working if !s.sent_back => {
                let Some(question) = s.questions.iter().rev().find(|q| q.waits() && q.page == page).cloned() else { return };
                let Some(at) = planned.iter().position(|a| leaves_page(a.commit)) else { return };
                let held = planned.split_off(at);
                let label = held[0].label.trim();
                let what = if label.is_empty() { "the click that leaves this page".to_string() } else { format!("{label:?}") };
                dropped.push(format!("{what} was held back ({} with it): the person is asked for their {:?} first", prompt::count(held.len() - 1, "later action"), question.about));
                if planned.is_empty() {
                    wait_for_answer(s, reply, planned, question);
                } else {
                    s.notes.push(format!(
                        "The harness did not press {what}: the person is asked for their {:?} ({:?}), and the page waits for their answer. Do everything else on it meanwhile; the answer comes to you as a message.",
                        question.about, question.text
                    ));
                }
            }
            _ => {}
        }
    }

    /// Holds the first click that commits something beyond the page, and what follows it, when
    /// the person's settings say to ask first or never: the rest of the plan goes out, and the
    /// model is told. Of a fill each box that agrees to something is held by itself, and the rest of
    /// it goes on. Says which allowance held them, asking before never: what is asked about is not
    /// the end of the run.
    fn hold_irreversible(&self, s: &mut Session, url: &str, planned: &mut Vec<Action>, dropped: &mut Vec<String>) -> Option<Allowance> {
        let mut held = None;
        while let Some(allowance) = self.hold_one(s, url, planned, dropped) {
            held = if held == Some(Allowance::Ask) { held } else { Some(allowance) };
        }
        held
    }

    /// Holds one such click, if the plan has one left. A kind the run would ask about goes out when the
    /// person said yes to it on this site before (`grants.rs`); where it is asked, the page's
    /// address is kept with the question, so that a yes can be kept for the site.
    fn hold_one(&self, s: &mut Session, url: &str, planned: &mut Vec<Action>, dropped: &mut Vec<String>) -> Option<Allowance> {
        let at = planned.iter().position(|a| a.commit.irreversible().is_some_and(|kind| s.task.allowance_on(url, &s.home, kind) != Allowance::Auto))?;
        let kind = planned[at].commit.irreversible()?;
        let allowance = s.task.allowance_on(url, &s.home, kind);
        let held = crate::act::fill::hold_back(planned, at);
        let label = held[0].label.trim();
        let what = if label.is_empty() { format!("the click that would {}", kind.verb()) } else { format!("{label:?}") };
        let with = prompt::count(held.len() - 1, "later action");
        match allowance {
            Allowance::Ask => {
                dropped.push(format!("{what} was held back ({with} with it): the person is asked first whether the run may {}", kind.verb()));
                if s.asked_for.insert(kind) {
                    s.asked_at.insert(kind, url.to_string());
                    let question = Asked {
                        id: format!("q{}", s.questions.len() + 1),
                        text: format!("May the run {} on your behalf ({what})? Answer yes or no.", kind.verb()),
                        allows: Some(kind),
                        ..Default::default()
                    };
                    s.questions.push(question.clone());
                    s.asked_now.push(question);
                }
                s.notes.push(format!(
                    "The harness did not press {what}: the person is asked first whether you may {}. Go on with everything else meanwhile; when the page is complete and the person has allowed it (you will be told), plan that click again on its own.",
                    kind.verb()
                ));
            }
            _ => {
                dropped.push(format!("{what} was held back ({with} with it): the person does this themselves"));
                s.notes.push(format!(
                    "The harness did not press {what}: the person will {} themselves, so never press it. Do everything else; when nothing is left, report done, and the run ends as ready for them.",
                    kind.verb()
                ));
                s.held_reserved = Some(kind);
            }
        }
        Some(allowance)
    }

}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod draft_tests;
#[cfg(test)]
mod completion_tests;
