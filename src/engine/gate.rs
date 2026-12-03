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
//!   unmet than the one before; once they are used up with none fewer the "done" stands, and its
//!   message names what the check could not confirm, so the person reads it beside the answer.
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
//!   what each click commits (`Action::commit`); the task's allowances say, per kind, whether
//!   the run may do it on its own, must ask first, or never may. A click to ask about is held
//!   with what follows it, a question goes to the person, and the rest of the plan goes on; the
//!   answer sets the allowance and tells the model. A click the person reserved for themselves
//!   is held, and when nothing else is left the run ends ready for them.
//! - The fixed rules, whatever the person allows. A click that sends the page or goes on is
//!   held when part of the plan could not be carried out: a recorded run pressed Submit with a
//!   required field it had not filled, which turned every unanswered question red. It is held
//!   while the to-do list still has a required field empty on the page, even one the same plan
//!   fills, a few times per page: the click goes out on a later look, once a survey shows the
//!   list clear. And when the page refused the click that sent it (the form is still there, with
//!   messages that answers are missing or wrong), the next such click is held for one look, so
//!   what the page asked for is set first.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use crate::action::{Action, Commit, Kind};
use crate::model::Reply;
use crate::observe::{Observation, without_fragment};
use crate::ports::{Decision, Part, Question};
use crate::prompt;
use crate::run::{Agent, Question as Asked, Status, StopInfo};
use crate::session::{Awaiting, Session};
use crate::task::{Allowance, Autonomy, StopReason, Task};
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
/// The key of the question whether the screen shows a check the person must pass.
const ASK_HUMAN_CHECK: &str = "human_check";
/// The start of the key of the question about a numbered empty field: `f1`, `f2`, ...
const ASK_PERSON_FIELD_PREFIX: &str = "f";
/// The key of the question whether the page refused the click that sent it.
const ASK_SEND_REFUSED: &str = "send_refused";
/// How many times on one page the click that sends it or goes on is held for fields the to-do
/// list still has empty: a field the model cannot fill does not keep the page from being sent
/// for ever.
pub const MAX_LIST_HOLDS: u32 = 3;

/// The click that sends the page or goes on, as the plan kept it: the page it was on, whether
/// it went through, and whether it commits something beyond the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommitState {
    pub id: String,
    pub url: String,
    pub done: bool,
    pub send: bool,
}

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
const MAX_ANSWER_CHARS: usize = 1800;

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
        if reply.status == Status::Working {
            hold_vault(s, &obs.url, planned, dropped);
            hold_upload(s, planned, dropped);
            hold_commits_lost(s, planned, dropped, lost);
            hold_for_list(s, obs, planned, dropped);
        }
        let held = if reply.status == Status::Working { self.hold_irreversible(s, &obs.url, planned, dropped) } else { None };
        if reply.status == Status::Working {
            hold_refused_send(s, planned, dropped);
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
        if let Some(note) = self.hold_done(s, obs, reply) {
            self.log_event(s, "sent_back", serde_json::json!({"kind": "done", "note": crate::ask::clip(&note, 300)}));
            send_back(s, reply, planned, number, DONE_PASS_MESSAGE, note);
        }
        if let Some(note) = self.hold_stop(s, obs, reply) {
            self.log_event(s, "sent_back", serde_json::json!({"kind": "stop", "note": crate::ask::clip(&note, 300)}));
            send_back(s, reply, planned, number, STOP_PASS_MESSAGE, note);
        }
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
    /// model is told. Says which allowance held it. A kind the run would ask about goes out when the
    /// person said yes to it on this site before (`grants.rs`); where it is asked, the page's
    /// address is kept with the question, so that a yes can be kept for the site.
    fn hold_irreversible(&self, s: &mut Session, url: &str, planned: &mut Vec<Action>, dropped: &mut Vec<String>) -> Option<Allowance> {
        let at = planned.iter().position(|a| a.commit.irreversible().is_some_and(|kind| s.task.allowance_on(url, &s.home, kind) != Allowance::Auto))?;
        let kind = planned[at].commit.irreversible()?;
        let allowance = s.task.allowance_on(url, &s.home, kind);
        let held = planned.split_off(at);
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

    /// Says whether the page refused the click that sent it: the click went through, the look
    /// after it is on the same address, and the decision model reads on the screenshots that the
    /// form is still there with messages that answers are missing or wrong, not a confirmation
    /// or the next step. The model is told, with the fields it read as empty, and the next such
    /// click is held for one look. A recorded run sent a page again at once, twice in two
    /// minutes, and the page refused it as possible spam. The session is locked.
    pub(crate) fn note_refused_send(&self, s: &mut Session, obs: &Observation) {
        if !s.commit.done || s.commit.url != without_fragment(&obs.url) || !self.checks_on(s) {
            return;
        }
        // This send is judged once: the next plan's send is a new one.
        s.commit = CommitState::default();
        let Some(decider) = self.decider_for(s) else { return };
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_SEND_REFUSED.to_string(),
            Question::yes_no("The button that sends this form was just pressed. Does the page still show the same form, with messages that some answers are missing or wrong (text beside fields, or a list of problems), rather than a confirmation, a new step of the form with other questions, or a page that asks for something else?"),
        );
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state: page_state(obs, s.task.dom_mode(), false), questions, rule: "send_refused" });
        s.pending_calls.push(ModelCall::decision("the page refused the send", answered.as_ref(), started));
        let Ok(verdicts) = answered else { return };
        s.usage.add(verdicts.usage);
        if verdicts.yes(ASK_SEND_REFUSED).unwrap_or(0.0) < crate::review::LIKELY {
            return;
        }
        let left: Vec<String> = s.empty_fields_on(&obs.url).iter().map(|n| n.to_string()).collect();
        let named = if left.is_empty() {
            "Read on the survey which answers the page says are missing or wrong.".to_string()
        } else {
            format!("You read these fields as empty: {}. Read on the survey which answers the page says are missing or wrong.", quoted(&left))
        };
        s.send_refused = true;
        s.notes.push(format!(
            "The page did not accept the click that sends it: it still shows the form, with messages about its answers. {named} An answer that looks chosen on the screen may not be registered by the page. Set each such field again: for a choice, open its list and click the option you want; for a box, click it, clear it and enter the value again. A message beside a field that already shows the right answer may be left from the last send: do not change that field, it clears when the page is sent again. Plan only those fields on this look. The click that sends the page is held until your next look, when you have seen the fields set."
        ));
        s.survey_again = true;
    }

    /// Judges, for each list the page draws that the browser could not read an answer from,
    /// whether its box holds one: a decision model reads the words the box shows (its label,
    /// the option or the prompt, a message about it) and answers yes or no. No class name, no
    /// word list: what is judged is what the box says. A box that reads the same as before is
    /// not asked again; with no decision model, or no answer, the field is left unsure, neither
    /// empty nor answered, so nothing is held for a guess.
    pub(crate) fn read_lists(&self, s: &mut Session, obs: &mut Observation) {
        let key = |f: &crate::observe::RequiredField| format!("{}\u{1f}{}\u{1f}{}", f.label, f.box_text, f.typed);
        let mut ask: Vec<usize> = Vec::new();
        for i in 0..obs.required.len() {
            if !obs.required[i].drawn {
                continue;
            }
            if obs.required[i].box_text.trim().is_empty() && obs.required[i].typed.trim().is_empty() {
                continue;
            }
            match s.list_reads.get(&key(&obs.required[i])) {
                Some(&answered) => obs.required[i].answered = answered,
                None => ask.push(i),
            }
        }
        if ask.is_empty() {
            return;
        }
        let decider = if self.checks_on(s) { self.decider_for(s) } else { None };
        let Some(decider) = decider else {
            for i in ask {
                obs.required[i].unsure = true;
            }
            return;
        };
        let mut questions = BTreeMap::new();
        for (n, &i) in ask.iter().enumerate() {
            let f = &obs.required[i];
            let typed = if f.typed.trim().is_empty() { String::new() } else { format!(" The text typed in its search input: {:?}.", f.typed) };
            questions.insert(
                format!("l{n}"),
                Question::yes_no(format!(
                    "A box of a web form is labelled {:?}. Everything the box shows reads: {:?}.{typed} Does the box already hold an answer that was chosen or typed in it, as opposed to showing only a prompt or placeholder that asks for one (or a message about the field)?",
                    f.label, f.box_text
                )),
            );
        }
        let state = vec![Part::Text("A person, or a helper for them, is filling in a form on a web page. For each box of the form, say whether it already holds an answer.".to_string())];
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state, questions, rule: "lists" });
        s.pending_calls.push(ModelCall::decision(&format!("whether {} boxes of the form hold an answer", ask.len()), answered.as_ref(), started));
        let Ok(verdicts) = answered else {
            for i in ask {
                obs.required[i].unsure = true;
            }
            return;
        };
        s.usage.add(verdicts.usage);
        for (n, &i) in ask.iter().enumerate() {
            match verdicts.yes(&format!("l{n}")) {
                Some(p) => {
                    let holds = p >= 0.5;
                    obs.required[i].answered = holds;
                    s.list_reads.insert(key(&obs.required[i]), holds);
                }
                None => obs.required[i].unsure = true,
            }
        }
    }

    /// Says whether a stop is sent back, with the note that tells the model why.
    fn hold_stop(&self, s: &mut Session, obs: &Observation, reply: &Reply) -> Option<String> {
        if !matches!(reply.status, Status::NeedPerson | Status::Stuck) {
            return None;
        }
        let reason = reply.stop.as_ref().map(|stop| stop.reason);
        // The harness's own stops stand.
        if reason.is_some_and(StopReason::is_harness_own) {
            return None;
        }
        let named = reason.map(prompt::reason_name).unwrap_or_else(|| "no reason given".to_string());
        let passes = self.config.stop_passes;
        let auto = s.task.autonomy == Autonomy::Auto;
        // A stop asked on a page that did not move is sent back with another way to try, not to do the same again.
        let another = if s.stale > 0 { ANOTHER_WAY } else { "" };
        // In auto mode the person takes no part, and a reason the policy does not allow ends nothing while the run moves:
        // the stop is sent back, the step after it is planned by the stronger model when there is one, and the note hands
        // back as the run's own to do what the stop would have asked of the person. The run is not moving when the same
        // stop comes again on the screen of the stop sent back before it, with nothing done since but the pause; once the
        // stronger model has had its turn there (or there is none), that stop stands, as the model's own, with what it found.
        if auto
            && let Some(reason) = reason
            && !s.task.may_stop_for(reason)
        {
            let here = s.last_signature.as_deref().unwrap_or(&[]);
            let still = s.last_plan_sent_back && s.stop_back_at.as_deref().is_some_and(|at| crate::change::unchanged(here, at));
            if still && (self.escalation.is_none() || s.by_stronger) {
                return None;
            }
            s.stop_passes += 1;
            s.stop_back_at = s.last_signature.clone();
            s.escalate_next = self.escalation.is_some();
            let yours = reply.stop.as_ref().map(|stop| stop.action.trim()).filter(|action| !action.is_empty()).map(|action| format!(" What you would ask the person to do is yours to do now: {action:?}.")).unwrap_or_default();
            return Some(format!(
                "You asked to stop ({named}), but this task runs in auto mode: the person handed you every decision and takes no part.{yours} A choice the task needs (an option, a preference, an answer a form asks of the person) is yours: decide it with the answer most favorable to what they are trying to do, note it in \"assumed\", and keep going.{UNDOABLE_IS_YOURS}{AUTO_RUN_ENDS}{FACT_FROM_PAGE}{another}"
            ));
        }
        // The task's own policy: a reason the person did not allow a stop for is sent back, as long as the passes last.
        if let Some(reason) = reason
            && !s.task.may_stop_for(reason)
            && s.stop_passes < passes
        {
            s.stop_passes += 1;
            let last = if s.stop_passes >= passes { LAST_PASS } else { "" };
            return Some(format!(
                "You asked to stop ({named}), but under this task's rules that is not a reason to stop: the person wants the run to push on. Decide a choice yourself, choose what most people would choose, note it in \"assumed\", and keep going.{UNDOABLE_IS_YOURS}{FACT_FROM_PAGE} Stop only for the reasons the rules list.{another}{last}"
            ));
        }
        // With the captcha skill on (`skill::CAPTCHA`), which the person did on purpose, a stop for a human check is a try, and is
        // sent back for the next one, `skill::CAPTCHA_TRIES` in all: the stop after the last stands, and the person is asked. It
        // comes before the page is judged finished (`nothing_left_to_fill`), since a check at the end of a form is met at the end.
        if reason == Some(StopReason::Captcha) && s.task.skill(crate::skill::CAPTCHA).is_some() && s.captcha_tries + 1 < crate::skill::CAPTCHA_TRIES {
            s.captcha_tries += 1;
            return Some(format!(
                "That was try {} of {} at the check that they are human, which the person allowed you to try before they are asked. If you no longer have the text of the skill \"{}\", read it again with a skill action. Make the next try as it says, and stop again with need_person only if the check is still in the way after it. Leave the page open at the check.",
                s.captcha_tries,
                crate::skill::CAPTCHA_TRIES,
                crate::skill::CAPTCHA
            ));
        }
        // A page the task cannot be done on has nothing for the run to finish, but "unavailable" is also what a model
        // reports when one requirement cannot be met as the request words it: it is asked once to do what the site does
        // offer and say what it could not, and the second such stop stands.
        if reason == Some(StopReason::Unavailable) {
            // The stop is earned: the decision model reads the screen and says whether the task is closed to the run for good. It
            // stands when it says so, and when it was sent back as often as `MAX_UNAVAILABLE_PASSES`; with no decision model to ask, it
            // is sent back once and the second stands.
            let judged = self.closed_for_good(s, obs, reply);
            let limit = if judged.is_some() { MAX_UNAVAILABLE_PASSES } else { 1 };
            if judged.is_some_and(|sure| sure >= crate::ask::CLOSED_FOR_GOOD_AT) || s.unavailable_told >= limit {
                return None;
            }
            s.unavailable_told += 1;
            // For a task in milestones, what the site has not got may change the plan: it is made again meanwhile.
            self.start_replan(s, format!("The agent asked to stop because the site has nothing for this ({}); it was sent back once to do what the site does offer.", reply.stop.as_ref().map(|stop| stop.problem.trim()).unwrap_or("")), false, &obs.url, &obs.title);
            return Some(format!(
                "You asked to stop because the task cannot be done here (unavailable). When the site offers part of what was asked, do that part and every other part it offers, then report done: a checker reads each requirement against the page and your answer, as the rules for \"done\" say. When it offers nothing toward it at all (it is closed, it is offline only, it is the wrong site for it), report the stop again and put what you found in \"answer\".{another}"
            ));
        }
        if s.nothing_left_to_fill(obs) {
            return None;
        }
        if let Some(note) = self.hold_for_fields(s, obs, reply, &named) {
            s.stop_passes += 1;
            return Some(note);
        }
        // A stop for a human check the screen does not show is sent back once, to press the
        // button that sends the page.
        if reason == Some(StopReason::Captcha)
            && s.captcha_passes == 0
            && self.config.captcha_confirm > 0.0
            && let Some(sure) = self.human_check_on_screen(s, obs)
            && sure < self.config.captcha_confirm
        {
            s.captcha_passes += 1;
            s.stop_passes += 1;
            return Some(format!(
                "You asked to stop for a human check (captcha), but a checker read the screen and is only {:.0}% sure there is one for the person to pass. A badge, logo or notice saying the page is protected is not a check: nothing on it needs their hand. Go on: press the button that sends the page (or goes on to the next step). Stop with need_person for the check only when the page then shows one to tick or solve, or will not go on until it is passed.",
                sure * 100.0
            ));
        }
        // The page's own list of fields (read from the whole page, not from the screen) was
        // already told to the model on an earlier look: nothing is left to find by going through
        // the page again.
        if s.fields_told && obs.required.iter().any(|f| !f.optional) {
            return None;
        }
        if passes == 0 || s.stop_passes >= passes {
            return None;
        }
        // The first stop always goes back once; later ones only while some of the page has not
        // been seen.
        if s.stop_passes > 0 && s.cover.gaps().is_empty() {
            return None;
        }
        s.stop_passes += 1;
        Some(format!(
            "You asked to stop for the person ({named}), but the person is asked last. Before anyone is asked, go through the whole page from its top: fill every field you can from the person's details, optional ones too wherever those details answer them, and do every other action that does not need the person. The note under the screenshot says which parts of the page you have not looked at; look at them. Say in your observation what you checked. Report need_person again only when nothing fillable is left.{FACT_FROM_PAGE}{another}"
        ))
    }

    /// Sends a stop back while the model read fields as empty on its last survey that the
    /// decision model judges the run's to fill rather than the person's, naming them; and not
    /// again once a pass filled none of them. Nothing is asked when no field was read as empty,
    /// or no decision model checks the run.
    fn hold_for_fields(&self, s: &mut Session, obs: &Observation, reply: &Reply, named: &str) -> Option<String> {
        let names: Vec<String> = s.empty_fields_on(&obs.url).iter().map(|n| n.to_string()).collect();
        if names.is_empty() || !self.checks_on(s) {
            return None;
        }
        let theirs = self.ask_person_fields(s, reply.stop.as_ref(), &names)?;
        let (own, left): (Vec<String>, Vec<String>) = names.into_iter().partition(|name| theirs.get(name).copied().unwrap_or(0.0) >= self.config.person_field);
        if left.is_empty() {
            return None;
        }
        let url = without_fragment(&obs.url).to_string();
        // The last pass filled none of them: the stop stands.
        if s.field_hold.url == url && left.len() >= s.field_hold.left.len() {
            return None;
        }
        s.field_hold = FieldHold { url, left: left.clone() };
        let after = if own.is_empty() { "what needs them".to_string() } else { quoted(&own) };
        Some(format!(
            "You asked to stop for the person ({named}), but you read these fields as still empty: {}. Fill each of them now from the person's details, with the answer most people give where the details say nothing, and do every other action that does not need the person, all in one plan; the person will do {after} after. Report need_person again only when nothing fillable is left.",
            quoted(&left)
        ))
    }

    /// Asks the decision model, for each field read as empty, whether only the person can fill
    /// it: the thing the model stops for, or of the same kind. Answers with the probability for
    /// each name; nothing when the checker could not answer.
    fn ask_person_fields(&self, s: &mut Session, stop: Option<&StopInfo>, names: &[String]) -> Option<BTreeMap<String, f64>> {
        let decider = self.decider_for(s)?;
        let (problem, todo) = stop.map(|st| (st.problem.trim().to_string(), st.action.trim().to_string())).unwrap_or_default();
        let listed: Vec<String> = names.iter().enumerate().map(|(i, name)| format!("{} {name:?}", i + 1)).collect();
        let questions: BTreeMap<String, Question> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                (
                    format!("{ASK_PERSON_FIELD_PREFIX}{}", i + 1),
                    Question::yes_no(format!(
                        "Can only the person fill field {}, {name:?}, by hand: is it what the helper stops for, or of the same kind (an identity or account number only they know, a code sent to them, a document only they have, a check that they are a person)? Answer no if the person's details, or the answer most people give, can fill it: a name, a demographic question, a yes or no about their situation, a number, a choice from a list.",
                        i + 1
                    )),
                )
            })
            .collect();
        let state = vec![Part::Text(format!(
            "A helper is doing a task on a web page for a person, and wants to stop and ask the person to act. The problem it reports: {} What it asks the person to do: {} These fields of the page are still empty: {}.",
            or_none(&problem),
            or_none(&todo),
            listed.join("; ")
        ))];
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state, questions, rule: "person_fields" });
        s.pending_calls.push(ModelCall::decision(&format!("fields only the person can fill: {}", listed.join(", ")), answered.as_ref(), started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        Some(names.iter().enumerate().filter_map(|(i, name)| verdicts.yes(&format!("{ASK_PERSON_FIELD_PREFIX}{}", i + 1)).map(|p| (name.clone(), p))).collect())
    }

    /// Asks the decision model whether the screen shows a check the person must pass by hand,
    /// and how sure it is; nothing when it could not answer, so the model's word stands.
    fn human_check_on_screen(&self, s: &mut Session, obs: &Observation) -> Option<f64> {
        if !self.checks_on(s) {
            return None;
        }
        let decider = self.decider_for(s)?;
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_HUMAN_CHECK.to_string(),
            Question::yes_no("Does this screen show a check that the person must pass by hand before the page goes on: a box to tick to prove they are a person, a picture or puzzle challenge, or a challenge dialog over the page? Answer no for a small badge, logo or notice, usually in a corner, saying the page is protected by such a service, and for a form that shows only its fields and the button that sends it."),
        );
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state: page_state(obs, s.task.dom_mode(), s.task.hybrid()), questions, rule: "human_check" });
        s.pending_calls.push(ModelCall::decision("a check the person must pass by hand is on screen", answered.as_ref(), started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        verdicts.yes(ASK_HUMAN_CHECK)
    }

    /// Reads a "done" against what the request asks for (`Task::requirements_or_goal`): one question to the decision
    /// model for each requirement, in one call, whether the end of the run meets it, on the page or in the answer. The
    /// checker sees the page as the browser shows it, the look before when the run came from another page, and what the
    /// run reports: its answer with the lines it was read from, what it names as the proof, the headings earlier looks of
    /// this page showed. What it finds of each requirement is kept, and shown with every look after it
    /// (`requirements_text`). A "done" that leaves a requirement unmet is sent back with the unmet ones named, so the
    /// model fixes those and keeps the rest, and the step after it is planned by the stronger model when there is one.
    /// A check that finds fewer unmet than the one before is the run moving, and the passes begin again; once they are
    /// used up with none fewer the "done" stands, and its message names what the check could not confirm, so the person
    /// reads it beside the answer and the answer is not lost. A checker that cannot answer is no reason to refuse the
    /// model's word.
    fn hold_done(&self, s: &mut Session, obs: &Observation, reply: &mut Reply) -> Option<String> {
        if reply.status != Status::Done || self.config.done_passes < 0 || !self.checks_on(s) {
            return None;
        }
        let decider = self.decider_for(s)?;
        let requirements = s.task.requirements_or_goal();
        let started = SystemTime::now();
        let mut state = Vec::new();
        let before = s.last_look.as_ref().filter(|look| without_fragment(&look.url) != without_fragment(&obs.url));
        if let Some(before) = before {
            state.push(Part::Text(format!("The look before this one was on another page, {}; what it showed counts too:", before.url)));
            match &before.map {
                Some(map) => state.push(Part::Text(map.clone())),
                None if !before.screenshot.is_empty() => state.push(Part::Image(before.screenshot.clone())),
                None => {}
            }
            state.push(Part::Text("The page the run is on now:".to_string()));
        }
        state.extend(page_state(obs, s.task.dom_mode(), s.task.hybrid()));
        state.push(Part::Text(account_text(s, obs, reply)));
        let answered = decider.decide(Decision { state, questions: requirement_questions(&requirements), rule: "requirements" });
        s.pending_calls.push(ModelCall::decision("the end of the run meets each requirement of the request", answered.as_ref(), started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        // A requirement confirmed once stays met: the page that showed it is not always the one in view when the run ends, and a
        // count that went down and up again was what kept a run going round between two pages.
        let mut read: Vec<(String, f64)> = Vec::new();
        for (at, requirement) in requirements.iter().enumerate() {
            let now = verdicts.yes(&requirement_key(at)).unwrap_or(1.0);
            let best = now.max(s.requirements_best.get(requirement).copied().unwrap_or(0.0));
            s.requirements_best.insert(requirement.clone(), best);
            read.push((requirement.clone(), best));
        }
        let checked_before = !s.requirements_check.is_empty();
        s.requirements_check = read;
        s.requirements_step = s.step;
        let unmet: Vec<(String, f64)> = s.requirements_check.iter().filter(|(_, sure)| *sure < self.config.done_confirm).cloned().collect();
        // Fewer unmet than ever before: the run is moving, and is not cut off for the "done"s it took to get here. Fewer than at the
        // check before is not enough, since the count can go down and up again without the run getting anywhere.
        let new_best = s.best_unmet.is_none_or(|best| unmet.len() < best);
        if new_best {
            s.best_unmet = Some(unmet.len());
        }
        if unmet.is_empty() {
            return None;
        }
        if checked_before && new_best {
            s.done_passes = 0;
        }
        if s.done_passes >= self.config.done_passes as u32 || s.done_sendbacks >= MAX_DONE_SENDBACKS {
            // The passes are used up: the model's "done" stands, and the person is told what the check could not confirm.
            let named: Vec<String> = unmet.into_iter().map(|(requirement, _)| requirement).collect();
            reply.message = format!("{} Not confirmed on the page: {}.", reply.message.trim(), quoted(&named)).trim().to_string();
            return None;
        }
        s.done_passes += 1;
        s.done_sendbacks += 1;
        if let Some(answer) = reply.answer.as_deref().map(str::trim).filter(|answer| !answer.is_empty()) {
            s.held_answer = Some(answer.to_string());
        }
        s.escalate_next = self.escalation.is_some();
        let listed = unmet.iter().map(|(requirement, sure)| format!("{requirement:?} ({:.0}% sure it is met)", sure * 100.0)).collect::<Vec<_>>().join(", ");
        Some(format!(
            "You reported done, but a checker read the page and your answer against what the request asks for, and these requirements are not met yet: {listed}. Meet each of them as the rules for \"done\" say, and keep what already meets the others; finish whatever is still open, then report done again. What the check found stays listed with every look until a check finds it met."
        ))
    }
}

/// What the last check of a "done" found of each requirement of the request (`Agent::hold_done`), for every look after it:
/// the work left stays in front of the model, whatever its notes say. Nothing before the first check, and nothing once
/// a check found every requirement met.
pub(crate) fn requirements_text(s: &Session, confirm: f64) -> String {
    if s.requirements_check.iter().all(|(_, sure)| *sure >= confirm) {
        return String::new();
    }
    let mut out = format!("What the request asks for, as a checker read the page and your answer at step {}:\n", s.requirements_step);
    for (requirement, sure) in &s.requirements_check {
        if *sure >= confirm {
            out.push_str(&format!("- met: {requirement:?}\n"));
        } else {
            out.push_str(&format!("- not met yet: {requirement:?} ({:.0}% sure it is met)\n", sure * 100.0));
        }
    }
    out.push_str("Each one not met yet is work left, to meet as the rules for \"done\" say.\n");
    out
}

/// The headings of this page that an earlier look showed and the screen does not show now, for the checker
/// (`hold_done`): what a run shows in turn is shown all the same.
fn shown_before(s: &Session, obs: &Observation) -> Vec<String> {
    let Some(page) = obs.page.as_ref() else { return Vec::new() };
    let top = obs.viewport.scroll_y;
    let bottom = top + obs.viewport.height as f64;
    let mut names: Vec<String> = Vec::new();
    for node in &page.nodes {
        let name = node.name.trim();
        if node.role != "heading" || name.is_empty() || (node.y >= top && node.y <= bottom) || !s.cover.showed(&obs.url, node.y) {
            continue;
        }
        let name: String = name.chars().take(80).collect();
        if !names.contains(&name) {
            names.push(name);
        }
        if names.len() == MAX_SHOWN_HEADINGS {
            break;
        }
    }
    names
}

/// Holds the first "done" of a run that has a pick it could not make: a field that holds the text typed
/// to find an option and no option is not done, and the model does not always say so. Told once, with
/// what stood in the way, so that it makes the pick (a search field may list its options only when Enter
/// is pressed) or says plainly what is left; a second "done" ends the run as the model means it.
fn hold_unresolved(s: &mut Session, reply: &Reply) -> Option<String> {
    if reply.status != Status::Done || s.unresolved_told {
        return None;
    }
    let left = s.progress.unresolved();
    if left.is_empty() {
        return None;
    }
    s.unresolved_told = true;
    Some(format!(
        "You reported done, but these picks never took: {}. A field that holds the text you typed and no chosen item is not set. Make each one now (a search field may list its options only when Enter is pressed: press it, then choose the result), or, if it cannot be done, say in your notes what is left and report done again.",
        left.join("; ")
    ))
}

/// Keeps the typing of the person's vault details to what they allow. A detail the model names
/// by key is typed by the runner, which holds the value; here the key is checked: one the vault
/// does not have, or the person keeps to themselves, is taken out of the plan; one that is
/// asked about each run holds the plan from there on until the person answers, as a click to
/// ask about does; a detail the model may read is simply typed. In auto mode the person takes no
/// part: a detail they would be asked about is typed as the others are (the model still never
/// sees its value), and one they keep to themselves stays out.
fn hold_vault(s: &mut Session, url: &str, planned: &mut Vec<Action>, dropped: &mut Vec<String>) {
    let mut at = 0;
    while at < planned.len() {
        let Kind::Type { vault: Some(key), .. } = &planned[at].kind else {
            at += 1;
            continue;
        };
        let key = key.clone();
        // A saved sign-in's password goes only to a page of its own site: the app checks the password box itself before it
        // types (an https page, a password box of that host, no frame of another site), and the model is told here when
        // the page is not the sign-in's at all.
        let (label, policy) = if let Some(login) = s.profile.vault.login(&key).cloned() {
            if login.policy != Policy::Never && !login.fits(url) {
                let page = crate::vault::host_of(url);
                dropped.push(format!("action {} (type): the saved sign-in {key:?} is for {}, not this page", at + 1, login.host));
                s.notes.push(format!(
                    "The harness did not type the password of the saved sign-in {key:?}: it is for {}, and this page is {}. A saved password is typed only into a password box of its own site, on an https page.",
                    login.host,
                    if page.is_empty() { "not a page of any site".to_string() } else { page }
                ));
                planned.remove(at);
                continue;
            }
            if let Kind::Type { text, secret, .. } = &mut planned[at].kind {
                text.clear();
                *secret = true;
            }
            (format!("saved password for {}", login.host), login.policy)
        } else if let Some(field) = s.profile.vault.field(&key).cloned() {
            // A detail the model reads is typed as it would type it: there is nothing to hold back.
            if field.shown() {
                planned[at].kind = Kind::Type { text: field.value.clone(), secret: false, vault: None };
                at += 1;
                continue;
            }
            (field.label.clone(), field.policy)
        } else {
            dropped.push(format!("action {} (type): there is no vault detail {key:?}", at + 1));
            let mut keys = s.profile.vault.reference_keys().into_iter().map(str::to_string).collect::<Vec<_>>();
            keys.extend(s.profile.vault.logins.iter().filter(|login| login.policy != Policy::Never && login.fits(url)).map(|login| login.key.clone()));
            let keys = keys.join(", ");
            s.notes.push(format!("The vault has no detail with the key {key:?}. The keys you may type are: {}.", if keys.is_empty() { "none".to_string() } else { keys }));
            planned.remove(at);
            continue;
        };
        let field = crate::vault::Field { key: key.clone(), label, value: String::new(), policy, sensitive: true };
        if field.policy == Policy::Never {
            dropped.push(format!("action {} (type): the person keeps {} to themselves", at + 1, field.label));
            s.notes.push(format!("The person keeps their {} to themselves: leave the field that asks for it empty, and say so in your notes.", field.label));
            planned.remove(at);
            continue;
        }
        if field.policy == Policy::Ask && s.task.autonomy != Autonomy::Auto {
            match s.vault_leave.get(&key) {
                Some(true) => {}
                Some(false) => {
                    dropped.push(format!("action {} (type): the person does not allow {} to be entered", at + 1, field.label));
                    planned.remove(at);
                    continue;
                }
                None => {
                    let held = planned.split_off(at);
                    dropped.push(format!("typing {} was held back ({} with it): the person is asked first", field.label, prompt::count(held.len() - 1, "later action")));
                    if s.vault_asked.insert(key.clone()) {
                        let question = Asked {
                            id: format!("q{}", s.questions.len() + 1),
                            text: format!("May the run enter your {} (kept in your vault) on this page? Answer yes or no.", field.label),
                            vault: Some(key.clone()),
                            ..Default::default()
                        };
                        s.questions.push(question.clone());
                        s.asked_now.push(question);
                    }
                    s.notes.push(format!(
                        "The harness did not enter {} (vault key {key:?}): the person is asked first. Go on with everything else meanwhile; when they have answered you are told, and then plan that typing again.",
                        field.label
                    ));
                    return;
                }
            }
        }
        at += 1;
    }
}

/// The start of the key a question about attaching a file is filed under, in `Session::vault_leave`
/// and `vault_asked`, beside the keys of the vault's details: `file:<id>`.
pub(crate) const FILE_KEY: &str = "file:";

/// Keeps an upload to the files the person gave, and to the ones they allow. The model names a
/// file by its id, or none for the default; the browser attaches the file the id stands for. An
/// id the task does not have, and no id where no file is the obvious one (the one starred, or the
/// only one), are taken out of the plan before the click opens a picker that nothing could answer,
/// and the model is told which files there are: with many files, the first of a list is not a
/// choice, and a wrong file reaches a stranger. A file the person asked to be asked about holds
/// the plan from there on until they answer, as the typing of a held-back detail does; in auto
/// mode, where the person takes no part, it goes on like any other. What goes on names the file it
/// attaches.
fn hold_upload(s: &mut Session, planned: &mut Vec<Action>, dropped: &mut Vec<String>) {
    let mut at = 0;
    while at < planned.len() {
        let Kind::Upload { x, y, resource, .. } = &planned[at].kind else {
            at += 1;
            continue;
        };
        let (x, y, named) = (*x, *y, resource.trim().to_string());
        let chosen = (if named.is_empty() { s.task.default_resource() } else { s.task.resource(&named) }).cloned();
        let Some(file) = chosen else {
            if s.task.resources.is_empty() {
                dropped.push(format!("action {} (upload): the person gave no file to attach", at + 1));
                s.notes.push("The person gave no file to attach: leave the control that asks for one empty, and say so in your notes.".to_string());
            } else if named.is_empty() {
                dropped.push(format!("action {} (upload): it named no file, and none is the default", at + 1));
                s.notes.push(format!(
                    "An upload must name the file to attach, by its id: more than one could serve and none is marked default. Choose by the job the page describes and what the notes say, then plan the upload again with its \"resource\". The ids are: {}.",
                    file_ids(&s.task)
                ));
            } else {
                dropped.push(format!("action {} (upload): there is no file {named:?}", at + 1));
                s.notes.push(format!("There is no file {named:?} to attach. The ids are: {}.", file_ids(&s.task)));
            }
            planned.remove(at);
            continue;
        };
        planned[at].kind = Kind::Upload { x, y, resource: file.id.clone(), file_name: file.name.clone() };
        if file.ask && s.task.autonomy != Autonomy::Auto {
            let key = format!("{FILE_KEY}{}", file.id);
            match s.vault_leave.get(&key) {
                Some(true) => {}
                Some(false) => {
                    dropped.push(format!("action {} (upload): the person does not allow {} to be attached", at + 1, file.description));
                    planned.remove(at);
                    continue;
                }
                None => {
                    let held = planned.split_off(at);
                    dropped.push(format!("attaching {} was held back ({} with it): the person is asked first", file.description, prompt::count(held.len() - 1, "later action")));
                    if s.vault_asked.insert(key.clone()) {
                        let question = Asked {
                            id: format!("q{}", s.questions.len() + 1),
                            text: format!("May the run attach {} on this page? Answer yes or no.", file.description),
                            vault: Some(key.clone()),
                            ..Default::default()
                        };
                        s.questions.push(question.clone());
                        s.asked_now.push(question);
                    }
                    s.notes.push(format!(
                        "The harness did not attach {} (file {:?}): the person is asked first. Go on with everything else meanwhile; when they have answered you are told, and then plan that upload again.",
                        file.description, file.id
                    ));
                    return;
                }
            }
        }
        at += 1;
    }
}

/// The ids of the files the task has, for a note to a model that named another.
fn file_ids(task: &Task) -> String {
    task.resources.iter().map(|r| r.id.as_str()).collect::<Vec<_>>().join(", ")
}

const REQUIRED_PASS_MESSAGE: &str = "Some required fields are still empty; going back to them.";
/// How many times a "done" is sent back for required fields the page shows empty. A field the
/// browser misreads as empty, or one nobody can fill, does not keep the run from ending: the
/// second time the run ends and its message says which fields were left.
pub const MAX_REQUIRED_HOLDS: u32 = 2;

/// Holds a "done" while the page shows a field it marks as required with no answer, on a page
/// the run filled something in (`Session::filled_on`). For each such field the model fills it
/// from the person's details, or, with no detail to give (or when only the person can give it: a
/// code, a file), stops with need_person and names it, so the person is asked; an optional field
/// with no detail is left alone. After `MAX_REQUIRED_HOLDS` the "done" goes through, and its
/// message says what was left: the person is told, never given "filled as far as possible". The
/// answer stays what was found. A page the run typed nothing in is no form of the run's: a search
/// typed on another page does not hold this one for its own required box. Nor is a form of the page
/// the run typed nothing in (`Session::forms_filled`): a run that narrowed a list with the boxes of
/// its filters was held twice for the required e-mail of a sign-up box at the foot of the page.
fn hold_for_required(s: &mut Session, obs: &Observation, reply: &mut Reply) -> Option<String> {
    if reply.status != Status::Done || !s.filled_on(&obs.url) {
        return None;
    }
    let forms = s.forms_filled(obs);
    let empty: Vec<String> = obs.required.iter().filter(|field| field.empty_required() && (forms.is_empty() || forms.contains(&field.form))).map(|field| field.label.clone()).collect();
    if empty.is_empty() {
        return None;
    }
    let list = empty.iter().map(|label| format!("{label:?}")).collect::<Vec<_>>().join(", ");
    if s.required_holds >= MAX_REQUIRED_HOLDS {
        reply.message = format!("{} Required fields the page still shows empty: {list}.", reply.message.trim()).trim().to_string();
        return None;
    }
    s.required_holds += 1;
    Some(format!(
        "You reported done, but the page marks these fields as required and they hold no answer: {list}. Go to each one. Fill it from the person's details. When you have no detail for it, or only the person can give it (a code, a file, a choice that is theirs), do not invent one and do not skip it: ask for it with \"question\", with \"about\" naming it, while you go on with the rest, and when nothing else is left, stop with need_person, reason \"missing_detail\", naming those fields in \"problem\". A field the page does not mark as required, that you have no detail for, is left empty. A field that already shows its answer was read wrongly: say so in your message and report done."
    ))
}

const ANSWER_PASS_MESSAGE: &str = "Writing down the answer and its source.";

/// Looks the answer's source up in the map, and holds a "done" once when it has no answer, no
/// source, or a source the page does not hold: the person reads the answer and its source,
/// not the page, and a figure the map does not hold is a figure the model made up. The model
/// looks again and quotes the lines as they stand; a second such "done" is let through, and
/// the report says what the map did not hold. A stop (need_person, stuck) is not held, but
/// what it quotes is looked up the same way.
impl Agent {
    /// Looks up the lines the model quotes as its source, in the pages the run saw, and keeps the ones that are held. A quote is
    /// searched for by the words it shares with a page's lines (`evidence::locate`), and whether a line found says what the quote says is
    /// the decision model's to say (`source_supported`); the words are never compared here to decide it. The page the answer was read from
    /// is the one that holds most of its lines, and the run leaves that page open at its end. With no decision model to ask, a quote with
    /// a line that shares its words is held.
    fn hold_for_source(&self, s: &mut Session, obs: &Observation, reply: &Reply) -> Option<String> {
        if reply.status == Status::Working {
            return None;
        }
        let quotes: Vec<(Option<u32>, String)> = reply.source.iter().flatten().map(|line| (line.node, crate::page::squeeze(&line.text))).filter(|(_, text)| !text.is_empty()).collect();
        let map = obs.page.as_ref().filter(|_| s.task.dom_mode());
        let mut held: Vec<String> = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        // The page each held quote was found on, in the order they were quoted, with how many quotes it holds.
        let mut pages: Vec<(String, bool, usize)> = Vec::new();
        let mut nodes: Vec<u32> = Vec::new();
        match map {
            // Without a map there is nothing to look the quotes up in; the person reads them.
            None => held.extend(quotes.iter().map(|(_, text)| text.clone())),
            Some(page) => {
                let words: Vec<String> = quotes.iter().map(|(_, text)| text.clone()).collect();
                let found: Vec<Vec<crate::evidence::Located>> = {
                    let seen = crate::evidence::sources(s, obs, page);
                    words.iter().map(|text| crate::evidence::locate(text, &seen)).collect()
                };
                let sure = self.source_supported(s, &words, &found);
                for (j, (node, text)) in quotes.iter().enumerate() {
                    let Some(best) = found[j].first() else {
                        missing.push(text.clone());
                        continue;
                    };
                    if sure.get(&j).is_some_and(|p| *p < crate::ask::SUPPORTS_AT) {
                        missing.push(text.clone());
                        continue;
                    }
                    held.push(match (best.here, node) {
                        (true, Some(id)) => format!("[{id}] {text}"),
                        (true, None) => text.clone(),
                        (false, _) => format!("{text} (read from {})", best.url),
                    });
                    if let (true, Some(id)) = (best.here, best.node) {
                        nodes.push(id);
                    }
                    match pages.iter_mut().find(|(url, _, _)| *url == best.url) {
                        Some((_, _, count)) => *count += 1,
                        None => pages.push((best.url.clone(), best.here, 1)),
                    }
                }
            }
        }
        // The page the answer was read from is the one that holds most of its lines, the page in view when it holds as many as another;
        // the others are the pages the run leaves open as well.
        let best = pages.iter().fold(None::<&(String, bool, usize)>, |best, page| match best {
            Some(have) if (have.2, have.1) >= (page.2, page.1) => Some(have),
            _ => Some(page),
        });
        s.source_page = best.filter(|page| !page.1).map(|page| page.0.clone());
        s.source_pages = pages.iter().filter(|page| !page.1).map(|page| page.0.clone()).collect();
        if let Some(first) = &s.source_page {
            // The page the answer was read from is first.
            let at = s.source_pages.iter().position(|url| url == first).unwrap_or(0);
            s.source_pages.swap(0, at);
        }
        s.source_nodes = nodes;
        s.source = held;
        s.source_unconfirmed = missing.clone();
    if reply.status != Status::Done {
        return None;
    }
    let no_answer = reply.answer.as_deref().map(str::trim).unwrap_or("").is_empty();
    let no_source = quotes.is_empty() && map.is_some();
    if (!no_answer && !no_source && missing.is_empty()) || s.answer_asked {
        return None;
    }
    s.answer_asked = true;
    let mut faults = Vec::new();
    if no_answer {
        faults.push("without an \"answer\"".to_string());
    }
    if no_source {
        faults.push("without a \"source\"".to_string());
    }
    if !missing.is_empty() {
        faults.push(format!("with a source the page does not hold ({})", missing.iter().map(|text| format!("{text:?}")).collect::<Vec<_>>().join(", ")));
    }
    Some(format!(
        "You reported done {}. The person reads your answer and its source, not the page: write in \"answer\" what the task asks for, read from this page (the figures, the names, the conclusion; for a task that asks for a state, what was done and what the page shows), and in \"source\" the lines you read it from, quoted as the map has them, not paraphrased; then report done again. A part of what the task asks for whose lines are not in view is not left out of the answer for that: scroll to where the page holds it, read it there, and quote it. A line you quote is one you read on the page, never one you wrote from memory.",
        faults.join(", and ")
    ))
}
}


/// The key of the question whether the requirement at `at` is met.
fn requirement_key(at: usize) -> String {
    format!("{ASK_REQUIREMENT_PREFIX}{}", at + 1)
}

/// One question for each requirement of the request: is it met at the end of the run, on the page or in the answer? What
/// the person gets is the answer and the items it names, so those are what meet it: a control of the site counts only
/// set to exactly what is asked. A recorded run set a filter whose ranges were wider than the one asked, listed every
/// item it let through, some outside the range, and a question that took the control as the proof passed it.
/// A thing the site does not give is met only on the evidence of the page that would give it; a control the site lacks
/// is not that, since its items can still be read one by one.
fn requirement_questions(requirements: &[String]) -> BTreeMap<String, Question> {
    requirements
        .iter()
        .enumerate()
        .map(|(at, requirement)| {
            (
                requirement_key(at),
                Question::yes_no(format!(
                    "The request asks for this: {requirement:?}. Is it met at the end of the run, as the page shows it (now, or at the earlier looks named) or as the answer gives it, read from a page? Answer yes when the page shows it (the page or the item asked for, open; a confirmation; a list in the order asked; a control of the site set to exactly what is asked), or when the answer gives it with the lines it was read from. When the answer names several items, answer yes only when each item it names meets it, by what the page shows of that item: a control set to a wider range than the one asked, or a search word that also finds other things, does not make the items it lets through meet it. Answer yes too when the page shows that nothing on the site meets it (the site's own search or filters, set exactly to it, showing no result) and the answer says so, or when the answer says plainly that what is asked for is not given and the page that would give it, open, bears that out (the item's own page has no such detail). A filter or a sort the site does not have is not that: the items can still be read one by one. Answer no when the page shows something that does not meet it (an item outside what is asked, an order other than the one asked, a form still open or with fields to fill, an error), or when it is neither on the page nor in the answer."
                )),
            )
        })
        .collect()
}

/// What the run reports as done, for the checker of the requirements (`hold_done`): its answer and the lines it was read
/// from, what it names as the proof, its own account, the headings earlier looks of this page showed, and the parts of
/// the request the connected apps do after the run.
fn account_text(s: &Session, obs: &Observation, reply: &Reply) -> String {
    let mut text = String::from("What the run reports as done.");
    let answer = reply.answer.as_deref().map(str::trim).unwrap_or("");
    if !answer.is_empty() {
        let shown: String = answer.chars().take(MAX_ANSWER_CHARS).collect();
        text.push_str(&format!(" Its answer: {shown:?}."));
    }
    if !s.source.is_empty() {
        text.push_str(&format!(" The lines it read that from, each found on the page named or on this one: {}.", quoted(&s.source)));
    }
    if !s.source_unconfirmed.is_empty() {
        text.push_str(&format!(" Lines it quoted that no page it read holds: {}.", quoted(&s.source_unconfirmed)));
    }
    let proof = reply.proof.as_deref().map(str::trim).unwrap_or("");
    if !proof.is_empty() {
        text.push_str(&format!(" What it names on the page as showing it: {proof:?}."));
    }
    let account: String = reply.message.trim().chars().take(MAX_ACCOUNT_CHARS).collect();
    if !account.is_empty() {
        text.push_str(&format!(" Its own account: {account:?}."));
    }
    let shown = shown_before(s, obs);
    if !shown.is_empty() {
        text.push_str(&format!(" Earlier looks of this page showed these headings, which the screen has scrolled past; what they showed was shown to the person too: {}.", quoted(&shown)));
    }
    let later: Vec<String> = s.task.milestones.iter().filter(|stage| stage.by == crate::task::By::Apps).map(|stage| stage.title.clone()).collect();
    if !later.is_empty() {
        text.push_str(&format!(" These parts of the request are done after the run, in the person's own mail or calendar, and count as met: {}.", quoted(&later)));
    }
    text
}

/// The plan without the clicks the model named as the one that sends the page or goes on to the
/// next (and what follows each up to the next point), and those clicks.
fn without_commits(planned: &[Action]) -> (Vec<Action>, Vec<Action>) {
    let mut kept = Vec::new();
    let mut held = Vec::new();
    let mut dropping = false;
    for action in planned {
        if action.point().is_some() {
            dropping = action.commit != crate::action::Commit::None;
        }
        if dropping { held.push(action.clone()) } else { kept.push(action.clone()) }
    }
    (kept, held)
}

/// What a held click is called, for the model and the log.
fn name_of(click: &Action) -> String {
    let label = click.label.trim();
    if label.is_empty() { "the click that sends the page or goes on".to_string() } else { format!("{label:?}") }
}

/// Takes the click that sends the page or goes on out of a plan that lost part of itself, so the
/// page is not sent with something unfilled. The model is told, and presses the click on the
/// look after, when the page is complete.
fn hold_commits_lost(s: &mut Session, planned: &mut Vec<Action>, dropped: &mut Vec<String>, lost: usize) {
    if lost == 0 {
        return;
    }
    let (kept, held) = without_commits(planned);
    if held.is_empty() {
        return;
    }
    *planned = kept;
    dropped.push(format!("{} was held back: the plan lost {}", name_of(&held[0]), prompt::count(lost, "action")));
    s.notes.push(format!(
        "The harness did not press {} because {} of your plan could not be carried out, and the page is not complete. Plan what is left, and press it when nothing on the page is empty or wrong.",
        name_of(&held[0]),
        prompt::count(lost, "action")
    ));
    s.survey_again = true;
}

/// Takes the clicks that send the page or go on out of a plan while the to-do list still has a
/// required field empty on the page, even one the same plan fills: the click goes out on a later
/// look, once a survey shows the list clear. A field the model cannot fill does not hold the
/// page for ever: [`MAX_LIST_HOLDS`] times on one page.
fn hold_for_list(s: &mut Session, obs: &Observation, planned: &mut Vec<Action>, dropped: &mut Vec<String>) {
    let left: Vec<String> = s.empty_fields_on(&obs.url).iter().map(|n| n.to_string()).collect();
    if left.is_empty() {
        return;
    }
    let (kept, held) = without_commits(planned);
    if held.is_empty() {
        return;
    }
    let url = without_fragment(&obs.url).to_string();
    if s.list_hold.url != url {
        s.list_hold = ListHold { url, count: 0 };
    }
    if s.list_hold.count >= MAX_LIST_HOLDS {
        return;
    }
    s.list_hold.count += 1;
    *planned = kept;
    dropped.push(format!(
        "{} was held back ({} with it): the to-do list still has {} empty",
        name_of(&held[0]),
        prompt::count(held.len() - 1, "later action"),
        prompt::count(left.len(), "field")
    ));
    s.notes.push(format!(
        "The harness did not press the button that sends this page or goes on: your to-do list still has these required fields empty: {}. The rest of your plan ran. Look at each of them on the survey; when the list shows every required field filled, press the button, alone or after what is left.",
        quoted(&left)
    ));
    s.survey_again = true;
}

/// Takes the click that commits something beyond the page out of the first plan after the page
/// refused one, so the fields the page named are set and seen set before the page is sent again.
fn hold_refused_send(s: &mut Session, planned: &mut Vec<Action>, dropped: &mut Vec<String>) {
    if !s.send_refused {
        return;
    }
    s.send_refused = false;
    let Some(at) = planned.iter().position(|a| a.commit.irreversible().is_some()) else { return };
    let held = planned.split_off(at);
    dropped.push(format!(
        "{} was held back ({} with it): the page refused the last send, and the fields it named are set first",
        name_of(&held[0]),
        prompt::count(held.len() - 1, "later action")
    ));
    s.survey_again = true;
}

impl Session {
    /// Remembers the click that sends the page or goes on when the plan keeps one.
    pub(crate) fn note_commit_planned(&mut self, planned: &[Action], obs: &Observation) {
        if let Some(click) = planned.iter().find(|a| a.commit != crate::action::Commit::None) {
            self.commit = CommitState { id: click.id.clone(), url: without_fragment(&obs.url).to_string(), done: false, send: click.commit.irreversible().is_some() };
        }
    }

    /// Records that the click that sends the page went through, when its result came.
    pub(crate) fn note_commit_results(&mut self, results: &[crate::observe::ActionResult]) {
        if self.commit.id.is_empty() || self.commit.done {
            return;
        }
        if results.iter().any(|r| r.id == self.commit.id && r.ok) {
            self.commit.done = true;
        }
    }
}

/// Names in quotes, in a list.
fn quoted(names: &[String]) -> String {
    names.iter().map(|name| format!("{name:?}")).collect::<Vec<_>>().join(", ")
}

fn or_none(text: &str) -> &str {
    if text.is_empty() { "(none)" } else { text }
}

/// What the checker sees: the screenshot, or every screen of the survey when the look is one, so
/// what is anywhere on the page counts; in DOM mode the page map, and no picture.
pub(crate) fn page_state(obs: &Observation, dom: bool, picture: bool) -> Vec<Part> {
    let mut parts = if dom {
        let map = obs.page.as_ref().map(|page| page.text(&obs.viewport)).unwrap_or_default();
        let mut parts = Vec::new();
        // In hybrid mode the checks that decide the run's end see the screen as the person
        // sees it, beside the map.
        if picture && !obs.screenshot.is_empty() {
            parts.push(Part::Text("A screenshot of a web page the browser is on, and the map of the same page as the browser itself reports it: one line per control, heading or text, with its live state, what is on the screen now first and the rest of the page after.".to_string()));
            parts.push(Part::Image(obs.screenshot.clone()));
            parts.push(Part::Text(map));
        } else {
            parts.push(Part::Text(format!("The map of a web page the browser is on, as the browser itself reports it: one line per control, heading or text, with its live state, what is on the screen now first and the rest of the page after.\n{map}")));
        }
        parts
    } else if obs.survey.is_empty() {
        vec![Part::Text("A screenshot of a web page the browser is on.".to_string()), Part::Image(obs.screenshot.clone())]
    } else {
        let mut parts = vec![Part::Text("Screenshots of a web page the browser is on, from its top to its bottom.".to_string())];
        parts.extend(obs.survey.iter().map(|screen| Part::Image(screen.screenshot.clone())));
        parts
    };
    parts.push(Part::Text(format!("What the page itself reports, which the pictures may not show:\n{}", prompt::evidence_text(obs, &obs.results))));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    use crate::run::Config;
    use crate::task::Irreversible;
    use crate::testing::{Asked, Replying, Sequenced, look};

    /// A "done" is read against each requirement of the request: one left unmet is sent back naming it, and once the
    /// passes are used up the "done" stands with its answer, its message naming what the check could not confirm. A
    /// checker that confirms each lets the first "done" stand, and a task with none written is read against its request.
    #[test]
    fn a_done_that_leaves_a_requirement_unmet_is_sent_back_naming_it_then_stands_with_it_named() {
        let reply = r#"{"status":"done","message":"Sent.","answer":"The form was sent.","actions":[]}"#;
        let (model, seen) = Replying::new(reply);
        let (decider, questions) = Asked::of(&[("r1", 0.95), ("r2", 0.2)]);
        let agent = Agent::new(Config { done_passes: 1, max_stale: 100, ..Config::default() }, model).with_decider(decider);
        let mut task = Task::new("send the form with my name");
        task.requirements = vec!["the form sent".to_string(), "with the person's name".to_string()];
        let id = agent.start(task, Profile::default());
        let first = agent.step(&id, look(false, &[])).unwrap();
        assert_eq!(first.status, Status::Working);
        assert_eq!(first.message, DONE_PASS_MESSAGE);
        assert!(matches!(first.actions[0].kind, Kind::Wait { .. }));
        let second = agent.step(&id, look(true, &[])).unwrap();
        assert_eq!(second.status, Status::Done);
        assert!(second.message.contains("Not confirmed on the page: \"with the person's name\"."), "{:?}", second.message);
        assert_eq!(second.answer.as_deref(), Some("The form was sent."));
        let text = seen.lock().unwrap()[1].clone();
        let note = text.lines().find(|line| line.contains("You reported done")).unwrap_or_default().to_string();
        assert!(note.contains("these requirements are not met yet: \"with the person's name\" (20% sure it is met)."), "{note}");
        assert!(!note.contains("\"the form sent\""), "a requirement that is met is not named: {note}");
        // What the check found is listed with the look after it, the met one too.
        assert!(text.contains("- met: \"the form sent\"\n- not met yet: \"with the person's name\" (20% sure it is met)\n"), "{text}");
        {
            let asked = questions.lock().unwrap();
            assert_eq!(asked.iter().filter(|q| q.starts_with("The request asks for this:")).count(), 4, "two questions at each of two dones: {asked:?}");
            assert!(asked.iter().any(|q| q.starts_with("The request asks for this: \"with the person's name\".")), "{asked:?}");
        }
        let (model, _) = Replying::new(reply);
        let (decider, questions) = Asked::of(&[("r1", 0.9)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let id = agent.start(Task::new("send the form"), Profile::default());
        assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Done);
        let asked = questions.lock().unwrap();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].starts_with("The request asks for this: \"send the form\"."), "{asked:?}");
    }

    /// The checker of a "done" is told what the run reports: its answer, what it names as the proof, and its own account.
    #[test]
    fn the_checker_of_a_done_is_told_its_answer_its_proof_and_its_account() {
        let done = r#"{"status":"done","message":"Open.","proof":"the counter at the top right reads 12 comments","answer":"The newest article has 12 comments.","actions":[]}"#;
        let (model, _) = Sequenced::new(&[done]);
        let (decider, _, states) = Asked::recording(&[("r1", 0.9)]);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
        let id = agent.start(Task::new("open the newest article"), Profile::default());
        assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Done);
        let states = states.lock().unwrap();
        let (_, text) = states.last().expect("the requirements were asked about");
        assert!(text.contains("Its answer: \"The newest article has 12 comments.\"."), "{text}");
        assert!(text.contains("What it names on the page as showing it: \"the counter at the top right reads 12 comments\"."), "{text}");
        assert!(text.contains("Its own account: \"Open.\"."), "{text}");
    }

    /// A "done" with a required field the page shows empty is sent back twice, on a page the run
    /// filled something in, then let through with the fields named in its message and its answer
    /// as it was; a run that filled nothing (a lookup), or filled only on another page (a search
    /// typed before it went on), is not held.
    #[test]
    fn a_done_is_held_for_required_fields_the_page_shows_empty_then_names_them() {
        use crate::observe::RequiredField;
        let type_it = r#"{"status":"working","message":"Typing.","actions":[{"kind":"click","x":10,"y":10,"label":"Name"},{"kind":"type","text":"Ada"}]}"#;
        let done = r#"{"status":"done","message":"Filled.","answer":"The form is filled.","actions":[]}"#;
        let empty = |done: &[&str]| {
            let mut obs = look(false, done);
            obs.required = vec![
                RequiredField { label: "Country".into(), answered: false, y: 10.0, ..Default::default() },
                RequiredField { label: "Email".into(), answered: true, y: 20.0, ..Default::default() },
                RequiredField { label: "Gender".into(), answered: false, optional: true, y: 30.0, ..Default::default() },
            ];
            obs
        };
        let (model, seen) = Sequenced::new(&[type_it, done, done, done]);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let mut task = Task::new("fill the form");
        task.mode = crate::task::Mode::Image;
        let id = agent.start(task, Profile::default());
        assert_eq!(agent.step(&id, empty(&[])).unwrap().status, Status::Working);
        // The look after the plan says it was done: the name is filled on this page.
        let first = agent.step(&id, empty(&["s1a1", "s1a2"])).unwrap();
        assert_eq!(first.status, Status::Working);
        assert_eq!(first.message, REQUIRED_PASS_MESSAGE);
        assert_eq!(agent.step(&id, empty(&[])).unwrap().message, REQUIRED_PASS_MESSAGE);
        let last = agent.step(&id, empty(&[])).unwrap();
        assert_eq!(last.status, Status::Done);
        assert!(last.message.contains("Required fields the page still shows empty: \"Country\"."), "{:?}", last.message);
        assert_eq!(last.answer.as_deref(), Some("The form is filled."));
        let seen = seen.lock().unwrap();
        assert!(seen[2].contains("these fields as required and they hold no answer: \"Country\""), "{}", seen[2]);
        assert!(seen[1].contains("Fields the page marks as required that hold no answer now"), "{}", seen[1]);
        assert!(seen[1].contains("Optional fields of this form that are still empty: \"Gender\""), "{}", seen[1]);
        // An empty optional field never holds a "done".
        assert!(!seen[2].contains("they hold no answer: \"Country\", \"Gender\""), "{}", seen[2]);
        drop(seen);
        // Nothing typed or chosen: the same page is no form of the run's, and the done stands.
        let (model, _) = Sequenced::new(&[done]);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("read the page"), Profile::default());
        assert_eq!(agent.step(&id, empty(&[])).unwrap().status, Status::Done);
        // Filled on another page (a search typed before the run went on): this page is no form of
        // the run's either, and the done stands with its answer as it was.
        let go_on = r#"{"status":"working","message":"Going on.","actions":[{"kind":"wait","ms":100}]}"#;
        let (model, _) = Sequenced::new(&[type_it, go_on, done]);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let mut task = Task::new("look it up");
        task.mode = crate::task::Mode::Image;
        let id = agent.start(task, Profile::default());
        let on = |url: &str, done: &[&str]| {
            let mut obs = empty(done);
            obs.url = url.to_string();
            obs
        };
        assert_eq!(agent.step(&id, on("https://a.example/search", &[])).unwrap().status, Status::Working);
        assert_eq!(agent.step(&id, on("https://a.example/search", &["s1a1", "s1a2"])).unwrap().status, Status::Working);
        let elsewhere = agent.step(&id, on("https://b.example/result", &["s2a1"])).unwrap();
        assert_eq!(elsewhere.status, Status::Done);
        assert_eq!(elsewhere.answer.as_deref(), Some("The form is filled."));
        // Filled in one form of the page (the boxes that narrow a list): a required field of another of its forms (a
        // sign-up box at its foot) is no field of the run's, and the done stands.
        let (model, _) = Sequenced::new(&[type_it, done]);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let mut task = Task::new("narrow the list");
        task.mode = crate::task::Mode::Image;
        let id = agent.start(task, Profile::default());
        let two_forms = |done: &[&str]| {
            let mut obs = look(false, done);
            obs.required = vec![
                RequiredField { label: "Name".into(), answered: true, optional: true, y: 10.0, form: "#0".into(), ..Default::default() },
                RequiredField { label: "Email".into(), answered: false, y: 900.0, form: "#1".into(), ..Default::default() },
            ];
            obs
        };
        assert_eq!(agent.step(&id, two_forms(&[])).unwrap().status, Status::Working);
        assert_eq!(agent.step(&id, two_forms(&["s1a1", "s1a2"])).unwrap().status, Status::Done);
    }

    /// A list the page draws is judged from the words its box shows, once for the same words;
    /// with no decision model it is neither empty nor answered, so nothing is held for it.
    #[test]
    fn a_list_the_page_draws_is_judged_from_the_words_its_box_shows() {
        use crate::observe::RequiredField;
        let list = |label: &str, text: &str| RequiredField { label: label.into(), drawn: true, box_text: text.into(), ..Default::default() };
        let fresh = || {
            let mut obs = look(false, &[]);
            obs.required = vec![list("Country", "Country * United States +1"), list("City", "City * Select...")];
            obs
        };
        let (model, _) = Sequenced::new(&[r#"{"status":"working","message":"","actions":[]}"#]);
        let (decider, questions) = Asked::of(&[("l0", 0.93), ("l1", 0.04)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let mut s = Session::new(Task::new("fill the form"), Profile::default());
        let mut obs = fresh();
        agent.read_lists(&mut s, &mut obs);
        assert!(obs.required[0].answered && !obs.required[0].unsure, "{:?}", obs.required[0]);
        assert!(!obs.required[1].answered && !obs.required[1].unsure, "{:?}", obs.required[1]);
        assert_eq!(obs.required_empty(), vec!["City"]);
        assert_eq!(obs.drawn_shown(), vec![("Country", "Country * United States +1")]);
        {
            let asked = questions.lock().unwrap();
            // One call, a question for each box.
            assert_eq!(asked.len(), 2);
            assert!(asked[0].contains("Everything the box shows reads: \"Country * United States +1\"."), "{}", asked[0]);
        }
        // The same words on the next look are not asked about again, and read the same.
        let mut again = fresh();
        agent.read_lists(&mut s, &mut again);
        assert_eq!(questions.lock().unwrap().len(), 2);
        assert!(again.required[0].answered && !again.required[1].answered);
        // No decision model: unsure, so neither held nor listed as empty.
        let (model, _) = Sequenced::new(&[r#"{"status":"working","message":"","actions":[]}"#]);
        let agent = Agent::new(Config::default(), model);
        let mut s = Session::new(Task::new("fill the form"), Profile::default());
        let mut blind = fresh();
        agent.read_lists(&mut s, &mut blind);
        assert!(blind.required.iter().all(|f| f.unsure));
        assert!(blind.required_empty().is_empty());
    }

    /// A proof that spans two pages: the list the run took an item from, then that item opened. The check of the
    /// requirements is shown the look before, on the list, beside the item's page.
    #[test]
    fn a_done_is_checked_against_the_look_before_when_it_was_on_another_page() {
        let open = r#"{"status":"working","message":"Opening the first article.","actions":[{"kind":"click","x":10,"y":10,"label":"Spring Fair"}]}"#;
        let done = r#"{"status":"done","message":"Open.","proof":"the list had Spring Fair at the top; it is open","answer":"Spring Fair, the newest article","actions":[]}"#;
        let (model, _) = Sequenced::new(&[open, done]);
        let (decider, questions, states) = Asked::recording(&[("r1", 0.9)]);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
        let id = agent.start(Task::new("open the newest article"), Profile::default());
        let mut list = look(false, &[]);
        list.url = "https://news.test/latest".into();
        assert_eq!(agent.step(&id, list).unwrap().status, Status::Working);
        let mut article = look(true, &["s1a1"]);
        article.url = "https://news.test/spring-fair".into();
        assert_eq!(agent.step(&id, article).unwrap().status, Status::Done);
        let states = states.lock().unwrap();
        let (images, text) = states.iter().find(|(_, text)| text.contains("The look before this one was on another page")).expect("the check was shown the look before");
        assert_eq!(*images, 2, "the look before and this one: {text}");
        assert!(text.contains("The look before this one was on another page, https://news.test/latest; what it showed counts too:"), "{text}");
        assert!(questions.lock().unwrap().iter().any(|q| q.starts_with("The request asks for this: \"open the newest article\".")));
    }

    /// In DOM mode a done's source is looked up in the map: a quote the page holds goes on to the check of the
    /// requirements, and the run ends with the end scrolling the line into view for the person; a quote the page does
    /// not hold is sent back once, then let through and named in the report.
    #[test]
    fn a_done_with_a_source_the_map_holds_ends_at_once_and_one_it_does_not_is_sent_back_once() {
        use crate::page::{PageMap, PageNode};
        let page = PageMap {
            nodes: vec![
                PageNode { id: 1, role: "heading".into(), name: "Opening hours".into(), y: 10.0, w: 300.0, h: 20.0, ..Default::default() },
                PageNode { id: 2, role: "cell".into(), name: "9:00 to 20:00".into(), y: 1800.0, w: 100.0, h: 20.0, ..Default::default() },
            ],
        };
        let dom_look = |results: &[&str]| {
            let mut obs = look(false, results);
            obs.viewport.page_height = 3000.0;
            obs.page = Some(page.clone());
            obs
        };
        let held = r#"{"status":"done","message":"Found.","answer":"Weekdays: 9:00 to 20:00","source":[{"node":2,"text":"9:00 to 20:00"}],"actions":[]}"#;
        let (model, _) = Replying::new(held);
        // The decision model is asked whether a line found says what the quote says (key s0 for the first quote), and whether the request is met.
        let (decider, questions) = Asked::of(&[("r1", 0.9), ("s0", 0.9)]);
        let mut task = Task::new("find the library's opening hours");
        task.mode = crate::task::Mode::Dom;
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
        let id = agent.start(task.clone(), Profile::default());
        let step = agent.step(&id, dom_look(&[])).unwrap();
        assert_eq!(step.status, Status::Done);
        assert_eq!(step.report.as_ref().unwrap().source, vec!["[2] 9:00 to 20:00"]);
        // The requirements were asked about once, and the line below the view is scrolled to.
        assert_eq!(questions.lock().unwrap().iter().filter(|q| q.starts_with("The request asks for this:")).count(), 1);
        assert!(matches!(step.actions[0].kind, Kind::Scroll { to: Some(to), .. } if to > 1700.0 && to < 1800.0), "{:?}", step.actions);

        let made_up = r#"{"status":"done","message":"Found.","answer":"Weekdays: 8:00 to 22:00","source":[{"node":2,"text":"8:00 to 22:00"}],"actions":[]}"#;
        // A line of the page shares words with the made-up quote ("to", "00"), and is put to the decision model, which says it is another figure.
        let (model, seen) = Replying::new(made_up);
        let (decider, _) = Asked::of(&[("r1", 0.9), ("s0", 0.1)]);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
        let id = agent.start(task, Profile::default());
        let first = agent.step(&id, dom_look(&[])).unwrap();
        assert_eq!(first.status, Status::Working);
        assert_eq!(first.message, ANSWER_PASS_MESSAGE);
        let second = agent.step(&id, dom_look(&["s1a1"])).unwrap();
        assert!(seen.lock().unwrap()[1].contains("with a source the page does not hold (\"8:00 to 22:00\")"), "{}", seen.lock().unwrap()[1]);
        assert_eq!(second.status, Status::Done);
        assert_eq!(second.report.as_ref().unwrap().unconfirmed, vec!["8:00 to 22:00"]);
    }

    #[test]
    fn a_done_without_an_answer_is_sent_back_once_and_the_answer_reaches_the_step() {
        let bare = r#"{"status":"done","message":"Open.","proof":"the row shows 9:00 to 20:00","actions":[]}"#;
        let answered = r#"{"status":"done","message":"Open.","proof":"the row shows 9:00 to 20:00","answer":"Weekdays: 9:00 to 20:00","actions":[]}"#;
        let (model, seen) = Sequenced::new(&[bare, answered]);
        let (decider, _) = Asked::of(&[("r1", 0.95)]);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
        let id = agent.start(Task::new("find the library's opening hours"), Profile::default());
        let first = agent.step(&id, look(false, &[])).unwrap();
        assert_eq!(first.status, Status::Working);
        assert_eq!(first.message, ANSWER_PASS_MESSAGE);
        let second = agent.step(&id, look(false, &[])).unwrap();
        assert!(seen.lock().unwrap()[1].contains("without an \"answer\""));
        assert_eq!(second.status, Status::Done);
        assert_eq!(second.answer.as_deref(), Some("Weekdays: 9:00 to 20:00"));
    }

    #[test]
    fn a_stop_is_sent_back_once_to_finish_the_page_and_a_reason_the_policy_bars_is_refused() {
        let reply = r#"{"status":"need_person","message":"Your turn.","stop":{"reason":"other","problem":"A thing.","action":"Do it."},"actions":[]}"#;
        let (model, seen) = Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("fill the form"), Profile::default());
        let first = agent.step(&id, look(false, &[])).unwrap();
        assert_eq!((first.status, first.message.as_str()), (Status::Working, STOP_PASS_MESSAGE));
        // The whole page was seen: the second stop stands.
        assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::NeedPerson);
        assert!(seen.lock().unwrap()[1].contains("You asked to stop for the person (other), but the person is asked last."));

        let (model, seen) = Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let mut task = Task::new("fill the form");
        task.persistence = crate::task::Persistence::relentless();
        let id = agent.start(task, Profile::default());
        agent.step(&id, look(false, &[])).unwrap();
        assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Working);
        assert!(seen.lock().unwrap()[1].contains("You asked to stop (other), but under this task's rules that is not a reason to stop"));
        // What the run may decide is a choice; a fact it was asked to find is read from a page, never decided.
        assert!(seen.lock().unwrap()[1].contains("A fact the task asks you to find is read from a page, never decided."));
    }

    #[test]
    fn a_click_the_person_must_allow_is_held_and_asked_about_and_one_they_reserved_ends_the_run_ready() {
        let plan = r#"{"status":"working","message":"Sending.","actions":[{"kind":"click","x":10,"y":10,"label":"Name"},{"kind":"type","text":"A"},{"kind":"click","x":10,"y":40,"label":"Send","commit":"send"},{"kind":"wait","ms":500}]}"#;
        let (model, seen) = Replying::new(plan);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("send the form"), Profile::default());
        let first = agent.step(&id, look(false, &[])).unwrap();
        assert_eq!(first.actions.len(), 2);
        assert_eq!(first.dropped, vec!["\"Send\" was held back (1 later action with it): the person is asked first whether the run may send or submit"]);
        assert_eq!(first.questions[0].allows, Some(Irreversible::Send));
        agent.answer_decided(&id, &first.questions[0].id, "Yes.", Some(true)).unwrap();
        let second = agent.step(&id, look(true, &[])).unwrap();
        // With no checker the click that sends does not go out behind the typing before it: the model looks first.
        assert_eq!(second.actions.len(), 2);
        assert!(second.questions.is_empty());
        assert!(seen.lock().unwrap()[1].contains("The person allows you to send or submit on their behalf"));

        let (model, _) = Replying::new(plan);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("send the form").allow(Irreversible::Send, Allowance::Never), Profile::default());
        assert_eq!(agent.step(&id, look(false, &[])).unwrap().actions.len(), 2);
        agent.forbid(&id, Irreversible::Send).unwrap();
        // Nothing else left but the reserved click: the run ends ready for the person.
        let (model, _) = Replying::new(r#"{"status":"working","message":"","actions":[{"kind":"click","x":10,"y":40,"label":"Send","commit":"send"}]}"#);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("send the form").allow(Irreversible::Send, Allowance::Never), Profile::default());
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert_eq!(step.status, Status::NeedPerson);
        assert_eq!(step.stop.unwrap().reason, StopReason::Reserved);
        assert!(step.actions.is_empty());
    }

    #[test]
    fn the_send_is_held_while_the_list_has_a_field_empty_or_the_plan_lost_actions() {
        use crate::observe::SurveyScreen;
        // The model reads a required field as empty, then plans the send: the send waits.
        let reply = r#"{"status":"working","message":"","fields":[{"label":"Email","screen":1,"y":20,"state":"empty"}],
            "actions":[{"kind":"click","screen":1,"x":10,"y":10,"label":"Name"},{"kind":"type","text":"A"},{"kind":"click","screen":1,"x":10,"y":40,"label":"Send","commit":"send"}]}"#;
        let (model, seen) = Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("send the form").allow(Irreversible::Send, Allowance::Auto), Profile::default());
        let survey = || {
            let mut obs = look(false, &[]);
            obs.survey = vec![SurveyScreen { screenshot: obs.screenshot.clone(), scroll_y: 0.0 }];
            obs
        };
        // Even a field the same plan fills holds the send: it goes out once a survey shows the
        // list clear.
        let first = agent.step(&id, survey()).unwrap();
        assert_eq!(first.actions.len(), 2);
        assert_eq!(first.dropped, vec!["\"Send\" was held back (0 later actions with it): the to-do list still has 1 field empty"]);
        assert_eq!(agent.step(&id, survey()).unwrap().actions.len(), 2);
        assert!(seen.lock().unwrap()[1].contains("your to-do list still has these required fields empty: \"Email\"."));
        // A plan that lost an action (a point off the screen) does not press the send either.
        let reply = r#"{"status":"working","message":"","actions":[{"kind":"click","x":900,"y":10,"label":"Name"},{"kind":"click","x":10,"y":40,"label":"Send","commit":"send"}]}"#;
        let (model, _) = Replying::new(reply);
        let agent = Agent::new(Config::default(), model);
        let id = agent.start(Task::new("send the form").allow(Irreversible::Send, Allowance::Auto), Profile::default());
        let step = agent.step(&id, look(false, &[])).unwrap();
        assert!(step.dropped.iter().any(|d| d == "\"Send\" was held back: the plan lost 1 action"), "{:?}", step.dropped);
        assert!(matches!(step.actions[0].kind, Kind::Wait { .. }));
    }

    #[test]
    fn a_done_while_a_pick_never_took_is_held_once_and_told_what_stood_in_the_way() {
        use crate::observe::ActionResult;
        let (model, _) = Replying::new(r#"{"status":"working","message":"x","actions":[]}"#);
        let agent = Agent::new(Config::default(), model);
        let id = agent.start(Task::new("fill the form"), Profile::default());
        let session = agent.session(&id).unwrap();
        let mut s = session.lock().unwrap();
        let done = Reply { status: Status::Done, ..Default::default() };
        assert!(hold_unresolved(&mut s, &done).is_none(), "nothing is open");
        let by_id: std::collections::HashMap<String, Action> = [("c1".to_string(), Action::new("c1", Kind::Choose { option: "Computer Science".into(), hint: String::new() }))].into();
        let failed = ActionResult { id: "c1".into(), ok: false, control: "Field of Study".into(), error: "no option of the list is \"Computer Science\"".into(), ..Default::default() };
        s.progress.note(&[failed], &by_id, 3, 5);
        // Only a "done" is held: a plan that goes on is the model's way of making the pick.
        assert!(hold_unresolved(&mut s, &Reply { status: Status::Working, ..Default::default() }).is_none());
        let note = hold_unresolved(&mut s, &done).expect("held");
        assert!(note.contains("Field of Study") && note.contains("Computer Science") && note.contains("press it, then choose the result"), "{note}");
        assert!(hold_unresolved(&mut s, &done).is_none(), "told once: the second done is the model's word");
    }

    /// In auto mode a stop the policy bars is sent back for as long as the run moves, with what it would have asked of the
    /// person handed back as the run's own to do, and no word of a last time. The same stop again on the screen of the one
    /// sent back, with nothing done since, stands with what it found; with a stronger model wired in, only once that model
    /// has planned the step after the stop.
    #[test]
    fn an_auto_stop_the_policy_bars_is_sent_back_while_the_run_moves_and_stands_when_it_does_not() {
        let reply = r#"{"status":"stuck","message":"Cannot.","answer":"Two of the three are set.","stop":{"reason":"page_problem","problem":"The page takes no value for this.","action":"Pick another."},"actions":[]}"#;
        let (model, seen) = Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("renew the library card for two years").with_autonomy(crate::task::Autonomy::Auto), Profile::default());
        // The screen changes from one stop to the next: each is sent back.
        for mark in [false, true, false] {
            let step = agent.step(&id, look(mark, &[])).unwrap();
            assert_eq!((step.status, step.message.as_str()), (Status::Working, STOP_PASS_MESSAGE));
        }
        // The same screen again, with nothing done since the pause: the stop stands, with what it found.
        let still = agent.step(&id, look(false, &[])).unwrap();
        assert_eq!((still.status, still.stop.map(|stop| stop.reason)), (Status::Stuck, Some(StopReason::PageProblem)));
        assert_eq!(still.answer.as_deref(), Some("Two of the three are set."));
        let seen = seen.lock().unwrap();
        assert!(seen[1].contains("What you would ask the person to do is yours to do now: \"Pick another.\""), "{}", seen[1]);
        assert!(seen[1].contains("The run ends only when what the request asks for is met"), "{}", seen[1]);
        assert!(!seen.iter().any(|text| text.contains("the last time you are sent back")));
        drop(seen);
        // With a stronger model wired in, the step after a stop is its to plan, and the stop stands only once it has had its turn.
        let (model, _) = Replying::new(reply);
        let (stronger, stronger_seen) = Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_escalation(stronger);
        let id = agent.start(Task::new("renew the library card for two years").with_autonomy(crate::task::Autonomy::Auto), Profile::default());
        assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Working);
        assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Stuck);
        assert_eq!(stronger_seen.lock().unwrap().len(), 1, "the stronger model planned the step after the stop");
    }

    #[test]
    fn an_unavailable_stop_is_sent_back_once_to_do_what_the_site_offers_and_the_second_stands() {
        let reply = r#"{"status":"stuck","message":"Cannot.","stop":{"reason":"unavailable","problem":"No such report.","action":"Look elsewhere."},"actions":[]}"#;
        let (model, seen) = Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("summarize the newest report of the club"), Profile::default());
        let first = agent.step(&id, look(true, &[])).unwrap();
        assert_eq!((first.status, first.message.as_str()), (Status::Working, STOP_PASS_MESSAGE));
        assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Stuck);
        assert!(seen.lock().unwrap()[1].contains("You asked to stop because the task cannot be done here (unavailable). When the site offers part of what was asked, do that part"));
    }

    #[test]
    fn an_unavailable_stop_is_earned_it_stands_when_the_decision_model_reads_the_task_as_closed_and_is_sent_back_while_the_page_offers_something() {
        let reply = r#"{"status":"stuck","message":"Cannot.","stop":{"reason":"unavailable","problem":"No such report.","action":"Look elsewhere."},"actions":[]}"#;
        // Closed for good: the stop stands at the first report, with nothing sent back.
        let (model, _) = Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(crate::testing::Chooses::of("closed"));
        let id = agent.start(Task::new("summarize the newest report of the club"), Profile::default());
        assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Stuck);
        // The page still offers something to try: it is sent back, three times, and the fourth stands.
        let (model, seen) = Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(crate::testing::Chooses::of("offers"));
        let id = agent.start(Task::new("summarize the newest report of the club"), Profile::default());
        for _ in 0..3 {
            assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Working);
        }
        assert_eq!(agent.step(&id, look(true, &[])).unwrap().status, Status::Stuck);
        assert!(seen.lock().unwrap()[3].contains("You asked to stop because the task cannot be done here (unavailable)"));
    }

    /// Each requirement is one question. A result the site's own search, set exactly, shows empty is no reason to call one
    /// unmet when the answer says so; the items an answer names each meet it, and a control the site lacks is no proof
    /// that it cannot be met.
    #[test]
    fn each_requirement_is_one_question_that_counts_a_shown_empty_result_as_met() {
        let questions = requirement_questions(&["a kettle".to_string(), "under 20 euros".to_string()]);
        assert_eq!(questions.keys().cloned().collect::<Vec<_>>(), vec!["r1", "r2"]);
        let text = &questions["r2"].instructions;
        assert!(text.starts_with("The request asks for this: \"under 20 euros\"."), "{text}");
        assert!(text.contains("nothing on the site meets it (the site's own search or filters, set exactly to it, showing no result)"), "{text}");
        assert!(text.contains("answer yes only when each item it names meets it"), "{text}");
        assert!(text.contains("A filter or a sort the site does not have is not that"), "{text}");
        assert!(!text.contains("offers no way"), "{text}");
    }
}
