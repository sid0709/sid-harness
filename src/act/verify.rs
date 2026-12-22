//! Checking what happened without blocking what happens next: a checkpoint after each batch of a
//! plan, so the next batch can run without the driving model looking again.
//!
//! The driving model plans a whole screen at once and says, at the end of each batch it is sure
//! of, what the screen should then show. A decision model (cheap and quick, answering with
//! probabilities and no prose) reads the screenshot after that batch. When the screen matches,
//! the next batch goes out without the driving model; when it does not, or something is in the
//! way, the driving model looks and decides. The driving model is the only one that ever plans
//! or recovers: the checker only says yes or no.

mod fields;
mod plan;
mod replay;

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
    /// Whether that batch had the click that sends the page or goes on, which the page took if the answer is "yes" (`gate::refusal`).
    pub past_click: bool,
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
    Question::yes_no("Is the page blocked by something other than the content itself: a popup, dialog or overlay covering it, a CAPTCHA that covers the page or stands in its place, a sign-in wall, or a page-level error such as 'something went wrong'? A small validation message beside a field does not count, and neither does a box asking for a code the person was sent (an emailed or texted verification code, even one worded 'to confirm you are a human'): entering it is the task, not a wall. Nor does an image challenge that is one field of a form among its others, on the screen or further down the page: it covers nothing.")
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
            Ok((merged(verdict, seen), answered, true))
        }
        Err(_) => Ok((verdict, verdicts, false)),
    }
}

/// The verdict of a check the map did not settle and the picture was asked in the same words: the picture's whole verdict
/// when it is at least as sure the screen shows what was expected; else the map's word on the expectation, with the
/// picture's on what covers the page and on loading, which only the screen shows. The map of Apple's sign-up form ends
/// with the form's image challenge, further down the page, which the checker took for a wall: each checkpoint of the
/// debug relay's run of 2026-12-21 09:30 was 1.00 match and 0.70 in the way from the map, 0.97 and 0.01 from the
/// picture, the map's verdict was kept, and the driving model was called each time to look again.
fn merged(map: Verdict, picture: Verdict) -> Verdict {
    if picture.matches >= map.matches {
        picture
    } else {
        Verdict { blocked: picture.blocked, loading: picture.loading, ..map }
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

/// The actions of a batch whose proof the browser was to bring and did not (an upload whose file control keeps nothing, a pick the
/// control does not show yet), with what they were.
fn unproven_results(s: &Session, results: &[ActionResult]) -> String {
    said_once(results.iter().filter(|result| result.ok && !result.proved).filter_map(|result| {
        let action = s.by_id.get(&result.id).filter(|action| action.needs_proof())?;
        Some(of_a_fill(action).unwrap_or_else(|| format!("{} ({})", action.id, memory::describe(action))))
    }))
}

/// Names the actions that failed, or is empty. An action that only reached no control is not a
/// failure of the batch: the batch went on past it.
fn failed_results(s: &Session, results: &[ActionResult]) -> String {
    said_once(results.iter().filter(|result| !result.ok && !result.unreached).map(|result| {
        s.by_id.get(&result.id).and_then(of_a_fill).unwrap_or_else(|| format!("{} {}", result.id, result.error).trim().to_string())
    }))
}

/// The fill an entry is of, whose own result says which controls it is about (`act::fill::told`).
fn of_a_fill(action: &Action) -> Option<String> {
    action.entry.as_ref().map(|entry| format!("{} (its result names the controls)", entry.of))
}

/// These in a list, each once.
fn said_once(said: impl Iterator<Item = String>) -> String {
    let mut out: Vec<String> = Vec::new();
    for one in said {
        if !out.contains(&one) {
            out.push(one);
        }
    }
    out.join("; ")
}

#[cfg(test)]
mod tests;
