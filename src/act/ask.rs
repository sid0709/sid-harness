//! The one place the decision model (Jev) is put the questions about what words mean, and the log of its own that each
//! question and each decision of the harness that changes a run's path leaves.
//!
//! The harness decides nothing about what a page, a model or a person meant by comparing words: not an equal, not a
//! contains, not a list of words, not a pattern. The decision model answers each such question with a probability, and
//! the text is only ever searched to find lines to show it (`docs/accuracy-plan.md`, principle P1). Every question and
//! every answer is written, when it happens, to the run's `checks.jsonl` with the rule that asked it and what it was
//! given, so a decision that went wrong is read with the evidence it was made on. What the harness decided that
//! changed the run's path (an action not sent, a "done" sent back, a stop held, a check's outcome) goes to
//! `events.jsonl`, each with a code.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use serde_json::{Value, json};

use crate::model::LabelResolver;
use crate::page::{PageMap, PageNode};
use crate::ports::{Decider, Decision, Error, Part, Question, Verdicts};
use crate::run::Agent;
use crate::session::Session;
use crate::trace::Tracer;

/// The most characters of a question, or of a part of a state, that a line of the log keeps.
const LOG_CHARS: usize = 400;

/// The stream of the questions put to the decision model.
pub const STREAM_CHECKS: &str = "checks.jsonl";
/// The stream of what the harness decided that changed a run's path.
pub const STREAM_EVENTS: &str = "events.jsonl";
/// The stream of the state of each picture taken (`frames.jsonl`).
pub const STREAM_FRAMES: &str = "frames.jsonl";
/// The stream of where time went that was not the model's thinking (`stalls.jsonl`).
pub const STREAM_STALLS: &str = "stalls.jsonl";
/// The stream of the pages the browser held a look for, or that drew nothing (`loads.jsonl`).
pub const STREAM_LOADS: &str = "loads.jsonl";

/// Where the questions asked at one look of a run are written, and whose they are.
#[derive(Clone, Debug)]
pub struct AskLog {
    pub tracer: Tracer,
    pub id: String,
    pub seq: u32,
    pub step: u32,
}

/// The decision model, with a line written for each question put to it.
pub struct Logged {
    inner: Arc<dyn Decider + Send + Sync>,
    log: Option<AskLog>,
}

impl Logged {
    pub fn new(inner: Arc<dyn Decider + Send + Sync>, log: Option<AskLog>) -> Self {
        Logged { inner, log }
    }
}

impl Decider for Logged {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let Some(log) = &self.log else { return self.inner.decide(decision) };
        let mut line = describe(&decision);
        let started = Instant::now();
        let result = self.inner.decide(decision);
        line["id"] = json!(log.id);
        line["seq"] = json!(log.seq);
        line["step"] = json!(log.step);
        line["waitedMs"] = json!(started.elapsed().as_millis() as u64);
        match &result {
            Ok(verdicts) => {
                line["model"] = json!(verdicts.model);
                line["answers"] = serde_json::to_value(&verdicts.answers).unwrap_or(Value::Null);
                line["latencyMs"] = json!(verdicts.latency.as_millis() as u64);
                line["attempts"] = json!(verdicts.attempts);
                line["cost"] = json!(verdicts.usage.cost);
            }
            Err(error) => {
                line["model"] = json!(self.inner.name());
                line["error"] = json!(error.to_string());
            }
        }
        let _ = log.tracer.append(&log.id, STREAM_CHECKS, &line);
        result
    }

    fn name(&self) -> &str {
        self.inner.name()
    }
}

/// What a decision asks, as a line of the log: the rule, each question's words, and each part of the state clipped (a
/// picture is only marked).
fn describe(decision: &Decision) -> Value {
    let questions: serde_json::Map<String, Value> = decision.questions.iter().map(|(key, question)| (key.clone(), Value::String(clip(&question.instructions, LOG_CHARS)))).collect();
    let mut chars = 0usize;
    let mut images = 0usize;
    let mut state = Vec::new();
    for part in &decision.state {
        match part {
            Part::Text(text) => {
                chars += text.chars().count();
                state.push(json!({"text": clip(text, LOG_CHARS)}));
            }
            Part::Image(_) => {
                images += 1;
                state.push(json!({"image": true}));
            }
        }
    }
    json!({"rule": decision.rule, "questions": questions, "state": state, "stateChars": chars, "images": images})
}

/// How sure the decision model must be that another control than the numbered one is the one a label names, for the click
/// to go to it.
pub const LABEL_REDIRECT_AT: f64 = 0.7;
/// The key the answer to the question which control a label names comes back under.
const ASK_WHICH: &str = "which";
/// The key of the numbered control among the options.
const OPTION_NUMBERED: &str = "numbered";

/// Puts to the decision model which control an action's label names, when the label does not fit the control its number
/// points at (`model::check_actions`). The words of the label only find the controls to put to it.
pub struct LabelAsker {
    decider: Arc<dyn Decider + Send + Sync>,
    /// How many labels were put to the decision model for the plan being checked.
    asked: std::cell::Cell<usize>,
}

/// The most labels of one plan put to the decision model: each is a second's wait, and a plan whose labels all differ from their numbers is
/// one where the numbers are as likely to be right as the words. The rest keep their numbers.
const MAX_LABEL_ASKS_PER_PLAN: usize = 3;

impl LabelAsker {
    pub fn new(decider: Arc<dyn Decider + Send + Sync>) -> Self {
        LabelAsker { decider, asked: std::cell::Cell::new(0) }
    }
}

impl LabelResolver for LabelAsker {
    fn which(&self, label: &str, numbered: &PageNode, candidates: &[&PageNode], page: &PageMap) -> Option<u32> {
        if self.asked.get() >= MAX_LABEL_ASKS_PER_PLAN {
            return None;
        }
        self.asked.set(self.asked.get() + 1);
        let describe = |node: &PageNode| {
            let section = page.identity(node.id).map(|(_, identity)| identity.section).filter(|section| !section.is_empty());
            match section {
                Some(section) => format!("{} {:?} in {:?}", node.role, node.name, section),
                None => format!("{} {:?}", node.role, node.name),
            }
        };
        let mut options = BTreeMap::new();
        options.insert(OPTION_NUMBERED.to_string(), format!("the control the number points at: {}", describe(numbered)));
        for node in candidates {
            options.insert(format!("n{}", node.id), describe(node));
        }
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_WHICH.to_string(),
            Question::choice(
                format!("A helper wrote an action on a web page with the label {label:?} and the number of a control. The number is easily one off, and the label is what the helper read on the page. Which control does the action mean?"),
                options,
            ),
        );
        let state = vec![Part::Text(format!("The controls on a web page that the label {label:?} may mean, as the page's map lists them.")), Part::Text(page_lines(page, numbered, candidates))];
        let verdicts = self.decider.decide(Decision { state, questions, rule: "label" }).ok()?;
        let answer = verdicts.answers.get(ASK_WHICH)?;
        let chosen = answer.choice.as_deref()?;
        if chosen == OPTION_NUMBERED {
            return None;
        }
        // A provider that gives no probability for the option it picked is taken at its pick.
        let sure = answer.probabilities.get(chosen).copied().unwrap_or(1.0);
        if sure < LABEL_REDIRECT_AT {
            return None;
        }
        chosen.strip_prefix('n')?.parse::<u32>().ok().filter(|id| candidates.iter().any(|node| node.id == *id))
    }
}

/// The map lines of the controls put to the decision model, each with the line before it and the line after it in the map,
/// so that it reads what stands beside each.
fn page_lines(page: &PageMap, numbered: &PageNode, candidates: &[&PageNode]) -> String {
    let mut out = String::new();
    let mut shown: Vec<u32> = Vec::new();
    for node in std::iter::once(numbered).chain(candidates.iter().copied()) {
        let Some(at) = page.nodes.iter().position(|other| other.id == node.id) else { continue };
        for near in at.saturating_sub(1)..=(at + 1).min(page.nodes.len() - 1) {
            let other = &page.nodes[near];
            if shown.contains(&other.id) {
                continue;
            }
            shown.push(other.id);
            let value = if other.value.is_empty() { String::new() } else { format!(" value={:?}", other.value) };
            out.push_str(&format!("{}[{}] {:?}{value}\n", other.role, other.id, other.name));
        }
    }
    out
}

/// How sure the decision model must be that a reply is a plain yes for it to allow what was asked: an allow is held to more than a
/// refusal, which costs nothing.
pub const ALLOW_AT: f64 = 0.9;
/// How sure it must be that a reply is a plain no.
pub const DENY_AT: f64 = 0.7;
const ASK_REPLY: &str = "reply";

/// Whether a person's reply to a question that asked leave is a plain yes (`Some(true)`), a plain no (`Some(false)`) or
/// anything else (`None`), as the decision model reads it, in any language. `None` too when it cannot be asked: leave is never
/// taken for a reply that was not read.
pub fn read_permission(decider: &dyn Decider, text: &str) -> Option<bool> {
    let mut options = BTreeMap::new();
    options.insert("yes".to_string(), "a plain yes: the person allows what they were asked about, in a word or a short phrase, in any language".to_string());
    options.insert("no".to_string(), "a plain no: the person refuses what they were asked about, in a word or a short phrase, in any language".to_string());
    options.insert(
        "other".to_string(),
        "anything else: a longer message, a question, a condition or an instruction, a change of subject, or a yes or a no that comes with something else (\"yes, but use the other address\")".to_string(),
    );
    let mut questions = BTreeMap::new();
    questions.insert(ASK_REPLY.to_string(), Question::choice(format!("A person was asked whether an assistant may do something on their behalf, and typed this reply: {text:?}. What is the reply?"), options));
    let state = vec![Part::Text("A person typed a reply to a question that asked leave.".to_string())];
    let verdicts = decider.decide(Decision { state, questions, rule: "permission" }).ok()?;
    let answer = verdicts.answers.get(ASK_REPLY)?;
    let chosen = answer.choice.as_deref()?;
    // A provider that gives no probability for the option it picked is taken at its pick.
    let sure = answer.probabilities.get(chosen).copied().unwrap_or(1.0);
    match chosen {
        "yes" if sure >= ALLOW_AT => Some(true),
        "no" if sure >= DENY_AT => Some(false),
        _ => None,
    }
}

/// How sure the decision model must be that a line of a page says what a quote of the answer's source says.
pub const SUPPORTS_AT: f64 = 0.7;
const ASK_SUPPORTS_PREFIX: &str = "s";
/// How sure the decision model must be that the page makes the task impossible here for good, for a stop for "unavailable" to stand.
pub const CLOSED_FOR_GOOD_AT: f64 = 0.7;
const ASK_CLOSED: &str = "closed";
/// How sure the decision model must be that the page shows an error of the site itself.
pub const SITE_ERROR_AT: f64 = 0.7;
const ASK_SITE_ERROR: &str = "site_error";
/// How sure the decision model must be that a new line or question repeats an earlier one.
pub const SAME_AT: f64 = 0.7;
const ASK_SAME: &str = "same";
/// How sure the decision model must be that the page is still loading (or blank), for the page to be waited for and not shown to the model.
pub const LOADING_AT: f64 = 0.7;
/// Below this, the decision model says what the model reported of the page is not on the page; at or above `AUDIT_CONFLATED_AT` it says the
/// report takes two things that differ in the text for one.
pub const AUDIT_SUPPORTED_BELOW: f64 = 0.25;
pub const AUDIT_CONFLATED_AT: f64 = 0.7;
/// How sure the decision model must be that the lines of a draft found on the page carry everything the answer states.
pub const COVERS_AT: f64 = 0.7;
const ASK_COVERS: &str = "covers";
const ASK_SUPPORTED: &str = "supported";
const ASK_CONFLATED: &str = "conflated";
/// The most bytes of the page map the audit is given; the longest it is waited for at the next look; the most characters of the model's own
/// words a note quotes back.
const AUDIT_TEXT_BYTES: usize = 24_000;
const AUDIT_WAIT_MS: u64 = 2_500;
const AUDIT_QUOTE_CHARS: usize = 240;

/// The check of what the model said it saw against the text of the page, being made on a thread of its own while the plan runs
/// (`Agent::start_audit`), taken in at the next look (`Agent::settle_audit`).
#[derive(Debug)]
pub struct PendingAudit {
    /// What the model said, which a note quotes back.
    pub said: String,
    pub started: std::time::SystemTime,
    pub handle: JoinHandle<Result<(f64, f64, Verdicts), Error>>,
}
/// The most bytes of the page map the question whether the page is loading is given: what is in view and a little beside it (a budget
/// for the question, not a reading of the page).
const LOADING_TEXT_BYTES: usize = 8_000;
const OPTION_CLOSED: &str = "closed";
const OPTION_OFFERS: &str = "offers";
/// The option of "no earlier line answers it".
const OPTION_NEW: &str = "new";
/// The most earlier lines put to the decision model beside a new one.
const MAX_EARLIER_LINES: usize = 60;

/// For each of the `fresh` lines, the place among `kept` followed by `fresh` of the earlier line that answers the same question of
/// the form, when the decision model says one does (`SAME_AT`). One call for all the lines. Nothing for a line when it cannot be asked.
fn same_lines(decider: &dyn Decider, kept: &[String], fresh: &[String]) -> Vec<Option<usize>> {
    let all: Vec<&String> = kept.iter().chain(fresh.iter()).collect();
    let listing: String = all.iter().enumerate().map(|(k, line)| format!("{k}: {line}\n")).collect();
    let mut questions = BTreeMap::new();
    for j in 0..fresh.len() {
        let upto = kept.len() + j;
        let mut options = BTreeMap::new();
        options.insert(OPTION_NEW.to_string(), "a question of the form that no earlier line answers".to_string());
        for k in upto.saturating_sub(MAX_EARLIER_LINES)..upto {
            options.insert(format!("i{k}"), all[k].clone());
        }
        questions.insert(
            format!("{ASK_SAME}{j}"),
            Question::choice(
                format!("Each numbered line says what a helper assumed when it filled in a form: a choice or an answer it took for the person, usually as \"the question: the answer\". Does the line {} answer the same question of the form as an earlier line (worded anew, or with another answer)? Which one?", kept.len() + j),
                options,
            ),
        );
    }
    let mut same = vec![None; fresh.len()];
    if questions.is_empty() {
        return same;
    }
    let state = vec![Part::Text(format!("What a helper assumed while filling in a form, in the order it wrote it:\n{listing}"))];
    let Ok(verdicts) = decider.decide(Decision { state, questions, rule: "assumed" }) else { return same };
    for (j, place) in same.iter_mut().enumerate() {
        let Some(answer) = verdicts.answers.get(&format!("{ASK_SAME}{j}")) else { continue };
        let Some(chosen) = answer.choice.as_deref() else { continue };
        if answer.probabilities.get(chosen).copied().unwrap_or(1.0) < SAME_AT {
            continue;
        }
        *place = chosen.strip_prefix('i').and_then(|k| k.parse::<usize>().ok()).filter(|k| *k < kept.len() + j);
    }
    same
}

/// Asks the decision model whether the page is still loading, or blank, as a person looking at it would say, with what the browser
/// reports of it (`PageLoad::in_words`): the page map as text first, and when that says it may be, the picture too (`picture` is empty
/// outside hybrid mode), whose answer is the last word: a page drawn on a canvas has next to no map and a screen full of words. The
/// picture comes second because it takes three times as long to answer, at every look (1.6 s against 0.5 s). A page the browser says
/// drew nothing has no map to read, so the picture is asked at once: it shows whether the page is blank, or lives in what the
/// browser's word does not cover (a frame of another site). A picture that cannot be asked leaves the answer on the map.
fn ask_loading(decider: &(dyn Decider + Send + Sync), map: &str, picture: &str, load: Option<&crate::observe::PageLoad>) -> Result<(f64, Verdicts), Error> {
    let put = |state: Vec<Part>| -> Result<(f64, Verdicts), Error> {
        let mut questions = BTreeMap::new();
        questions.insert(crate::verify::ASK_LOADING.to_string(), crate::verify::loading_question());
        let verdicts = decider.decide(Decision { state, questions, rule: "page_loading" })?;
        let loading = verdicts.yes(crate::verify::ASK_LOADING).ok_or_else(|| Error::new(crate::ports::ErrorKind::Other, "the decision model gave no answer to \"loading\""))?;
        Ok((loading, verdicts))
    };
    let reported = load.map(crate::observe::PageLoad::in_words).unwrap_or_default();
    let shot = || put(vec![Part::Text(format!("A screenshot of a web page the browser is on.{reported}")), Part::Image(picture.to_string())]);
    if !picture.is_empty() && load.is_some_and(|load| !load.drawn) {
        return shot();
    }
    let (loading, verdicts) = put(vec![Part::Text(format!("The map of a web page the browser is on, as the browser itself reports it: one line per control, heading or text, with its live state; what is on the screen now first. Read it as you would a screenshot.\n{map}{reported}"))])?;
    if picture.is_empty() || loading < LOADING_AT {
        return Ok((loading, verdicts));
    }
    match shot() {
        Ok((seen, mut answered)) => {
            answered.usage.add(verdicts.usage);
            answered.latency += verdicts.latency;
            answered.attempts += verdicts.attempts;
            Ok((seen, answered))
        }
        Err(_) => Ok((loading, verdicts)),
    }
}

/// Puts what the model said it saw on a look to the decision model, with the text of the page it was looking at and what it had noted before:
/// how sure it is that what the model reports of the page is on the page, and how sure that it takes two things for one that the text shows
/// to differ (the same surname for the same person, a similar title for the same paper). Both come back, with the verdicts, for the log.
fn ask_audit(decider: &(dyn Decider + Send + Sync), map: &str, earlier: &str, said: &str) -> Result<(f64, f64, Verdicts), Error> {
    let mut questions = BTreeMap::new();
    questions.insert(
        ASK_SUPPORTED.to_string(),
        Question::yes_no("Is what the helper says it observed true of the page text? Judge only what it says the page shows (names, numbers, dates, titles, what is on the screen), not its plans or what it concluded from other pages. It is true only if the page shows each name, figure and date as the helper wrote it: a different initial, spelling, figure or date is not the same."),
    );
    questions.insert(
        ASK_CONFLATED.to_string(),
        Question::yes_no("Does what the helper says it observed treat two things as one that the page text or the helper's earlier notes show to differ: the same person (a different first name or initial, a different title, employer or place), the same paper, product, place or company (a different title, year, name or number)? A shared surname or a similar title alone does not make them the same. Answer yes only when the text shows the difference."),
    );
    let earlier = if earlier.trim().is_empty() { "(none)" } else { earlier.trim() };
    let state = vec![Part::Text(format!(
        "A helper is doing a task in a web browser. Below are the text of the page it is on, as the browser reports it (what is on the screen now first), what the helper had noted before this look, and what it says it observed on this look.\n\nTHE PAGE:\n{map}\n\nTHE HELPER'S EARLIER NOTES:\n{earlier}\n\nWHAT THE HELPER SAYS IT OBSERVED:\n{said}"
    ))];
    let verdicts = decider.decide(Decision { state, questions, rule: "audit" })?;
    let supported = verdicts.yes(ASK_SUPPORTED).ok_or_else(|| Error::new(crate::ports::ErrorKind::Other, "the decision model gave no answer to \"supported\""))?;
    let conflated = verdicts.yes(ASK_CONFLATED).unwrap_or(0.0);
    Ok((supported, conflated, verdicts))
}

/// The text cut to at most `max` characters, with an ellipsis when it was cut.
pub fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}

impl Agent {
    /// For each quote of an answer's source that has candidate lines (`evidence::locate`), how sure the decision model is that one of
    /// them says what the quote says (the same fact or figure, allowing for a shortened or reworded form, but not another). One call for
    /// all the quotes. The places of the quotes that were not put to it, and all of them when it cannot be asked, are missing from the
    /// answer.
    pub(crate) fn source_supported(&self, s: &Session, quotes: &[String], found: &[Vec<crate::evidence::Located>]) -> BTreeMap<usize, f64> {
        let mut sure = BTreeMap::new();
        let Some(decider) = self.decider_for(s) else { return sure };
        let mut listing = String::new();
        let mut questions = BTreeMap::new();
        for (j, quote) in quotes.iter().enumerate() {
            if found.get(j).is_none_or(|lines| lines.is_empty()) {
                continue;
            }
            listing.push_str(&format!("Quote {}: {quote:?}\n", j + 1));
            for line in &found[j] {
                listing.push_str(&format!("  - on {}: {}\n", line.url, line.line));
            }
            questions.insert(
                format!("{ASK_SUPPORTS_PREFIX}{j}"),
                Question::yes_no(format!("Does a page line listed under quote {} say what the quote says: the same fact or figure, allowing for a shortened or reworded form, but not a different one?", j + 1)),
            );
        }
        if questions.is_empty() {
            return sure;
        }
        let state = vec![Part::Text(format!("Lines a helper quoted as the source of its answer, each with the lines of the pages it saw that share words with it (a line is shown with the lines beside it on the page):\n{listing}"))];
        if let Ok(verdicts) = decider.decide(Decision { state, questions, rule: "supports" }) {
            for j in 0..quotes.len() {
                if let Some(p) = verdicts.yes(&format!("{ASK_SUPPORTS_PREFIX}{j}")) {
                    sure.insert(j, p);
                }
            }
        }
        sure
    }

    /// How sure the decision model is that the task is closed to the run for good on this page (the service is closed or offline, the
    /// page or item is gone, access is refused, this is the wrong site), as against a page that still offers something to try toward it.
    /// `None` when it cannot be asked.
    pub(crate) fn closed_for_good(&self, s: &Session, obs: &crate::observe::Observation, reply: &crate::model::Reply) -> Option<f64> {
        let decider = self.decider_for(s)?;
        let mut options = BTreeMap::new();
        options.insert(
            OPTION_CLOSED.to_string(),
            "closed: the page makes clear the task cannot be done here at all (the service is closed or offline, the page or the item is gone, access is refused for good, or this is the wrong site)".to_string(),
        );
        options.insert(
            OPTION_OFFERS.to_string(),
            "offers: the page still offers something to try toward the task (other dates or options, a search or a filter, controls not yet used, another route on the same site, or part of what was asked)".to_string(),
        );
        let mut questions = BTreeMap::new();
        questions.insert(ASK_CLOSED.to_string(), Question::choice("Is the task closed to the helper on this page for good, or does the page still offer something to try?", options));
        let problem = reply.stop.as_ref().map(|stop| stop.problem.trim().to_string()).unwrap_or_default();
        let mut state = vec![Part::Text(format!("A helper doing this task in a web browser: {:?}. It asks to stop because the task cannot be done here: {problem:?}.", s.task.goal))];
        state.extend(crate::gate::page_state(obs, s.task.dom_mode(), s.task.hybrid()));
        let verdicts = decider.decide(Decision { state, questions, rule: "unavailable" }).ok()?;
        let answer = verdicts.answers.get(ASK_CLOSED)?;
        let chosen = answer.choice.as_deref()?;
        let sure = answer.probabilities.get(chosen).copied().unwrap_or(1.0);
        Some(if chosen == OPTION_CLOSED { sure } else { 1.0 - sure })
    }

    /// Whether the page shows an error the site reports of itself (a failed request, an error code, "something went wrong"), as
    /// against a message that an answer of the person's is missing or wrong, as the decision model reads it. `false` when it cannot
    /// be asked.
    pub(crate) fn shows_site_error(&self, s: &Session, obs: &crate::observe::Observation) -> bool {
        let Some(decider) = self.decider_for(s) else { return false };
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_SITE_ERROR.to_string(),
            Question::yes_no("Does the page show an error that the site itself reports: a failed request, an error code, \"something went wrong\", \"try again later\"? A message that an answer is missing or wrong (a field marked invalid, text beside a field asking for something) is not one."),
        );
        match decider.decide(Decision { state: crate::gate::page_state(obs, s.task.dom_mode(), s.task.hybrid()), questions, rule: "site_error" }) {
            Ok(verdicts) => verdicts.yes(ASK_SITE_ERROR).is_some_and(|p| p >= SITE_ERROR_AT),
            Err(_) => false,
        }
    }

    /// Whether the decision model reads a question the model is about to ask the person as one already asked (`s.questions`): the
    /// same thing worded anew, or the same detail of theirs. `false` when nothing was asked yet, and when it cannot be asked: a
    /// question is then asked, not swallowed.
    pub(crate) fn asked_before(&self, s: &Session, text: &str, about: &str) -> bool {
        if s.questions.is_empty() {
            return false;
        }
        let Some(decider) = self.decider_for(s) else { return false };
        let listing: String = s.questions.iter().map(|q| if q.about.is_empty() { format!("- {}\n", q.text) } else { format!("- {} (their {})\n", q.text, q.about) }).collect();
        let now = if about.is_empty() { text.to_string() } else { format!("{text} (their {about})") };
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_SAME.to_string(),
            Question::yes_no(format!("Is the new question asking for the same thing as one of the questions already asked: the same fact, choice or detail of the person, even in other words? Another question that merely shares a few words is not the same. The new question: {now}")),
        );
        let state = vec![Part::Text(format!("Questions a helper already asked a person:\n{listing}"))];
        match decider.decide(Decision { state, questions, rule: "same_question" }) {
            Ok(verdicts) => verdicts.yes(ASK_SAME).is_some_and(|p| p >= SAME_AT),
            Err(_) => false,
        }
    }

    /// Keeps what the model says it assumed on a step. The model writes a choice again, worded anew, each time it plans the field: a run of
    /// 2026-10-29 listed 20 lines for 11 choices, the phone type four times, and the person reads the list to put right what the run got
    /// wrong. During the run the lines are kept as they come (up to `MAX_ASSUMED`); when the run ends, the decision model says once which
    /// lines answer the same question of the form, and a line about a question already kept takes its place, as its latest word. With none
    /// wired in, every line is kept.
    pub(crate) fn note_assumed(&self, s: &mut Session, lines: &[String], ending: bool) {
        let fresh: Vec<String> = lines.iter().map(|line| line.trim().to_string()).filter(|line| !line.is_empty()).collect();
        if !ending {
            for line in fresh {
                if s.assumed.len() < crate::report::MAX_ASSUMED {
                    s.assumed.push(line);
                }
            }
            return;
        }
        let all: Vec<String> = std::mem::take(&mut s.assumed).into_iter().chain(fresh).collect();
        let same = match (all.len() > 1).then(|| self.decider_for(s)).flatten() {
            Some(decider) => same_lines(decider.as_ref(), &[], &all),
            None => vec![None; all.len()],
        };
        // Where each line sits among the kept ones, once it has taken a place or been added.
        let mut at: Vec<Option<usize>> = Vec::new();
        for (j, line) in all.iter().enumerate() {
            let place = same[j].and_then(|k| at.get(k).copied().flatten());
            match place {
                Some(p) => {
                    s.assumed[p] = line.clone();
                    at.push(Some(p));
                }
                None if s.assumed.len() < crate::report::MAX_ASSUMED => {
                    s.assumed.push(line.clone());
                    at.push(Some(s.assumed.len() - 1));
                }
                None => at.push(None),
            }
        }
    }

    /// What the page made of a draft written from a web search (`lookup::Draft`), as the decision model reads it: each line the draft was read
    /// from is looked for among the page's nodes (`evidence::locate`, a search for the lines that may be the one) and the decision model says
    /// whether a line found says what the quote says (`source_supported`); then, once, whether the lines the page bears out carry everything the
    /// answer states (every figure, name and fact in it). No word of the page is compared with a word of the draft. `None` when it cannot be
    /// asked: the draft is then a lead for the model to check, as when the page differs.
    pub(crate) fn confirm_draft(&self, s: &Session, draft: &crate::lookup::Draft, obs: &crate::observe::Observation, page: &PageMap) -> Option<crate::lookup::Confirmation> {
        let decider = self.decider_for(s)?;
        let seen = vec![crate::evidence::Seen { url: obs.url.clone(), pages: crate::evidence::Pages::Map(page), here: true }];
        let found: Vec<Vec<crate::evidence::Located>> = draft.source.iter().map(|line| crate::evidence::locate(line, &seen)).collect();
        let sure = self.source_supported(s, &draft.source, &found);
        let mut out = crate::lookup::Confirmation::default();
        for (j, line) in draft.source.iter().enumerate() {
            let borne_out = sure.get(&j).is_some_and(|p| *p >= SUPPORTS_AT);
            match found[j].first().and_then(|first| first.node).filter(|_| borne_out) {
                Some(node) => out.held.push((node, line.clone())),
                None => out.missing.push(line.clone()),
            }
        }
        if out.held.is_empty() {
            return Some(out);
        }
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_COVERS.to_string(),
            Question::yes_no("Do the lines found on the page carry everything the answer states: every figure, name and fact in it? A heading or label the page may not have drawn yet does not matter; a figure or fact that none of the lines holds does."),
        );
        let listing: String = out.held.iter().map(|(_, line)| format!("- {line}\n")).collect();
        let state = vec![Part::Text(format!("An answer a helper drafted from a web search: {:?}\n\nThe lines found on the page it was to be confirmed on:\n{listing}", draft.answer))];
        let covered = decider.decide(Decision { state, questions, rule: "draft_covers" }).ok()?.yes(ASK_COVERS).is_some_and(|p| p >= COVERS_AT);
        out.unsupported = !covered;
        Some(out)
    }

    /// Whether the page the look shows is still loading, or blank, as the decision model reads it (`ask_loading`): nothing on the page is
    /// counted. `None` when it cannot be asked, or is not to be (no checker, one that failed this run): the model looks, and a page that
    /// cannot be judged is never held back. What it costs is put on the look it is asked at, as the checkpoints' calls are.
    pub(crate) fn page_loading(&self, s: &mut Session, obs: &crate::observe::Observation, page: &PageMap) -> Option<bool> {
        if !self.checks_on(s) {
            return None;
        }
        let decider = self.decider_for(s)?;
        let started = std::time::SystemTime::now();
        let map = page.text_within(&obs.viewport, LOADING_TEXT_BYTES);
        let picture = if s.task.hybrid() { obs.screenshot.as_str() } else { "" };
        let asked = ask_loading(decider.as_ref(), &map, picture, obs.load.as_ref());
        s.pending_calls.push(crate::trace::ModelCall::decision("is the page still loading", asked.as_ref().map(|(_, verdicts)| verdicts), started));
        let (loading, verdicts) = asked.ok()?;
        s.usage.add(verdicts.usage);
        Some(loading >= LOADING_AT)
    }

    /// Starts the check of what the model says it saw on this look against the text of the page (`ask_audit`), on a thread of its own, so that
    /// it costs the run no time: what it finds is told to the model at its next look (`settle_audit`). The model confirms things (a person is
    /// the author, a figure is on the page) on the strength of a surname or a similar title, and builds on them; nobody had read what it wrote
    /// against the page. Nothing for a look with no page map, a statement with no words, a run with no decision model, or a run that ends.
    pub(crate) fn start_audit(&self, s: &mut Session, obs: &crate::observe::Observation, said: &str, earlier: &str) {
        let said = said.trim();
        if said.is_empty() || !s.task.dom_mode() || !self.checks_on(s) {
            return;
        }
        let Some(page) = obs.page.as_ref() else { return };
        let Some(decider) = self.decider_for(s) else { return };
        let map = page.text_within(&obs.viewport, AUDIT_TEXT_BYTES);
        let (words, before) = (said.to_string(), earlier.to_string());
        let started = std::time::SystemTime::now();
        let handle = std::thread::spawn(move || ask_audit(decider.as_ref(), &map, &before, &words));
        s.pending_audit = Some(PendingAudit { said: said.to_string(), started, handle });
    }

    /// Takes in the audit made while the last plan ran (`start_audit`), waiting a moment for it. What it holds is told to the model as a note
    /// at this look: a report that takes two things that differ in the text for one, or that the page does not bear out. An audit that is late,
    /// or that could not be made, says nothing: an unsure check never blocks.
    pub(crate) fn settle_audit(&self, s: &mut Session) {
        let Some(PendingAudit { said, started, handle }) = s.pending_audit.take() else { return };
        let deadline = Instant::now() + std::time::Duration::from_millis(AUDIT_WAIT_MS);
        while !handle.is_finished() && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        if !handle.is_finished() {
            self.log_event(s, "audit", json!({"outcome": "late"}));
            return;
        }
        let asked = handle.join().unwrap_or_else(|_| Err(Error::new(crate::ports::ErrorKind::Server, "the audit stopped")));
        s.pending_calls.push(crate::trace::ModelCall::decision("audit of what the model said it saw", asked.as_ref().map(|(_, _, verdicts)| verdicts), started));
        let (supported, conflated, verdicts) = match asked {
            Ok(answered) => answered,
            Err(error) => {
                self.log_event(s, "audit", json!({"outcome": "failed", "error": error.to_string()}));
                return;
            }
        };
        s.usage.add(verdicts.usage);
        let quote = clip(&said, AUDIT_QUOTE_CHARS);
        let found = if conflated >= AUDIT_CONFLATED_AT {
            s.notes.push(format!(
                "A check of your last observation against the page text found it treating two different things as one: {quote:?}. Compare the names (first names or initials), titles, years and numbers on the page with your notes before you build on it: the same surname or a similar title is not the same person or paper."
            ));
            "conflated"
        } else if supported < AUDIT_SUPPORTED_BELOW {
            s.notes.push(format!(
                "A check of your last observation against the page text could not find what you wrote there: {quote:?}. Read the page text again for the exact names, figures and dates before you build on it."
            ));
            "unsupported"
        } else {
            "held"
        };
        self.log_event(s, "audit", json!({"outcome": found, "supported": supported, "conflated": conflated, "said": quote}));
    }

    /// Whether a message of the person's is a plain yes or a plain no, read by the decision model (`read_permission`). `None` for
    /// anything else, and when no decision model is wired in or it cannot be asked.
    pub(crate) fn reads_permission(&self, session: &std::sync::Mutex<Session>, text: &str) -> Option<bool> {
        let decider = {
            let s = session.lock().unwrap();
            self.decider_for(&s)
        }?;
        read_permission(decider.as_ref(), text)
    }

    /// The decision model for the look the session is at, with every question put to it written to the run's
    /// `checks.jsonl`. `None` when no decision model is wired in. Taken again at each use, so the lines carry the step
    /// that asked, and handed to a thread that asks beside the run.
    pub(crate) fn decider_for(&self, s: &Session) -> Option<Arc<dyn Decider + Send + Sync>> {
        let inner = self.decider.clone()?;
        let log = self.trace.clone().map(|tracer| AskLog { tracer, id: s.id.clone(), seq: s.seq, step: s.step });
        Some(Arc::new(Logged::new(inner, log)))
    }

    /// Writes a decision of the harness that changed the run's path to `events.jsonl`: a `code` and what it was about.
    pub(crate) fn log_event(&self, s: &Session, code: &str, detail: Value) {
        let Some(tracer) = &self.trace else { return };
        let mut line = json!({"id": s.id, "seq": s.seq, "step": s.step, "code": code});
        if let (Some(into), Value::Object(from)) = (line.as_object_mut(), detail) {
            for (key, value) in from {
                into.insert(key, value);
            }
        }
        let _ = tracer.append(&s.id, STREAM_EVENTS, &line);
    }

    /// Writes one line to a stream of the run's folder that is not the questions or the events (`frames.jsonl`,
    /// `stalls.jsonl`), with the look's number.
    pub(crate) fn log_stream(&self, s: &Session, stream: &str, mut line: Value) {
        let Some(tracer) = &self.trace else { return };
        if let Some(object) = line.as_object_mut() {
            object.insert("id".to_string(), json!(s.id));
            object.insert("seq".to_string(), json!(s.seq));
            object.insert("step".to_string(), json!(s.step));
        }
        let _ = tracer.append(&s.id, stream, &line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::{PageMap, PageNode};
    use crate::profile::Profile;
    use crate::run::Config;
    use crate::task::Task;
    use crate::testing::{Replying, Sure, look};

    const REPLY: &str = r#"{"status":"working","message":"Looking.","observation":"The page lists an author with the same surname as the person in my notes, so she is confirmed as a co-author.","memo":"The person in my notes is the first one.","actions":[{"kind":"wait","ms":100}]}"#;

    /// What the model is sent at its second look, when the decision model reads what it said at the first as these probabilities.
    fn second_look(supported: f64, conflated: f64) -> String {
        let (model, seen) = Replying::new(REPLY);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(Sure::of(&[(ASK_SUPPORTED, supported), (ASK_CONFLATED, conflated)]));
        let mut task = Task::new("find the author");
        task.mode = crate::task::Mode::Dom;
        let id = agent.start(task, Profile::default());
        let page = || {
            let mut obs = look(false, &[]);
            obs.url = "https://example.test/".to_string();
            obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "A Person".into(), ..Default::default() }] });
            obs
        };
        agent.step(&id, page()).unwrap();
        agent.step(&id, page()).unwrap();
        let seen = seen.lock().unwrap();
        seen[1].clone()
    }

    #[test]
    fn a_report_the_decision_model_says_takes_two_things_for_one_is_told_to_the_model_at_its_next_look() {
        let text = second_look(0.9, 0.9);
        assert!(text.contains("treating two different things as one") && text.contains("co-author"), "{text}");
    }

    #[test]
    fn a_report_the_page_does_not_bear_out_is_told_and_one_it_does_is_not() {
        assert!(second_look(0.05, 0.0).contains("could not find what you wrote there"));
        assert!(!second_look(0.9, 0.05).contains("A check of your last observation"));
    }
}
