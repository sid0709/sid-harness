//! Checking what happened without blocking what happens next: a checkpoint after each batch of a
//! plan, so the next batch can run without the driving model looking again.
//!
//! The driving model plans a whole screen at once and says, at the end of each batch it is sure
//! of, what the screen should then show. A decision model (cheap and quick, answering with
//! probabilities and no prose) reads the screenshot after that batch. When the screen matches,
//! the next batch goes out without the driving model; when it does not, or something is in the
//! way, the driving model looks and decides. The driving model is the only one that ever plans
//! or recovers: the checker only says yes or no.

use crate::action::{self, Action, Batch, Commit, Kind};
use crate::anchor;
use crate::change::Signature;
use crate::check::Check;
use crate::memory;
use crate::observe::{ActionResult, Observation};
use crate::prompt;
use crate::review;
use crate::ports::{Decider, Decision, Error, ErrorKind, Part, Question, Verdicts};
use crate::run::{Agent, Status, Step};
use crate::session::Session;
use crate::trace::{CheckTrace, ModelCall};
use std::sync::Arc;

/// The keys the checker's answers come back under.
pub const ASK_MATCHES: &str = "matches";
pub const ASK_CONTRADICTED: &str = "contradicted";
pub const ASK_BLOCKED: &str = "blocked";
pub const ASK_LOADING: &str = "loading";

/// A check of the screen that is being made on a thread of its own while the batch after it runs
/// (`Agent::defer_check`), until the next look takes it in (`Agent::settle_check`).
#[derive(Debug)]
pub struct PendingCheck {
    /// What the batch it is about was expected to show.
    pub expect: String,
    pub started: std::time::SystemTime,
    pub handle: std::thread::JoinHandle<Result<(Verdict, Verdicts, bool), Error>>,
}

/// What the checker made of a screenshot: the probability of each of its questions. "Matches"
/// and "contradicted" are asked apart, because a screen can show neither: a focus, a menu that
/// closed, a change too small to see. Not seeing is not seeing otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Verdict {
    pub matches: f64,
    pub contradicted: f64,
    pub blocked: f64,
    pub loading: f64,
}

/// The thresholds that turn a verdict into an outcome.
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Thresholds {
    /// At or above this, the screen matches what was expected.
    pub match_at: f64,
    /// Above this, the screen shows otherwise than expected: the plan is given up. Below it,
    /// with no match either, the checker could not tell: the model looks, with the plan kept.
    pub contradicted_over: f64,
    /// Above this, something is in the way.
    pub blocked_over: f64,
    /// Above this, the page may still be loading.
    pub loading_over: f64,
    /// At or above this, the page is loading enough to wait for it.
    pub loading_wait_at: f64,
    /// The most waits in a row for a loading page before the model looks instead.
    pub max_load_waits: u32,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds { match_at: 0.9, contradicted_over: 0.6, blocked_over: 0.2, loading_over: 0.3, loading_wait_at: 0.7, max_load_waits: 4 }
    }
}

/// What a checked screen means for the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The screen shows what was expected: run the next batch without the model.
    Continue,
    /// The page is still loading: wait and check again.
    Wait,
    /// Give the screenshot to the driving model, for this reason; the plan is given up.
    Look(String),
    /// The checker could not tell either way: the driving model looks, and the rest of the plan
    /// is kept for it to resume or replace.
    Unsure(String),
}

impl Outcome {
    /// The outcome as the trace names it.
    pub fn name(&self) -> &'static str {
        match self {
            Outcome::Continue => "continue",
            Outcome::Wait => "wait",
            Outcome::Look(_) => "model",
            Outcome::Unsure(_) => "unsure",
        }
    }
}

/// Whether the page is blocked by something other than its content.
fn blocked_question() -> Question {
    Question::yes_no("Is the page blocked by something other than the content itself: a popup, dialog or overlay covering it, a CAPTCHA, a sign-in wall, or a page-level error such as 'something went wrong'? A small validation message beside a field does not count, and neither does a box asking for a code the person was sent (an emailed or texted verification code, even one worded 'to confirm you are a human'): entering it is the task, not a wall.")
}

/// Whether the page is still loading or changing.
pub(crate) fn loading_question() -> Question {
    Question::yes_no("Is the page still loading or changing: a spinner, a progress bar, a blank or half-drawn page, or a control that says it is still working?")
}

/// Said to the checker beside every expectation: when several things are expected together, a claim about which control
/// has the keyboard is not one of them, since the keyboard moves on with the next click or the typing.
const FOCUS_IS_NOT_ASKED: &str = "When several things are expected together, do not count a claim about which control has the keyboard focus: it moves on with the next click or the typing.";

/// Asks the checker whether the screen shows what the model expected, whether it shows otherwise,
/// whether something is in the way, and whether the page is still loading. `evidence` is what
/// the page reports beside the picture (the focused control, the address, what became of the
/// actions, what the page map holds of the controls the check names): what a screenshot cannot show, the checker is told.
/// In DOM mode `map` is the page map, which stands in for the picture.
pub fn look(decider: &(dyn Decider + Send + Sync), screenshot: &str, map: Option<&str>, evidence: &str, expect: &str) -> Result<(Verdict, Verdicts), Error> {
    let mut questions = std::collections::BTreeMap::new();
    questions.insert(
        ASK_MATCHES.to_string(),
        Question::yes_no(format!("Someone has just typed and clicked on this page. They expected the page to now show: {expect}. Does the screenshot, or the page's report beside it, show that? {FOCUS_IS_NOT_ASKED}")),
    );
    questions.insert(
        ASK_CONTRADICTED.to_string(),
        Question::yes_no(format!("Does the screenshot, or the page's report beside it, show something that contradicts this expectation: {expect}? Answer yes only for positive evidence against it (the control plainly empty or unchanged, a message that it was refused, a different page than the one expected). Answer no when the screen simply does not show enough to tell. {FOCUS_IS_NOT_ASKED}")),
    );
    questions.insert(ASK_BLOCKED.to_string(), blocked_question());
    questions.insert(ASK_LOADING.to_string(), loading_question());
    let mut state = match map {
        Some(map) => vec![Part::Text(format!("The map of a web page the browser is on, as the browser itself reports it: one line per control, heading or text, with its live state; what is on the screen now first, the rest of the page summed up after. Read it as you would a screenshot.\n{map}"))],
        None => vec![Part::Text("A screenshot of a web page the browser is on.".to_string()), Part::Image(screenshot.to_string())],
    };
    if !evidence.trim().is_empty() {
        state.push(Part::Text(format!("What the page itself reports, which the screenshot may not show:\n{}", evidence.trim())));
    }
    let verdicts = decider.decide(Decision { state, questions, rule: "checkpoint" })?;
    let answer = |key: &str| verdicts.yes(key).ok_or_else(|| Error::new(crate::ports::ErrorKind::Other, format!("the checker gave no answer to {key:?}")));
    let verdict = Verdict {
        matches: answer(ASK_MATCHES)?,
        // A checker that does not know the question is taken as not contradicting.
        contradicted: verdicts.yes(ASK_CONTRADICTED).unwrap_or(0.0),
        blocked: answer(ASK_BLOCKED)?,
        loading: answer(ASK_LOADING)?,
    };
    Ok((verdict, verdicts))
}

/// Asks the checker about the screen, and the checker alone is asked: the page map as text first (DOM mode), and when
/// that does not settle it, in hybrid mode, the picture in the same words. The picture overrules the map only where it
/// is surer that the screen shows it. The third value says whether the picture was asked. A picture that cannot be asked
/// leaves the answer on the map.
#[allow(clippy::too_many_arguments)]
fn ask_screen(decider: &(dyn Decider + Send + Sync), thresholds: &Thresholds, screenshot: &str, map: Option<&str>, evidence: &str, words: &str, second: bool, load_waits: u32) -> Result<(Verdict, Verdicts, bool), Error> {
    let (verdict, verdicts) = look(decider, screenshot, map, evidence, words)?;
    if !second || map.is_none() || screenshot.is_empty() || judge(verdict, thresholds, load_waits) == Outcome::Continue {
        return Ok((verdict, verdicts, false));
    }
    match look(decider, screenshot, None, evidence, words) {
        Ok((seen, mut answered)) => {
            answered.usage.add(verdicts.usage);
            answered.latency += verdicts.latency;
            answered.attempts += verdicts.attempts;
            Ok((if seen.matches >= verdict.matches { seen } else { verdict }, answered, true))
        }
        Err(_) => Ok((verdict, verdicts, false)),
    }
}

/// What a batch was to bring about, in words for the decision model, and what the page map holds of the controls it names.
#[derive(Clone, Debug, Default)]
pub(crate) struct Asked {
    /// The expectation in words: the sentence of a check of the harness's short form, those of a combined check, or the
    /// model's own words.
    pub words: String,
    /// What the page map holds of the controls the harness's own checks name: evidence beside the screen, no verdict.
    pub reading: String,
    /// Nothing can be asked: every part is about what a password box holds, which no map and no screen shows.
    pub unaskable: bool,
}

/// Says an expectation in words for the checker. A check in the harness's short form (`check.rs`) is said as a sentence,
/// with what the map holds of its control beside it; a combined one as its parts together; the model's own words as
/// they are. The map's word is shown to the checker and never compared with the model's here.
pub(crate) fn say_check(expect: &str, obs: &Observation) -> Asked {
    let page = obs.page.as_ref();
    let part = |check: &Check| -> Option<(String, String)> {
        if page.is_some_and(|page| check.about_a_password(page)) {
            return None;
        }
        let reading = page.map(|page| check.reading(page, &obs.url, obs.focus.as_ref())).unwrap_or_default();
        Some((check.sentence(), reading))
    };
    if let Some(check) = Check::parse(expect) {
        return match part(&check) {
            Some((words, reading)) => Asked { words, reading, unaskable: false },
            None => Asked { unaskable: true, ..Default::default() },
        };
    }
    if let Some(checks) = Check::parse_combined(expect) {
        let parts: Vec<(String, String)> = checks.iter().filter_map(part).collect();
        if parts.is_empty() {
            return Asked { unaskable: true, ..Default::default() };
        }
        let words = format!("all of the following hold together: {}", parts.iter().map(|(words, _)| words.as_str()).collect::<Vec<_>>().join("; "));
        let reading = parts.iter().map(|(_, reading)| reading.as_str()).filter(|reading| !reading.is_empty()).collect::<Vec<_>>().join("\n");
        return Asked { words, reading, unaskable: false };
    }
    Asked { words: expect.to_string(), ..Default::default() }
}

/// The evidence the checker is given: what the page reports, then what the page map holds of the controls named.
fn evidence_with(evidence: String, reading: &str) -> String {
    if reading.trim().is_empty() {
        evidence
    } else {
        format!("{evidence}{}{}", if evidence.ends_with('\n') || evidence.is_empty() { "" } else { "\n" }, reading.trim())
    }
}

/// Whether the next batch of the plan holds a click that cannot be taken back, an upload, or typing or a key (which
/// goes where the keyboard is, and a screen nobody confirmed may not have put it there): what is not sent past a screen
/// nobody confirmed.
fn next_cannot_be_taken_back(plan: &[Batch]) -> bool {
    plan.first().is_some_and(|batch| batch.actions.iter().any(|a| a.commit != Commit::None || matches!(a.kind, Kind::Upload { .. } | Kind::Type { .. } | Kind::Key { .. })))
}

/// What a verdict means: carry on with the plan, wait for the page, or give the screenshot to
/// the driving model.
pub fn judge(v: Verdict, t: &Thresholds, load_waits: u32) -> Outcome {
    if v.matches >= t.match_at && v.blocked <= t.blocked_over && v.loading <= t.loading_over {
        Outcome::Continue
    } else if v.loading >= t.loading_wait_at && load_waits < t.max_load_waits {
        Outcome::Wait
    } else if v.blocked > t.blocked_over {
        Outcome::Look(format!("something may be in the way ({:.2})", v.blocked))
    } else if v.loading > t.loading_over {
        Outcome::Look(format!("the page may still be loading ({:.2})", v.loading))
    } else if v.contradicted > t.contradicted_over {
        Outcome::Look(format!("the screen shows otherwise ({:.2} against, {:.2} for)", v.contradicted, v.matches))
    } else {
        Outcome::Unsure(format!("nothing on the screen or in the page's report settles it ({:.2} for, {:.2} against)", v.matches, v.contradicted))
    }
}

impl Agent {
    /// Whether a checker is wired in at all: a decision model, and batches of a size. The prompt
    /// and the reply schema follow this for the whole run.
    pub(crate) fn checks_available(&self) -> bool {
        self.decider.is_some() && self.config.chunk_actions > 0
    }

    /// Whether this run's screen is checked between batches: a checker is wired in and none of
    /// its checks has failed this run.
    pub(crate) fn checks_on(&self, s: &Session) -> bool {
        self.checks_available() && !s.checks_off
    }

    /// Stores a new plan and returns the first batch to send. A batch the model put no check on
    /// ends the plan there: the model looks next. Without a checker a plan is cut to the few
    /// actions that are safe to send without looking.
    pub(crate) fn take_plan(&self, s: &mut Session, mut actions: Vec<Action>, mut dropped: Vec<String>) -> (Vec<Action>, Vec<String>) {
        s.forget_plan();
        s.load_waits = 0;
        s.reviewed.clear();
        s.planned = actions.len();
        s.by_id = actions.iter().map(|a| (a.id.clone(), a.clone())).collect();
        if actions.is_empty() {
            return (actions, dropped);
        }
        if !self.checks_on(s) {
            let limit = self.config.unchecked_actions;
            // A click that commits something does not go out behind actions nobody checks: with no
            // checker there is no one to see that the typing before it went in, so the model looks
            // first and plans the click.
            let commit_at = actions.iter().skip(1).position(|a| a.commit != Commit::None).map(|at| at + 1);
            if let Some(at) = commit_at {
                dropped.push(format!("{} not sent: a click that commits does not go out behind actions that have no check", prompt::count(actions.len() - at, "action")));
                actions.truncate(at);
            }
            if limit > 0 && actions.len() > limit {
                dropped.push(format!("{} actions were not sent: only {limit} run without a check", actions.len() - limit));
                actions.truncate(limit);
            }
            if commit_at.is_some() {
                s.notes.push(format!(
                    "You planned {} actions: {} ran. The click that commits did not: it does not go out behind actions nobody checked, so look at the screen and plan it again.",
                    s.planned,
                    actions.len()
                ));
            }
            s.plan_fresh = true;
            return self.send_batch(s, vec![Batch { actions, ..Default::default() }], dropped);
        }
        let batches = action::split_plan_for_checks(actions, self.config.chunk_actions, true);
        s.plan_fresh = true;
        self.send_batch(s, batches, dropped)
    }

    /// Sends the first of the batches and keeps the rest only if the screen can be checked after
    /// it. The controls the batch names are first found on the map of the look it runs on (`anchor.rs`):
    /// the plan was made on a map that may have been redrawn since. One that cannot be found ends the
    /// batch before it, and the plan: the model is told which and looks.
    pub(crate) fn send_batch(&self, s: &mut Session, batches: Vec<Batch>, mut dropped: Vec<String>) -> (Vec<Action>, Vec<String>) {
        let mut batches = batches.into_iter();
        let Some(mut first) = batches.next() else { return (Vec::new(), dropped) };
        let mut rest: Vec<Batch> = batches.collect();
        let mut unbound: Option<String> = None;
        // The kind of the refusal and the control it was about, to tell the same refusal coming again from another one.
        let mut unbound_key = String::new();
        s.continuation = false;
        s.proof_needed = false;
        // A plan just made runs on the map it was made from: its numbers are exact there.
        let fresh = std::mem::take(&mut s.plan_fresh);
        loop {
            // With no map to bind to, a click named by words has no control to be sent to: it is not sent.
            let bound = match s.page.clone() {
                Some(page) if fresh => anchor::bind_exact(&mut first.actions, &page, &s.viewport),
                Some(page) => anchor::bind(&mut first.actions, &page, &s.viewport),
                None => match first.actions.iter().position(|action| action.deferred) {
                    Some(at) => Err(anchor::Unbound { at, why: "the look carried no page map to find the control on".to_string(), code: anchor::UnboundCode::NoMap, subject: String::new(), waits: false }),
                    None => Ok(()),
                },
            };
            if let Err(failed) = bound {
                let cut = first.actions.split_off(failed.at);
                if failed.waits && !first.actions.is_empty() {
                    // A click named by the model's words, for a control that the map does not have yet: what
                    // comes before it may bring it. The batch is cut there, and the rest, with the check the
                    // whole was to be judged by, goes on at the next look.
                    rest.insert(0, Batch { actions: cut, expect: std::mem::take(&mut first.expect), go_on: first.go_on });
                    first.go_on = true;
                } else {
                    for action in cut.iter().chain(rest.iter().flat_map(|batch| batch.actions.iter())) {
                        s.withheld.push(format!("{} ({}) not sent: {}", action.id, memory::describe(action), failed.why));
                    }
                    // The batch is not whole, so what it was to show at its end is not asked of it.
                    first.expect.clear();
                    rest.clear();
                    unbound_key = format!("{:?}|{}", failed.code, failed.subject);
                    unbound = Some(failed.why);
                }
            }
            // A click that would flip a box away from what the plan expects of it is not sent.
            if let Some(page) = &s.page {
                dropped.extend(anchor::drop_flips(&mut first.actions, page));
            }
            // A batch that held nothing but such clicks leaves the plan to its next one.
            if first.actions.is_empty() && unbound.is_none() && !rest.is_empty() {
                first = rest.remove(0);
                continue;
            }
            break;
        }
        let anchored = s.page.is_some();
        for (i, action) in first.actions.iter_mut().enumerate() {
            // The browser stops a batch when the page changes its structure under an action, so that
            // the ones after it are found again, not run on controls that were redrawn: only where
            // there is a map to find them on.
            action.hold_on_change = i > 0 && anchored;
            // A click that commits is given time to start its work before the page is waited for.
            action.commits = action.commit != Commit::None;
            s.by_id.insert(action.id.clone(), action.clone());
        }
        s.sent += first.actions.len();
        s.parts += 1;
        if let Some(why) = &unbound {
            s.notes.push(format!("You planned {} actions: {} ran. {why}, so the rest of your plan did not run. Look at the page and plan it again.", s.planned, s.sent));
            // The same refusal, plan after plan, is a loop the model cannot see out of: it plans the same action
            // again. Said for what it is, with the ways out.
            let kind = std::mem::take(&mut unbound_key);
            if s.unbound_why == kind {
                s.unbound_times += 1;
            } else {
                s.unbound_why = kind;
                s.unbound_times = 1;
            }
            if s.unbound_times >= 2 {
                s.notes.push(format!(
                    "This is the {} time in a row that a plan of yours was cut short for the same reason. Planning the same action again will be refused the same way. Do something else: name the control by its label (a click with its \"label\", and \"in\" for the part of the page it is in), act on another control, or, when nothing else can be done, say what is in the way.",
                    ordinal(s.unbound_times)
                ));
            }
        } else if !first.actions.is_empty() {
            s.unbound_times = 0;
            s.unbound_why.clear();
        }
        // The reviews of the zones ask only about what went out: a field the plan types into
        // later is not one the photo of this batch can show.
        s.sent_actions.extend(first.actions.iter().cloned());
        s.expect = review::expectations_of(&s.sent_actions, s.plan_scroll_y);
        // A batch of actions the browser proves itself (a scroll it measured, a file control it read back, a dropdown that
        // shows its option) needs no check of the model's: the rest of the plan goes on at the next look, if every proof
        // that was to come came (`resume_unchecked`). Without this a scroll, an upload or a pick that the model put no
        // check on cost a whole look of the driving model, and the rest of its plan was lost.
        if !rest.is_empty() && first.expect.is_empty() && !first.go_on && action::batch_proves_itself(&first.actions) {
            first.go_on = true;
            s.proof_needed = first.actions.iter().any(|a| a.kind.needs_proof());
        }
        // A batch the plan goes on after, with no check in between (it was cut before a click that waits
        // for a control), leaves the rest of the plan for the next look.
        s.continuation = first.go_on && !rest.is_empty();
        if s.continuation {
            s.resumed_unchecked = true;
        }
        if !rest.is_empty() && first.expect.is_empty() && !first.go_on {
            let skipped: usize = rest.iter().map(|batch| batch.actions.len()).sum();
            dropped.push(format!("{skipped} planned actions were not sent: the batch before them had no check, so the model looks first"));
            s.notes.push(format!(
                "You planned {} actions: {} ran. The rest did not run because the actions before them had no check; look at the screen and plan again.",
                s.planned, s.sent
            ));
            rest.clear();
        }
        s.plan = rest;
        s.verify = first.expect;
        (first.actions, dropped)
    }

    /// Drops the rest of the plan and tells the model why on its next look. Every action withheld
    /// is recorded, so a run's trace shows what never went out and why.
    pub(crate) fn abandon(&self, s: &mut Session, reason: &str) {
        // A kept plan that did not hold is counted against, and the page is not made from it again in this run.
        if let Some(origin) = s.plan_origin.take()
            && origin.replayed
        {
            self.plan_failed(s, origin);
        }
        let left = s.planned.saturating_sub(s.sent);
        for action in s.plan.iter().flat_map(|batch| batch.actions.iter()) {
            s.withheld.push(format!("{} ({}) not sent: {reason}", action.id, memory::describe(action)));
        }
        // A plan that did not go as expected is over.
        s.plan.clear();
        s.verify.clear();
        s.continuation = false;
        if s.planned == 0 {
            return;
        }
        s.notes.push(format!("You planned {} actions: {} ran, {left} did not. {reason}", s.planned, s.sent));
    }

    /// Keeps the rest of the plan for the model to resume or replace, and tells it what is kept.
    pub(crate) fn suspend(&self, s: &mut Session, reason: &str) {
        s.verify.clear();
        let kept: Vec<String> = s.plan.iter().flat_map(|batch| batch.actions.iter()).map(|action| format!("{} {}", action.id, memory::describe(action))).collect();
        if kept.is_empty() {
            s.notes.push(format!("You planned {} actions: all ran. {reason}", s.planned));
            return;
        }
        s.notes.push(format!(
            "You planned {} actions: {} ran. {reason} The rest of your plan is kept, not run: {}. If the screen shows your plan still holds, answer with the single action {{\"kind\": \"resume\"}} and they run as planned; otherwise plan afresh and they are dropped.",
            s.planned,
            s.sent,
            kept.join("; ")
        ));
    }

    /// Runs the next batch of the model's plan if the screen shows what the model expected,
    /// without calling the model. `None` means the model must look instead. `results` are the
    /// results of every action sent since the model last looked. The decision model alone says whether the screen
    /// shows it: what the page map holds of the controls the check names goes to it as evidence, and no word of the
    /// map is compared with a word of the model's here. A screen the checker cannot confirm holds the plan back only
    /// where the next batch cannot be taken back.
    pub(crate) fn continue_plan(&self, s: &mut Session, obs: &Observation, results: &[ActionResult], sig: &Signature, stale: u32) -> Option<Step> {
        if s.verify.is_empty() || !self.checks_on(s) {
            return None;
        }
        let decider = self.decider_for(s)?;
        let expect = s.verify.clone();
        let failed = failed_results(&obs.results);
        if !failed.is_empty() {
            self.abandon(s, &format!("The last actions failed: {failed}."));
            return None;
        }
        let asked = say_check(&expect, obs);
        // A check in the harness's short form is asked even when the screen did not change: a focus ring or a few
        // typed characters move too few pixels to count.
        let short_form = Check::parse(&expect).is_some() || Check::parse_combined(&expect).is_some();
        let mut pictured = false;
        let mut deferred = false;
        let outcome = if asked.unaskable {
            // What a password box holds is shown by no map and no screen: nothing is asked.
            s.last_check = Some(CheckTrace { expect: expect.clone(), matches: 1.0, outcome: Outcome::Continue.name().to_string(), reason: "a password box shows nothing to be asked about".to_string(), ..Default::default() });
            Outcome::Continue
        } else if let Some(now) = self.defer_check(s, obs, results, &decider, &expect, &asked, stale) {
            deferred = true;
            now
        } else {
            // A page that is loading may look the same for a moment; anything else that did not
            // move is not what the model expected. Typing and keys are the exception: a few
            // characters in a field move too few pixels to register as a change, so the checker
            // is asked instead.
            if !short_form && stale > 0 && s.load_waits == 0 && !changed_little(s, &obs.results) {
                self.abandon(s, "The screen did not change after them, so it is not what you expected.");
                return None;
            }
            let started = std::time::SystemTime::now();
            let evidence = evidence_with(prompt::evidence_text(obs, results), &asked.reading);
            let map = if s.task.dom_mode() { obs.page.as_ref().map(|page| page.text(&obs.viewport)) } else { None };
            let looked = ask_screen(decider.as_ref(), &self.config.checkpoint, &obs.screenshot, map.as_deref(), &evidence, &asked.words, s.task.hybrid(), s.load_waits);
            s.pending_calls.push(ModelCall::decision(&format!("expected: {}", asked.words), looked.as_ref().map(|(_, verdicts, _)| verdicts), started));
            let (verdict, verdicts, seen) = match looked {
                Ok(looked) => looked,
                Err(err) => {
                    // A checker that fails is not worth asking again this run; the model looks instead.
                    s.checks_off = true;
                    s.last_check = Some(CheckTrace { expect, outcome: Outcome::Look(String::new()).name().to_string(), error: err.to_string(), ..Default::default() });
                    self.log_event(s, "checkpoint", serde_json::json!({"outcome": "model", "reason": "the checker could not be asked", "error": err.to_string()}));
                    self.abandon(s, "The screen could not be checked, so the rest of your plan did not run.");
                    return None;
                }
            };
            pictured = seen;
            s.usage.add(verdicts.usage);
            let outcome = judge(verdict, &self.config.checkpoint, s.load_waits);
            s.last_check = Some(CheckTrace {
                expect: expect.clone(),
                matches: verdict.matches,
                contradicted: verdict.contradicted,
                blocked: verdict.blocked,
                loading: verdict.loading,
                outcome: outcome.name().to_string(),
                reason: match &outcome {
                    Outcome::Look(reason) | Outcome::Unsure(reason) => reason.clone(),
                    Outcome::Continue if seen => "the page map did not settle it; the screen shows it".to_string(),
                    _ => String::new(),
                },
                model: verdicts.model.clone(),
                latency_ms: verdicts.latency.as_millis() as i64,
                error: String::new(),
            });
            outcome
        };
        self.log_event(
            s,
            "checkpoint",
            serde_json::json!({
                "outcome": outcome.name(),
                "reason": match &outcome { Outcome::Look(reason) | Outcome::Unsure(reason) => reason.clone(), _ => String::new() },
                "deferred": deferred,
                "picture": pictured,
                "check": crate::ask::clip(&asked.words, 200),
            }),
        );
        // A screen the checker could not confirm, with no contradiction in it, is no reason to stop a plan whose next
        // batch can be taken back; it is counted, so the next check is made with the next batch held for it.
        let goes_on = match &outcome {
            Outcome::Continue => true,
            Outcome::Unsure(_) => !s.plan.is_empty() && !next_cannot_be_taken_back(&s.plan),
            _ => false,
        };
        match outcome {
            _ if goes_on => {
                if matches!(outcome, Outcome::Unsure(_)) {
                    s.unsure_checks += 1;
                    if s.unsure_checks >= 2 && s.task.hybrid() {
                        s.picture_due = Some("the checker could not tell twice what the page showed".to_string());
                    }
                } else {
                    s.unsure_checks = 0;
                }
                s.carried = results.to_vec();
                s.stale = 0;
                s.last_signature = Some(sig.clone());
                s.load_waits = 0;
                s.verify.clear();
                if pictured && matches!(outcome, Outcome::Continue) {
                    s.notes.push(format!(
                        "The page map did not settle whether {}, but the screen shows it: this control does not show its state in the map. Trust the screen for it, not the map.",
                        asked.words
                    ));
                }
                if s.plan.is_empty() {
                    return None;
                }
                // The click that commits something goes out on a page that took what came before it:
                // not after an action that failed, whatever the screen was checked to show.
                if let Some(reason) = commit_after_failure(&s.plan, results) {
                    self.abandon(s, &reason);
                    return None;
                }
                let plan = std::mem::take(&mut s.plan);
                let (actions, dropped) = self.send_batch(s, plan, Vec::new());
                if actions.is_empty() {
                    // The next batch names a control the page no longer has: the model looks, told which.
                    return None;
                }
                let survey = self.survey_next(s, false);
                s.last_plan_read_only = !actions.is_empty() && actions.iter().all(|a| matches!(a.kind, Kind::Read));
                Some(Step { status: Status::Working, message: s.message.clone(), actions, number: s.step, usage: s.usage, dropped, survey, ..Default::default() })
            }
            Outcome::Continue => None,
            Outcome::Wait => {
                s.load_waits += 1;
                s.stale = stale;
                s.last_signature = Some(sig.clone());
                s.carried = results.to_vec();
                let wait = Action::new(format!("s{}w{}", s.step, s.load_waits), Kind::Wait { ms: self.config.load_wait.as_millis() as u64 });
                s.last_plan_read_only = false;
                Some(Step { status: Status::Working, message: s.message.clone(), actions: vec![wait], number: s.step, usage: s.usage, ..Default::default() })
            }
            Outcome::Look(reason) => {
                let mut text = format!("The checker did not confirm the screen showed what you expected ({expect}): {reason}.");
                if expect.starts_with(action::COMBINED_CHECK_PREFIX) {
                    // One of several fields failed its check, and the checker cannot say which:
                    // the model reads the screen and puts every wrong or empty field right in one
                    // answer, not one field per look.
                    text.push_str(" Look at every field on this screen now, and plan every one that is wrong or empty together in one answer.");
                }
                self.abandon(s, &text);
                None
            }
            Outcome::Unsure(reason) => {
                // Unconfirmed, and a click that cannot be taken back (or an upload) is next: the model looks, with the
                // rest of its plan kept to resume. Twice unsure in hybrid mode, the next look brings a picture.
                s.unsure_checks += 1;
                if s.unsure_checks >= 2 && s.task.hybrid() {
                    s.picture_due = Some("the checker could not tell twice what the page showed".to_string());
                }
                self.suspend(s, &format!("The checker could not tell whether the screen showed what you expected ({expect}): {reason}."));
                None
            }
        }
    }
}

impl Agent {
    /// The day, as `2026-10-28`.
    fn today() -> String {
        crate::trace::rfc3339(std::time::SystemTime::now())[..10].to_string()
    }

    /// Counts a kept plan against: it did not hold, and this run does not make the page from it again.
    pub(crate) fn plan_failed(&self, s: &mut Session, origin: crate::plans::PlanOrigin) {
        s.replay_blocked.insert(origin.key.clone());
        s.plans_learned.push(crate::plans::Plan { site: origin.site, key: origin.key, fail: 1, at: Self::today(), ..Default::default() });
    }

    /// Follows the plans the run carried out on a page to what they did to it. A plan sent whole joins the plans of
    /// the page, and one whose last action was the click that goes on closes them; when the page then changes to
    /// one that went right, the plans carried it on and are kept (and counted for, when they were kept ones), and
    /// when it went wrong they are not, and the kept ones are counted against. The run's own look decides, not the
    /// checker, which after such a click is often unsure for a page that is still loading.
    pub(crate) fn settle_plan_origin(&self, s: &mut Session, page: Option<&crate::page::PageMap>) {
        if s.plan.is_empty()
            && let Some(origin) = s.plan_origin.take()
        {
            if s.sent_actions.last().is_some_and(|action| action.commit == Commit::Next) {
                s.chain_closed = true;
            }
            s.plan_chain.push(origin);
        }
        if !s.chain_closed {
            return;
        }
        let Some(page) = page else { return };
        let first = s.plan_chain.first().map(|origin| origin.page_id.clone()).unwrap_or_default();
        let now = crate::plans::page_id(page);
        // A page with nothing to tell it by is one still loading, and the page the plans were made for is not left yet.
        if now.is_empty() || now == first {
            return;
        }
        let chain = std::mem::take(&mut s.plan_chain);
        s.chain_closed = false;
        let went_wrong = crate::plans::went_wrong(page);
        for origin in chain {
            if !went_wrong {
                s.plans_learned.push(crate::plans::Plan { site: origin.site, key: origin.key, reply: origin.reply, identities: origin.identities, ok: 1, fail: 0, at: Self::today() });
            } else if origin.replayed {
                self.plan_failed(s, origin);
            }
        }
    }

    /// A new plan is made: the chain of plans that ended with the click that goes on, on a page that is still the
    /// same page, did not carry it on (the kept ones among them are counted against); the chain of another page is
    /// not this page's.
    pub(crate) fn start_plan_chain(&self, s: &mut Session, page: Option<&crate::page::PageMap>) {
        let now = page.map(crate::plans::page_id).unwrap_or_default();
        if s.chain_closed {
            for origin in std::mem::take(&mut s.plan_chain) {
                if origin.replayed {
                    self.plan_failed(s, origin);
                }
            }
            s.chain_closed = false;
        } else if s.plan_chain.first().is_some_and(|origin| origin.page_id != now) {
            s.plan_chain.clear();
        }
    }

    /// A page this person has had filled before, seen again in the same state: the plan the model made for it, made
    /// again with this page's numbers (`plans.rs`), to be taken for the model's answer. Nothing when the run is in
    /// the middle of something the model has to look at (a plan kept, the person writing, an action that failed, a
    /// page that did not change), when the page was not met before, or when its plan does not hold now.
    pub(crate) fn replay_answer(&self, s: &mut Session, obs: &Observation, stale: u32) -> Option<(crate::recover::Answer, crate::plans::PlanOrigin)> {
        if !self.config.replay || !s.task.dom_mode() || s.task.plans.plans.is_empty() || stale > 0 {
            return None;
        }
        if !s.plan.is_empty() || !s.inbox.is_empty() || s.pending_check.is_some() || obs.results.iter().any(|result| !result.ok) {
            return None;
        }
        let page = obs.page.as_ref()?;
        let site = crate::recipes::site_of(&obs.url);
        let key = crate::plans::page_key(page);
        if s.replay_blocked.contains(&key) {
            return None;
        }
        let plan = s.task.plans.find(&site, &key)?.clone();
        let (content, origin) = crate::plans::replay_of(&plan, page, &s.profile, &s.task.resources)?;
        let reply = crate::model::parse_reply(&content).ok()?;
        Some((crate::recover::Answer { reply, content, usage: Default::default(), attempts: 0, calls: Vec::new() }, origin))
    }

    /// Lets the plan go on while the screen is checked. A check that only the decision model can make
    /// takes about a second, and the next batch waited for it. When that batch does nothing that cannot
    /// be taken back (no click that commits, no upload) and puts nothing into a control (no typing, no key, which
    /// would go where the keyboard is, and a check that failed would have been the click that was to put it there),
    /// it goes out at once and the check is made on a
    /// thread of its own, taken in at the next look (`settle_check`): a "no" ends the plan there and the
    /// model is told the batch after it ran first. A click that commits, an upload, or typing, still waits for
    /// every check before it. `None` when the check is to be waited for: the screen did not change,
    /// the page is loading or the checker was unsure before, the person wrote, or the next batch is not one
    /// to send ahead.
    #[allow(clippy::too_many_arguments)]
    fn defer_check(&self, s: &mut Session, obs: &Observation, results: &[ActionResult], decider: &Arc<dyn Decider + Send + Sync>, expect: &str, asked: &Asked, stale: u32) -> Option<Outcome> {
        if !self.config.defer_checks || !s.task.dom_mode() || stale > 0 || s.pending_check.is_some() || s.unsure_checks > 0 || s.load_waits > 0 || !s.inbox.is_empty() {
            return None;
        }
        let next = s.plan.first()?;
        if next.actions.is_empty() || next.actions.iter().any(|a| a.commit != Commit::None || matches!(a.kind, Kind::Upload { .. } | Kind::Type { .. } | Kind::Key { .. })) {
            return None;
        }
        let decider = Arc::clone(decider);
        let thresholds = self.config.checkpoint;
        let screenshot = obs.screenshot.clone();
        let evidence = evidence_with(prompt::evidence_text(obs, results), &asked.reading);
        let map = obs.page.as_ref().map(|page| page.text(&obs.viewport));
        let words = asked.words.clone();
        let second = s.task.hybrid();
        let started = std::time::SystemTime::now();
        let handle = std::thread::spawn(move || ask_screen(decider.as_ref(), &thresholds, &screenshot, map.as_deref(), &evidence, &words, second, 0));
        s.pending_check = Some(PendingCheck { expect: expect.to_string(), started, handle });
        Some(Outcome::Continue)
    }

    /// Takes in the check that was made while the batch after it ran (`defer_check`), judged as it would
    /// have been had that batch waited for it. A "no" gives up the rest of the plan, and the model is told
    /// that the batch after it ran before the answer came; a check that could not be made does the same. A check that could not
    /// tell holds nothing back: the next batch is checked on its own, with its own wait.
    pub(crate) fn settle_check(&self, s: &mut Session) {
        let Some(PendingCheck { expect, started, handle }) = s.pending_check.take() else { return };
        let looked = handle.join().unwrap_or_else(|_| Err(Error::new(ErrorKind::Server, "the check stopped")));
        s.pending_calls.push(ModelCall::decision(&format!("expected: {expect}"), looked.as_ref().map(|(_, verdicts, _)| verdicts), started));
        let (verdict, verdicts, pictured) = match looked {
            Ok(looked) => looked,
            Err(err) => {
                // A checker that fails is not worth asking again this run.
                s.checks_off = true;
                s.last_check = Some(CheckTrace { expect, outcome: Outcome::Look(String::new()).name().to_string(), error: err.to_string(), ..Default::default() });
                self.log_event(s, "checkpoint", serde_json::json!({"outcome": "model", "reason": "the checker could not be asked", "deferred": true, "error": err.to_string()}));
                self.abandon(s, "The screen could not be checked, so the rest of your plan did not run.");
                return;
            }
        };
        s.usage.add(verdicts.usage);
        let outcome = judge(verdict, &self.config.checkpoint, 0);
        s.last_check = Some(CheckTrace {
            expect: format!("{expect} (checked while the next batch ran)"),
            matches: verdict.matches,
            contradicted: verdict.contradicted,
            blocked: verdict.blocked,
            loading: verdict.loading,
            outcome: outcome.name().to_string(),
            reason: match &outcome {
                Outcome::Look(reason) | Outcome::Unsure(reason) => reason.clone(),
                _ => String::new(),
            },
            model: verdicts.model.clone(),
            latency_ms: verdicts.latency.as_millis() as i64,
            error: String::new(),
        });
        self.log_event(
            s,
            "checkpoint",
            serde_json::json!({
                "outcome": outcome.name(),
                "reason": match &outcome { Outcome::Look(reason) | Outcome::Unsure(reason) => reason.clone(), _ => String::new() },
                "deferred": true,
                "picture": pictured,
                "check": crate::ask::clip(&expect, 200),
            }),
        );
        match outcome {
            Outcome::Continue | Outcome::Wait => {}
            Outcome::Look(reason) => self.abandon(
                s,
                &format!("The checker did not confirm the screen showed what you expected ({expect}): {reason}. The next batch of your plan ran while it was being checked, so read the screen as it is now."),
            ),
            // Nothing contradicts it: the plan goes on, and the next check is waited for.
            Outcome::Unsure(_) => s.unsure_checks += 1,
        }
    }

    /// Puts back, at the front of the plan, what the browser held when the page changed its structure
    /// under a batch (the results marked `held`): the batch they belonged to is not done, so what was
    /// counted of them is taken back, its check waits for them, and the plan goes on at this look
    /// (`resume_unchecked`) whatever else happens first (a page still loading is waited for, the person
    /// writes): they are not lost.
    pub(crate) fn requeue_held(&self, s: &mut Session, held: &[ActionResult]) {
        let actions: Vec<Action> = held.iter().filter_map(|result| s.by_id.get(&result.id).cloned()).collect();
        if actions.is_empty() {
            return;
        }
        let ids: std::collections::BTreeSet<&str> = actions.iter().map(|action| action.id.as_str()).collect();
        s.sent = s.sent.saturating_sub(actions.len());
        s.parts = s.parts.saturating_sub(1);
        s.sent_actions.retain(|sent| !ids.contains(sent.id.as_str()));
        // The batch was cut before a click that waits for a control, or it was not: the plan goes on
        // after what is held the way it would have after the batch.
        let go_on = s.continuation;
        let expect = std::mem::take(&mut s.verify);
        s.plan.insert(0, Batch { actions, expect, go_on });
        s.continuation = true;
        s.resumed_unchecked = true;
    }

    /// Goes on with the rest of the plan with no model call and no check in between, at a look that
    /// follows a batch the page changed under (`requeue_held`) or one cut before a click that waits for
    /// its control: the controls of the next batch are bound to this look (`send_batch`). `None` when
    /// something stands in the way (an action failed, the person wrote, a control cannot be found, a
    /// click that commits would follow a failure): the model looks, told which.
    pub(crate) fn resume_unchecked(&self, s: &mut Session, obs: &Observation, results: &[ActionResult]) -> Option<Step> {
        if !s.continuation || s.plan.is_empty() {
            s.continuation = false;
            return None;
        }
        s.continuation = false;
        let failed = failed_results(&obs.results);
        if !failed.is_empty() {
            self.abandon(s, &format!("The last actions failed: {failed}."));
            return None;
        }
        // The plan went on without a check because the browser was to prove what it did: where it could not, the model looks.
        if std::mem::take(&mut s.proof_needed) {
            let unproven = unproven_results(s, &obs.results);
            if !unproven.is_empty() {
                self.abandon(s, &format!("The browser could not read back from the page that these took: {unproven}."));
                return None;
            }
        }
        if !s.inbox.is_empty() {
            self.abandon(s, "The person wrote to you meanwhile, so the rest of your plan did not run; read their message below.");
            return None;
        }
        let plan = std::mem::take(&mut s.plan);
        if let Some(reason) = commit_after_failure(&plan, results) {
            s.plan = plan;
            self.abandon(s, &reason);
            return None;
        }
        s.carried = results.to_vec();
        s.resumed_unchecked = true;
        let (actions, dropped) = self.send_batch(s, plan, Vec::new());
        if actions.is_empty() {
            return None;
        }
        s.last_plan_read_only = false;
        Some(Step { status: Status::Working, message: s.message.clone(), actions, number: s.step, usage: s.usage, dropped, ..Default::default() })
    }
}

/// Why the next batch must not go out, when it holds a click that commits something (sends, pays,
/// posts, deletes, makes an account, goes on) and an action since the model last looked did not
/// go through. Typing that reached no control is not a failure of its batch, so the batch went
/// on past it; a click that cannot be taken back is where that stops. A recorded run typed a code
/// into eight boxes, the typing was reported as reaching nothing, and Submit was pressed with a
/// code that was not all in.
fn commit_after_failure(plan: &[Batch], results: &[ActionResult]) -> Option<String> {
    let click = plan.first()?.actions.iter().find(|action| action.commit != Commit::None)?;
    let failed: Vec<String> = results.iter().filter(|result| !result.ok).map(|result| result.id.clone()).collect();
    if failed.is_empty() {
        return None;
    }
    let what = match click.label.trim() {
        "" => "the click that sends the page or goes on".to_string(),
        label => format!("{label:?}"),
    };
    Some(format!(
        "{what} was not pressed: {} before it did not go through ({}). Look at the screen, put right what failed, and plan the click again.",
        prompt::count(failed.len(), "action"),
        failed.join(", ")
    ))
}

/// "second", "third", ... for a count of times.
fn ordinal(n: u32) -> String {
    match n {
        2 => "second".to_string(),
        3 => "third".to_string(),
        n => format!("{n}th"),
    }
}

/// Whether the last batch typed text or pressed a key: an edit the pixel comparison cannot be
/// trusted to see.
fn changed_little(s: &Session, results: &[ActionResult]) -> bool {
    results.iter().any(|result| matches!(s.by_id.get(&result.id).map(|action| &action.kind), Some(Kind::Type { .. } | Kind::Key { .. })))
}

/// Names the actions that failed, or is empty. An action that only reached no control is not a
/// failure of the batch: the batch went on past it.
/// The actions of a batch whose proof the browser was to bring and did not (an upload whose file control keeps nothing, a pick the
/// control does not show yet), with what they were.
fn unproven_results(s: &Session, results: &[ActionResult]) -> String {
    results
        .iter()
        .filter(|result| result.ok && !result.proved)
        .filter_map(|result| s.by_id.get(&result.id).filter(|action| action.kind.needs_proof()))
        .map(|action| format!("{} ({})", action.id, memory::describe(action)))
        .collect::<Vec<_>>()
        .join("; ")
}

fn failed_results(results: &[ActionResult]) -> String {
    results
        .iter()
        .filter(|result| !result.ok && !result.unreached)
        .map(|result| format!("{} {}", result.id, result.error).trim().to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    use crate::run::Config;
    use crate::task::{Allowance, Irreversible, Task};
    use crate::testing::{Asked, Replying, Sure, look as look_at};
    use std::sync::{Arc, Mutex};

    /// A task whose send the run may press on its own.
    fn task() -> Task {
        Task::new("fill the form").allow(Irreversible::Send, Allowance::Auto)
    }

    /// An agent whose model always plans the same two batches and whose checker is this sure of
    /// a match, with the texts the model is sent.
    const PLAN: &str = r#"{"status":"working","message":"Filling.","actions":[
            {"kind":"click","x":10,"y":10,"label":"Name","check":"the Name field is focused"},
            {"kind":"type","text":"A. Person","check":"the Name field shows A. Person"},
            {"kind":"click","x":10,"y":50,"label":"Send","commit":"send","check":"a thank-you"}]}"#;

    fn agent(matches: f64) -> (Agent, Arc<Mutex<Vec<String>>>) {
        agent_sure(matches, 0.0)
    }

    /// An agent whose checker is this sure of a match and this sure of the opposite.
    fn agent_sure(matches: f64, contradicted: f64) -> (Agent, Arc<Mutex<Vec<String>>>) {
        let (model, seen) = Replying::new(PLAN);
        (Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, matches), (ASK_CONTRADICTED, contradicted)])), seen)
    }

    /// A model that answers each call with the next of its replies, then repeats the last.
    struct Sequenced(Vec<&'static str>, Mutex<usize>, Arc<Mutex<Vec<String>>>);

    impl crate::ports::Model for Sequenced {
        fn complete(&self, request: crate::ports::ModelRequest) -> Result<crate::ports::ModelResponse, crate::ports::Error> {
            self.2.lock().unwrap().push(request.messages.last().map(|m| m.text.clone()).unwrap_or_default());
            let mut n = self.1.lock().unwrap();
            let reply = self.0[(*n).min(self.0.len() - 1)];
            *n += 1;
            Ok(crate::ports::ModelResponse { content: reply.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "sequenced"
        }
    }

    fn ids(step: &Step) -> Vec<&str> {
        step.actions.iter().map(|a| a.id.as_str()).collect()
    }

    #[test]
    fn a_confirmed_checkpoint_sends_the_next_batch_without_the_model() {
        let (agent, seen) = agent(1.0);
        let id = agent.start(task(), Profile::default());
        let first = agent.step(&id, look_at(false, &[])).unwrap();
        assert_eq!(ids(&first), ["s1a1"]);
        let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"]);
        assert_eq!(second.number, 1);
        // The click that sends is a batch of its own: it goes out once the typing before it is checked.
        let third = agent.step(&id, look_at(false, &["s1a2"])).unwrap();
        assert_eq!(ids(&third), ["s1a3"]);
        assert_eq!(third.number, 1);
        assert_eq!(seen.lock().unwrap().len(), 1);
        // The plan is spent: the model looks, told what became of every batch.
        let fourth = agent.step(&id, look_at(true, &["s1a3"])).unwrap();
        assert_eq!(fourth.number, 2);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].contains("- s1a1 done") && seen[1].contains("- s1a3 done"));
    }

    #[test]
    fn a_message_from_the_person_stops_a_running_plan_and_reaches_the_model() {
        let (agent, seen) = agent(1.0);
        let id = agent.start(task(), Profile::default());
        agent.step(&id, look_at(false, &[])).unwrap();
        agent.say(&id, "  use my work email instead ").unwrap();
        let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
        assert_eq!(second.number, 2);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].contains("You planned 3 actions: 1 ran, 2 did not. The person wrote to you meanwhile"), "{}", seen[1]);
        assert!(seen[1].contains("- use my work email instead\n"), "{}", seen[1]);
    }

    #[test]
    fn a_checkpoint_the_screen_contradicts_gives_the_plan_up_and_the_model_looks() {
        let (agent, seen) = agent_sure(0.1, 0.9);
        let id = agent.start(task(), Profile::default());
        agent.step(&id, look_at(false, &[])).unwrap();
        let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
        assert_eq!(second.number, 2);
        // The withheld actions are on the record of the step that followed.
        assert!(second.dropped.iter().any(|line| line.starts_with("s1a2 (type") && line.contains("not sent")), "{:?}", second.dropped);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].contains("You planned 3 actions: 1 ran, 2 did not. The checker did not confirm"), "{}", seen[1]);
        assert!(seen[1].contains("shows otherwise"), "{}", seen[1]);
    }

    #[test]
    fn an_unsure_check_keeps_the_plan_and_resume_runs_the_rest() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let model = Sequenced(vec![PLAN, r#"{"status":"working","message":"Going on.","actions":[{"kind":"resume"}]}"#], Mutex::new(0), seen.clone());
        let agent = Agent::new(Config::default(), Box::new(model)).with_decider(Sure::of(&[(ASK_MATCHES, 0.1), (ASK_CONTRADICTED, 0.1)]));
        let id = agent.start(task(), Profile::default());
        let first = agent.step(&id, look_at(false, &[])).unwrap();
        assert_eq!(ids(&first), vec!["s1a1"]);
        let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
        assert_eq!(second.number, 2);
        assert_eq!(ids(&second), vec!["s1a2"]);
        assert!(second.dropped.is_empty(), "{:?}", second.dropped);
        let seen = seen.lock().unwrap();
        assert!(seen[1].contains("could not tell") && seen[1].contains("is kept, not run: s1a2 type"), "{}", seen[1]);
    }

    /// A look after these actions, one of which is reported as typing that reached no control.
    fn typed_into_nothing(mark: bool, done: &[&str], reached_nothing: &str) -> Observation {
        let mut obs = look_at(mark, done);
        obs.results.push(ActionResult {
            id: reached_nothing.to_string(),
            ok: false,
            unreached: true,
            error: "the typing reached nothing: the page got the key but no control took it, nothing handled it, and the screen did not change".into(),
            ..Default::default()
        });
        obs
    }

    #[test]
    fn the_click_that_sends_is_not_pressed_after_typing_that_reached_nothing_even_when_the_screen_is_confirmed() {
        // The checker is sure of every match: only the failed typing can hold the click.
        let (agent, seen) = agent(1.0);
        let id = agent.start(task(), Profile::default());
        let first = agent.step(&id, look_at(false, &[])).unwrap();
        assert_eq!(ids(&first), ["s1a1"]);
        let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"]);
        // The typing is reported as reaching nothing: the batch went on past it, and the next batch holds the send.
        let third = agent.step(&id, typed_into_nothing(false, &[], "s1a2")).unwrap();
        assert_eq!(third.number, 2, "the model looks: the send did not go out");
        assert!(third.actions.is_empty() || !ids(&third).contains(&"s1a3"), "{:?}", ids(&third));
        assert!(third.dropped.iter().any(|line| line.starts_with("s1a3 (click") && line.contains("\"Send\" was not pressed: 1 action before it did not go through (s1a2)")), "{:?}", third.dropped);
        let seen = seen.lock().unwrap();
        assert!(seen[1].contains("was not pressed") && seen[1].contains("put right what failed"), "{}", seen[1]);
    }

    #[test]
    fn a_click_that_does_not_commit_still_goes_on_past_typing_that_reached_nothing() {
        // The same plan with a plain click in place of the send: only a click that cannot be taken back is held.
        let plan = r#"{"status":"working","message":"Filling.","actions":[
            {"kind":"click","x":10,"y":10,"label":"Name","check":"the Name field is focused"},
            {"kind":"type","text":"A. Person","check":"the Name field shows A. Person"},
            {"kind":"click","x":10,"y":50,"label":"Email","check":"the Email field is focused"}]}"#;
        let (model, _) = Replying::new(plan);
        let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 1.0)]));
        let id = agent.start(task(), Profile::default());
        agent.step(&id, look_at(false, &[])).unwrap();
        agent.step(&id, look_at(true, &["s1a1"])).unwrap();
        let third = agent.step(&id, typed_into_nothing(false, &[], "s1a2")).unwrap();
        assert_eq!(ids(&third), ["s1a3"]);
        assert_eq!(third.number, 1);
    }

    #[test]
    fn a_commit_is_held_for_a_failure_in_an_earlier_batch_of_the_same_plan_too() {
        let (agent, _) = agent(1.0);
        let id = agent.start(task(), Profile::default());
        agent.step(&id, look_at(false, &[])).unwrap();
        // The first batch's action failed without stopping the plan; the typing after it went through.
        let second = agent.step(&id, typed_into_nothing(true, &[], "s1a1")).unwrap();
        assert_eq!(ids(&second), ["s1a2"]);
        // At the checkpoint of the typing, the failure of the batch before is still on the record: the send is held.
        let third = agent.step(&id, look_at(false, &["s1a2"])).unwrap();
        assert_eq!(third.number, 2);
        assert!(third.dropped.iter().any(|line| line.starts_with("s1a3 (click") && line.contains("(s1a1)")), "{:?}", third.dropped);
    }

    #[test]
    fn without_a_checker_the_click_that_commits_waits_until_the_model_has_seen_the_typing_before_it() {
        let (model, seen) = Replying::new(PLAN);
        let agent = Agent::new(Config::default(), model);
        let id = agent.start(task(), Profile::default());
        let first = agent.step(&id, look_at(false, &[])).unwrap();
        assert_eq!(ids(&first), ["s1a1", "s1a2"]);
        assert!(first.dropped.iter().any(|line| line.starts_with("1 action not sent: a click that commits")), "{:?}", first.dropped);
        let second = agent.step(&id, look_at(true, &["s1a1", "s1a2"])).unwrap();
        assert_eq!(second.number, 2, "the model looks before the send");
        let seen = seen.lock().unwrap();
        assert!(seen[1].contains("You planned 3 actions: 2 ran. The click that commits did not"), "{}", seen[1]);
    }

    /// A decider that fails whenever it is asked, and counts how often it was.
    struct Failing(Arc<Mutex<usize>>);

    impl crate::ports::Decider for Failing {
        fn decide(&self, _decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, crate::ports::Error> {
            *self.0.lock().unwrap() += 1;
            Err(crate::ports::Error::new(crate::ports::ErrorKind::Other, "the decision model is away"))
        }
        fn name(&self) -> &str {
            "failing"
        }
    }

    /// A decider that answers whether the screen matches as `map` when the state it is shown is text only and as `picture`
    /// when the state holds a picture, says no to the rest, and notes how many pictures each of its calls was shown.
    struct ByPicture {
        map: f64,
        picture: f64,
        calls: Arc<Mutex<Vec<usize>>>,
    }

    impl crate::ports::Decider for ByPicture {
        fn decide(&self, decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, crate::ports::Error> {
            let pictures = decision.state.iter().filter(|part| matches!(part, Part::Image(_))).count();
            self.calls.lock().unwrap().push(pictures);
            let matches = if pictures > 0 { self.picture } else { self.map };
            let answers = decision
                .questions
                .keys()
                .map(|key| (key.clone(), crate::ports::Answer { probability: Some(if key.as_str() == ASK_MATCHES { matches } else { 0.0 }), ..Default::default() }))
                .collect();
            Ok(crate::ports::Verdicts { answers, ..Default::default() })
        }
        fn name(&self) -> &str {
            "by-picture"
        }
    }

    /// A hybrid task: the model reads the page map, and the screenshot is there for what the map misses.
    fn hybrid() -> Task {
        let mut task = task();
        task.mode = crate::task::Mode::Hybrid;
        task
    }

    /// A task whose model reads the page map and has no picture beside it.
    fn dom() -> Task {
        let mut task = task();
        task.mode = crate::task::Mode::Dom;
        task
    }

    /// A look at a code in eight boxes with no label, each 8 by 10 pixels on an 80 by 60 screen; `typed` says
    /// what the first boxes hold, `focused` which has the keyboard according to the map.
    fn code(typed: &str, focused: Option<usize>, done: &[&str]) -> Observation {
        let mut obs = look_at(true, done);
        obs.page = Some(crate::page::PageMap {
            nodes: (0..8)
                .map(|i| crate::page::PageNode {
                    id: 1 + i as u32,
                    role: "textbox".into(),
                    value: typed.chars().nth(i).map(String::from).unwrap_or_default(),
                    states: if focused == Some(i) { vec!["focused".into()] } else { vec![] },
                    x: 2.0 + 9.0 * i as f64,
                    y: 20.0,
                    w: 8.0,
                    h: 10.0,
                    ..Default::default()
                })
                .collect(),
        });
        obs
    }

    /// The model clicks the second box and types its character: the checks are in the harness's short form.
    const CODE_PLAN: &str = r#"{"status":"working","message":"Typing the code.","actions":[
            {"kind":"click","target":2,"check":"[2] focused"},
            {"kind":"type","text":"R","secret":true,"check":"[2] value=\"R\""}]}"#;

    #[test]
    fn a_check_in_the_short_form_is_read_by_the_decision_model_with_what_the_map_holds_beside_it() {
        let (model, seen) = Replying::new(CODE_PLAN);
        let (decider, questions, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let id = agent.start(hybrid(), Profile::default());
        let first = agent.step(&id, code("", None, &[])).unwrap();
        assert_eq!(ids(&first), ["s1a1"]);
        // The check was bound to the box by its place among the eight alike.
        assert_eq!(first.actions[0].check, "[textbox \"\" #2] focused");
        // The map does not say box 2 is focused. The harness does not take that for an answer: the decision model is asked, and
        // is shown what the map holds of the box as evidence.
        let second = agent.step(&id, code("", None, &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"], "the decision model says yes: the typing goes out, no model asked");
        assert_eq!(second.number, 1);
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (pictures, state) = states.lock().unwrap()[0].clone();
        assert_eq!(pictures, 0, "the map was enough for the decision model: no picture was shown");
        assert!(state.contains("The page map lists textbox \"\", with no state"), "{state}");
        let asked = questions.lock().unwrap().join("\n");
        assert!(asked.contains("the text box with no label, the second of several alike has the keyboard focus"), "{asked}");
        // The check on what was typed is asked as well, and the plan being spent, the model looks.
        let third = agent.step(&id, code("R", Some(1), &["s1a2"])).unwrap();
        assert_eq!(third.number, 2);
        assert_eq!(states.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_map_that_does_not_settle_it_leaves_the_picture_to_say_so_in_hybrid_mode_only() {
        let (model, seen) = Replying::new(CODE_PLAN);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let agent = Agent::new(Config::default(), model).with_decider(Box::new(ByPicture { map: 0.4, picture: 1.0, calls: calls.clone() }));
        let id = agent.start(hybrid(), Profile::default());
        agent.step(&id, code("", None, &[])).unwrap();
        let second = agent.step(&id, code("", None, &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"], "the picture shows it: the typing goes out");
        assert_eq!(*calls.lock().unwrap(), vec![0, 1], "the map was put to the decision model first, then the picture");
        // The model is told, with its next look, that this control does not show its state in the map.
        let third = agent.step(&id, code("R", Some(1), &["s1a2"])).unwrap();
        assert_eq!(third.number, 2);
        assert!(seen.lock().unwrap()[1].contains("does not show its state in the map. Trust the screen for it, not the map."), "{}", seen.lock().unwrap()[1]);
        // A run whose model reads the map with no picture beside it has no picture to ask: its decision model's doubt stands,
        // and the typing, which goes where the keyboard is, is not sent past it.
        let (model, seen) = Replying::new(CODE_PLAN);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let agent = Agent::new(Config::default(), model).with_decider(Box::new(ByPicture { map: 0.4, picture: 1.0, calls: calls.clone() }));
        let id = agent.start(dom(), Profile::default());
        agent.step(&id, code("", None, &[])).unwrap();
        let second = agent.step(&id, code("", None, &["s1a1"])).unwrap();
        assert_eq!(second.number, 2, "the model looks");
        assert_eq!(*calls.lock().unwrap(), vec![0]);
        assert!(seen.lock().unwrap()[1].contains("could not tell"), "{}", seen.lock().unwrap()[1]);
    }

    #[test]
    fn a_decision_model_that_denies_it_gives_the_plan_up_and_says_so() {
        let (model, seen) = Replying::new(CODE_PLAN);
        let (decider, _, _) = Asked::recording(&[(ASK_MATCHES, 0.0), (ASK_CONTRADICTED, 0.95)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let id = agent.start(hybrid(), Profile::default());
        agent.step(&id, code("", None, &[])).unwrap();
        // The map does not say the box is focused, and neither does the decision model: it is told so, whatever the map holds.
        let second = agent.step(&id, code("", Some(1), &["s1a1"])).unwrap();
        assert_eq!(second.number, 2, "the model looks");
        let seen = seen.lock().unwrap();
        assert!(seen[1].contains("The checker did not confirm the screen showed what you expected ([textbox \"\" #2] focused): the screen shows otherwise (0.95 against, 0.00 for)"), "{}", seen[1]);
        assert!(second.dropped.iter().any(|line| line.starts_with("s1a2 (type") && line.contains("not sent")), "{:?}", second.dropped);
    }

    #[test]
    fn a_decision_model_that_cannot_be_asked_ends_the_checks_and_the_model_looks() {
        let (model, seen) = Replying::new(CODE_PLAN);
        let asked = Arc::new(Mutex::new(0));
        let agent = Agent::new(Config::default(), model).with_decider(Box::new(Failing(asked.clone())));
        let id = agent.start(hybrid(), Profile::default());
        agent.step(&id, code("", None, &[])).unwrap();
        let second = agent.step(&id, code("", Some(1), &["s1a1"])).unwrap();
        assert_eq!(second.number, 2);
        assert_eq!(*asked.lock().unwrap(), 1, "asked once, and not again this run");
        assert!(seen.lock().unwrap()[1].contains("The screen could not be checked"), "{}", seen.lock().unwrap()[1]);
        assert!(agent.session(&id).unwrap().lock().unwrap().checks_off);
    }

    #[test]
    fn what_a_password_box_holds_is_never_asked_because_no_map_and_no_screen_shows_it() {
        let passworded = |typed: &str, done: &[&str]| {
            let mut obs = code(typed, None, done);
            for node in obs.page.as_mut().unwrap().nodes.iter_mut() {
                node.kind = "password".into();
            }
            obs
        };
        let (model, _) = Replying::new(CODE_PLAN);
        let (decider, _, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let id = agent.start(hybrid(), Profile::default());
        agent.step(&id, passworded("", &[])).unwrap();
        // That the box has the keyboard is asked; what is typed into it is not.
        let second = agent.step(&id, passworded("", &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"]);
        assert_eq!(states.lock().unwrap().len(), 1);
        let third = agent.step(&id, passworded("", &["s1a2"])).unwrap();
        assert_eq!(third.number, 2, "the plan is spent: the model looks");
        assert_eq!(states.lock().unwrap().len(), 1, "the typed value of a password box was not asked about");
    }

    /// The model fills the first two boxes of the code, each with its check, and sends.
    const FILLS_PLAN: &str = r#"{"status":"working","message":"Typing the code.","actions":[
            {"kind":"click","target":1,"check":"[1] focused"},
            {"kind":"type","text":"w","secret":true,"check":"[1] value=\"w\""},
            {"kind":"click","target":2,"check":"[2] focused"},
            {"kind":"type","text":"1","secret":true,"check":"[2] value=\"1\""},
            {"kind":"click","target":8,"label":"Send","commit":"send","check":"exists \"Thank you\""}]}"#;

    #[test]
    fn the_fields_of_a_batch_are_put_to_the_decision_model_together_and_a_no_says_every_field_is_to_be_read() {
        // The batch of fields is checked as one sentence: the boxes' values, not that each was focused in turn.
        let (model, _) = Replying::new(FILLS_PLAN);
        let (decider, questions, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let id = agent.start(hybrid(), Profile::default());
        let first = agent.step(&id, code("", None, &[])).unwrap();
        assert_eq!(ids(&first), ["s1a1", "s1a2", "s1a3", "s1a4"]);
        // The decision model says yes to both boxes in one call, and the next batch, the send, goes out.
        let second = agent.step(&id, code("w1", Some(1), &["s1a1", "s1a2", "s1a3", "s1a4"])).unwrap();
        assert_eq!(ids(&second), ["s1a5"], "{:?}", second.dropped);
        assert_eq!(second.number, 1);
        assert_eq!(states.lock().unwrap().len(), 1, "one call for both boxes");
        let asked = questions.lock().unwrap().join("\n");
        assert!(asked.contains("shows \"w\" as its value") && asked.contains("shows \"1\" as its value"), "{asked}");
        // The decision model says no: the model reads the whole screen and puts every wrong or empty field right.
        let (model, seen) = Replying::new(FILLS_PLAN);
        let (decider, _, _) = Asked::recording(&[(ASK_MATCHES, 0.0), (ASK_CONTRADICTED, 0.95)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let id = agent.start(hybrid(), Profile::default());
        agent.step(&id, code("", None, &[])).unwrap();
        let wrong = agent.step(&id, code("wX", Some(1), &["s1a1", "s1a2", "s1a3", "s1a4"])).unwrap();
        assert_eq!(wrong.number, 2);
        assert!(seen.lock().unwrap()[1].contains("Look at every field on this screen now"), "{}", seen.lock().unwrap()[1]);
    }

    /// A look that carries a page map with one radio, checked or not.
    fn mapped(checked: bool, done: &[&str]) -> Observation {
        let mut obs = look_at(true, done);
        obs.page = Some(crate::page::PageMap {
            nodes: vec![crate::page::PageNode { id: 1, role: "radio".into(), name: "Work".into(), x: 10.0, y: 10.0, w: 12.0, h: 12.0, states: if checked { vec!["checked".into()] } else { vec![] }, ..Default::default() }],
        });
        obs
    }

    #[test]
    fn a_check_the_page_map_could_answer_is_still_put_to_the_decision_model() {
        let plan = r#"{"status":"working","message":"Choosing.","actions":[
            {"kind":"click","target":1,"check":"[1] checked"},
            {"kind":"click","x":10,"y":50,"label":"Continue","check":"url~=\"/next\""}]}"#;
        let (model, _) = Replying::new(plan);
        let (decider, questions, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let id = agent.start(task(), Profile::default());
        let first = agent.step(&id, mapped(false, &[])).unwrap();
        assert_eq!(ids(&first), ["s1a1"]);
        // The target gave the click its point and the check was bound to the node's name.
        assert_eq!(first.actions[0].target.as_ref().map(|t| t.name.as_str()), Some("Work"));
        assert_eq!(first.actions[0].point().map(|p| (p.x, p.y)), Some((16.0, 16.0)));
        // The next look's map lists the radio as checked: that is evidence for the decision model, which is asked.
        let second = agent.step(&id, mapped(true, &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"]);
        assert_eq!(second.number, 1);
        let (_, state) = states.lock().unwrap()[0].clone();
        assert!(state.contains("The page map lists radio \"Work\", states checked"), "{state}");
        assert!(questions.lock().unwrap().join("\n").contains("the radio labelled \"Work\" is checked"), "{}", questions.lock().unwrap().join("\n"));
        // And when the decision model says the radio is not, the model looks, told so.
        let (model, seen) = Replying::new(plan);
        let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 0.0), (ASK_CONTRADICTED, 0.95)]));
        let id = agent.start(task(), Profile::default());
        agent.step(&id, mapped(false, &[])).unwrap();
        let second = agent.step(&id, mapped(true, &["s1a1"])).unwrap();
        assert_eq!(second.number, 2);
        assert!(seen.lock().unwrap()[1].contains("The checker did not confirm the screen showed what you expected"), "{}", seen.lock().unwrap()[1]);
    }

    #[test]
    fn the_question_whether_the_page_is_blocked_does_not_take_a_box_for_a_sent_code_for_a_wall() {
        // A recorded page said "enter the 8-character code to confirm you're a human" beside the boxes, and the
        // checker answered 0.77 to 0.99 that something was in the way of a screen it also said matched.
        let (decider, questions, _) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
        look(decider.as_ref(), "", Some("map"), "", "the code boxes show w1RZ").unwrap();
        let asked = questions.lock().unwrap().join("\n");
        assert!(asked.contains("a CAPTCHA") && asked.contains("a box asking for a code the person was sent") && asked.contains("not a wall"), "{asked}");
    }

    #[test]
    fn a_clean_match_continues_and_doubt_looks() {
        let t = Thresholds::default();
        assert_eq!(judge(Verdict { matches: 0.95, contradicted: 0.0, blocked: 0.0, loading: 0.0 }, &t, 0), Outcome::Continue);
        assert_eq!(judge(Verdict { matches: 0.1, contradicted: 0.0, blocked: 0.0, loading: 0.9 }, &t, 0), Outcome::Wait);
        // Too many waits already: look instead.
        assert!(matches!(judge(Verdict { matches: 0.1, contradicted: 0.0, blocked: 0.0, loading: 0.9 }, &t, 4), Outcome::Look(_)));
        assert!(matches!(judge(Verdict { matches: 0.1, contradicted: 0.0, blocked: 0.9, loading: 0.0 }, &t, 0), Outcome::Look(_)));
        assert!(matches!(judge(Verdict { matches: 0.1, contradicted: 0.9, blocked: 0.0, loading: 0.0 }, &t, 0), Outcome::Look(_)));
        assert!(matches!(judge(Verdict { matches: 0.1, contradicted: 0.1, blocked: 0.0, loading: 0.0 }, &t, 0), Outcome::Unsure(_)));
    }

    /// A look at the eight boxes whose screenshot differs from the look before when `changed` flips.
    fn boxes(changed: bool, done: &[&str]) -> Observation {
        let mut obs = look_at(changed, done);
        obs.page = code("", None, &[]).page;
        obs
    }

    /// Checks only the decision model can make (the model's own words), and batches that can be taken back.
    const PROSE_PLAN: &str = r#"{"status":"working","message":"Clicking.","actions":[
            {"kind":"click","target":2,"check":"the second box is highlighted"},
            {"kind":"click","target":3,"check":"the third box is highlighted"},
            {"kind":"click","target":4,"check":"the fourth box is highlighted"}]}"#;

    /// The same, but the second batch types.
    const PROSE_TYPES_PLAN: &str = r#"{"status":"working","message":"Typing.","actions":[
            {"kind":"click","target":2,"check":"the second box is highlighted"},
            {"kind":"type","text":"R","secret":true,"check":"the second box shows R"}]}"#;

    /// The same, but the second batch is the click that sends.
    const PROSE_SEND_PLAN: &str = r#"{"status":"working","message":"Sending.","actions":[
            {"kind":"click","target":2,"check":"the second box is highlighted"},
            {"kind":"click","target":3,"commit":"send","check":"a thank-you"}]}"#;

    #[test]
    fn a_check_runs_beside_the_next_batch_when_that_batch_can_be_taken_back() {
        let (model, seen) = Replying::new(PROSE_PLAN);
        let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 1.0)]));
        let id = agent.start(hybrid(), Profile::default());
        let first = agent.step(&id, boxes(false, &[])).unwrap();
        assert_eq!(ids(&first), ["s1a1"]);
        // The next batch goes out at once and the check of the screen is still being made.
        let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"], "the next click goes out, no model asked");
        assert_eq!(second.number, 1);
        assert!(agent.session(&id).unwrap().lock().unwrap().pending_check.is_some(), "the check is made on a thread of its own");
        // At the next look the answer is taken in, a yes, and the plan goes on without the model.
        let third = agent.step(&id, boxes(false, &["s1a2"])).unwrap();
        assert_eq!(ids(&third), ["s1a3"]);
        assert_eq!(third.number, 1);
        assert_eq!(seen.lock().unwrap().len(), 1, "the driving model was asked once, for the plan");
    }

    #[test]
    fn a_batch_that_types_waits_for_the_check_before_it() {
        // Typing goes where the keyboard is: a click that did not put it there is found out before the typing, not after.
        let (model, _) = Replying::new(PROSE_TYPES_PLAN);
        let (decider, _, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let id = agent.start(hybrid(), Profile::default());
        agent.step(&id, boxes(false, &[])).unwrap();
        let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"]);
        assert!(agent.session(&id).unwrap().lock().unwrap().pending_check.is_none(), "nothing is typed ahead of its check");
        assert_eq!(states.lock().unwrap().len(), 1, "the checker was asked and waited for");
    }

    #[test]
    fn a_no_that_comes_after_the_next_batch_ran_gives_up_the_plan_and_says_the_batch_ran() {
        let (model, seen) = Replying::new(PROSE_PLAN);
        let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 0.0), (ASK_CONTRADICTED, 0.95)]));
        let id = agent.start(hybrid(), Profile::default());
        agent.step(&id, boxes(false, &[])).unwrap();
        let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"]);
        let third = agent.step(&id, boxes(false, &["s1a2"])).unwrap();
        assert_eq!(third.number, 2, "the model looks");
        assert!(agent.session(&id).unwrap().lock().unwrap().pending_check.is_none());
        let seen = seen.lock().unwrap();
        assert!(seen[1].contains("The next batch of your plan ran while it was being checked"), "{}", seen[1]);
        assert!(third.dropped.iter().any(|line| line.starts_with("s1a3") && line.contains("not sent")), "{:?}", third.dropped);
    }

    #[test]
    fn a_click_that_sends_waits_for_the_check_before_it() {
        let (model, _) = Replying::new(PROSE_SEND_PLAN);
        let (decider, questions, _) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let id = agent.start(hybrid(), Profile::default());
        agent.step(&id, boxes(false, &[])).unwrap();
        agent.step(&id, boxes(true, &["s1a1"])).unwrap();
        assert!(agent.session(&id).unwrap().lock().unwrap().pending_check.is_none(), "nothing is sent ahead of a click that sends");
        assert!(!questions.lock().unwrap().is_empty(), "the checker was asked and waited for");
    }

    #[test]
    fn a_screen_the_checker_cannot_confirm_holds_back_only_what_cannot_be_taken_back() {
        // Nothing contradicts the screen: the clicks go on, each check waited for once the checker has been unsure.
        let (model, seen) = Replying::new(PROSE_PLAN);
        let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 0.4), (ASK_CONTRADICTED, 0.1)]));
        let id = agent.start(dom(), Profile::default());
        agent.step(&id, boxes(false, &[])).unwrap();
        let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
        assert_eq!(ids(&second), ["s1a2"]);
        let third = agent.step(&id, boxes(false, &["s1a2"])).unwrap();
        assert_eq!(ids(&third), ["s1a3"], "an unsure screen did not stop a click that can be taken back");
        assert_eq!(seen.lock().unwrap().len(), 1, "the driving model was asked once, for the plan");
        // A click that cannot be taken back is not sent past a screen nobody confirmed: the model looks, the plan kept.
        let (model, seen) = Replying::new(PROSE_SEND_PLAN);
        let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 0.4), (ASK_CONTRADICTED, 0.1)]));
        let id = agent.start(dom(), Profile::default());
        agent.step(&id, boxes(false, &[])).unwrap();
        let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
        assert_eq!(second.number, 2);
        assert!(seen.lock().unwrap()[1].contains("could not tell"), "{}", seen.lock().unwrap()[1]);
    }
}
