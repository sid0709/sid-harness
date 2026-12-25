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

mod decisions;
mod same_wish;
mod secret;
mod surely;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use serde_json::{Value, json};

use crate::gate::refusal::cause::{ASK_CAUSE, CauseCheck};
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
const AUDIT_TEXT_BYTES: usize = crate::TEXT_BYTES;
const AUDIT_WAIT_MS: u64 = 2_500;
/// How long a look at which nothing is decided on it waits for it.
const AUDIT_GRACE_MS: u64 = 100;
/// How much of a page it has read before the audit is given.
const AUDIT_LINES_BYTES: usize = 6_000;
const AUDIT_QUOTE_CHARS: usize = 240;
/// The most characters of an earlier look's tool result the audit is given, as context.
const AUDIT_EARLIER_CHARS: usize = 700;

/// The check of what the model said it saw against the text of the page, being made on a thread of its own while the plan runs
/// (`Agent::start_audit`), taken in at the next look (`Agent::settle_audit`).
#[derive(Debug)]
pub struct PendingAudit {
    /// What the model said, which a note quotes back.
    pub said: String,
    pub started: std::time::SystemTime,
    pub handle: JoinHandle<Result<Audited, Error>>,
}

/// What the audit found.
#[derive(Debug)]
pub struct Audited {
    /// How sure it is that what the model reports is on the page, and that it takes two things for one; not asked when the model
    /// reported nothing.
    pub supported: Option<f64>,
    pub conflated: f64,
    /// A cause the model gave for a refusal that stands and that the page does not state (`gate::refusal::cause`).
    pub cause: Option<String>,
    pub verdicts: Verdicts,
}
/// The most bytes of the page map the question whether the page is loading is given: what is in view and a little beside it (a budget
/// for the question, not a reading of the page).
const LOADING_TEXT_BYTES: usize = crate::TEXT_BYTES;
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
/// reports of it (`PageLoad::in_words`): by the picture where there is one (`picture` is empty outside hybrid mode), else by the page
/// map. The map was asked first once, being quicker to read when it is short; of a long page it took as long as the picture, cost
/// thirteen times as much, and said "loading" of pages that were done (four of five on 2026-12-23), so that the picture had to be asked
/// after all. A picture that cannot be asked leaves the map.
fn ask_loading(decider: &(dyn Decider + Send + Sync), map: &str, picture: &str, load: Option<&crate::observe::PageLoad>) -> Result<(f64, Verdicts), Error> {
    let put = |state: Vec<Part>| -> Result<(f64, Verdicts), Error> {
        let mut questions = BTreeMap::new();
        questions.insert(crate::verify::ASK_LOADING.to_string(), crate::verify::loading_question());
        let verdicts = decider.decide(Decision { state, questions, rule: "page_loading" })?;
        let loading = verdicts.yes(crate::verify::ASK_LOADING).ok_or_else(|| Error::new(crate::ports::ErrorKind::Other, "the decision model gave no answer to \"loading\""))?;
        Ok((loading, verdicts))
    };
    let reported = load.map(crate::observe::PageLoad::in_words).unwrap_or_default();
    if !picture.is_empty()
        && let Ok(seen) = put(vec![Part::Text(format!("A screenshot of a web page the browser is on.{reported}")), Part::Image(picture.to_string())])
    {
        return Ok(seen);
    }
    put(vec![Part::Text(format!("The map of a web page the browser is on, as the browser itself reports it: one line per control, heading or text, with its live state; what is on the screen now first. Read it as you would a screenshot.\n{map}{reported}"))])
}

/// Of the text of a page the audit has read before, the lines that hold something of what the model `said`: a figure of it, or two of its
/// words. The best come first, up to `AUDIT_LINES_BYTES`, and stand in the order of the page.
fn audit_lines(map: &str, said: &str) -> String {
    let words = |text: &str| -> std::collections::BTreeSet<String> {
        text.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 2 || word.chars().any(|c| c.is_ascii_digit())).map(str::to_lowercase).collect()
    };
    let wanted = words(said);
    let worth = |line: &str| -> usize {
        // The number, the place and the address of a control are nothing the model says it saw.
        let line: String = line.split_whitespace().filter(|part| !part.starts_with(['@', '#']) && !part.starts_with("href=")).collect::<Vec<_>>().join(" ");
        let line = line.split_once(']').map_or(line.as_str(), |(_, rest)| rest);
        words(line).intersection(&wanted).map(|word| if word.chars().any(|c| c.is_ascii_digit()) { 2 } else { 1 }).sum()
    };
    let lines: Vec<&str> = map.lines().collect();
    let mut best: Vec<(usize, usize)> = lines.iter().enumerate().map(|(at, line)| (worth(line), at)).filter(|(worth, _)| *worth >= 2).collect();
    best.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut room = AUDIT_LINES_BYTES;
    let mut kept: Vec<usize> = best.into_iter().take_while(|(_, at)| { room = room.saturating_sub(lines[*at].len() + 1); room > 0 }).map(|(_, at)| at).collect();
    kept.sort_unstable();
    let listing: String = kept.into_iter().map(|at| format!("{}\n", lines[at])).collect();
    format!("(The page is as it was at the look before, where it was read whole. These are the lines of it that share words or figures with what the helper says now; a line that is not here may still be on the page.)\n{listing}")
}

/// What the connected tools returned, as the audit is given it: the results at this look whole, as the model was shown them (what it
/// reports of them is judged against all of it), then the lines the run keeps of the ones before, each a digest of its first
/// `AUDIT_EARLIER_CHARS` characters, newest first: they are context, so that a look after others is not told it cannot be found.
fn tools_text(before: &[String], this_look: &[String]) -> String {
    let mut text = String::new();
    for result in this_look {
        text.push_str(&format!("(at this look) {result}\n"));
    }
    for line in before.iter().rev() {
        text.push_str(&format!("(earlier, clipped) {}\n", crate::model::clip_text(line, AUDIT_EARLIER_CHARS)));
    }
    text.trim().to_string()
}

/// Puts what the model said it saw on a look to the decision model, with the text of the page it was looking at, what the connected tools
/// returned (`tools_text`, empty for a run with none) and what it had noted before: how sure it is that what the model reports of the page
/// is on the page or in what the tools returned, and how sure that it takes two things for one that the text shows to differ (the same
/// surname for the same person, a similar title for the same paper). While the page stands by a refusal, `cause` is asked in the
/// same call. All of it comes back, with the verdicts, for the log.
fn ask_audit(decider: &(dyn Decider + Send + Sync), map: &str, earlier: &str, tools: &str, said: &str, cause: Option<&CauseCheck>) -> Result<Audited, Error> {
    let tools = tools.trim();
    let mut questions = BTreeMap::new();
    if let Some(cause) = cause {
        questions.insert(ASK_CAUSE.to_string(), cause.question());
    }
    if !said.is_empty() {
        questions.extend(audit_questions(tools));
    }
    let earlier = if earlier.trim().is_empty() { "(none)" } else { earlier.trim() };
    let said = if said.is_empty() { "(nothing)" } else { said };
    let (seen, listing) = if tools.is_empty() {
        (String::new(), String::new())
    } else {
        ("what the connected tools returned to it beside the page, ".to_string(), format!("\n\nWHAT THE CONNECTED TOOLS RETURNED (data the helper was shown beside the page; it counts as what the page shows):\n{tools}"))
    };
    let state = vec![Part::Text(format!(
        "A helper is doing a task in a web browser. Below are the text of the page it is on, as the browser reports it (what is on the screen now first), {seen}what the helper had noted before this look, and what it says it observed on this look.\n\nTHE PAGE:\n{map}{listing}\n\nTHE HELPER'S EARLIER NOTES:\n{earlier}\n\nWHAT THE HELPER SAYS IT OBSERVED:\n{said}"
    ))];
    let reported = questions.contains_key(ASK_SUPPORTED);
    let verdicts = decider.decide(Decision { state, questions, rule: "audit" })?;
    let supported = verdicts.yes(ASK_SUPPORTED);
    if reported && supported.is_none() {
        return Err(Error::new(crate::ports::ErrorKind::Other, "the decision model gave no answer to \"supported\""));
    }
    let conflated = verdicts.yes(ASK_CONFLATED).unwrap_or(0.0);
    let cause = cause.and_then(|cause| cause.read(&verdicts));
    Ok(Audited { supported, conflated, cause, verdicts })
}

/// The two questions about what the model reports of the page, by key.
fn audit_questions(tools: &str) -> BTreeMap<String, Question> {
    let mut questions = BTreeMap::new();
    questions.insert(
        ASK_SUPPORTED.to_string(),
        Question::yes_no(if tools.is_empty() {
            "Is what the helper says it observed true of the page text? Judge only what it says the page shows (names, numbers, dates, titles, what is on the screen), not its plans or what it concluded from other pages. It is true only if the page shows each name, figure and date as the helper wrote it: a different initial, spelling, figure or date is not the same."
        } else {
            "Is what the helper says it observed true of the page text, or of what the connected tools returned (which counts as what the page shows)? Judge only what it says the page or the tools' results show (names, numbers, dates, titles, what is on the screen), not its plans or what it concluded from other pages. It is true only if the page or a tool's result shows each name, figure and date as the helper wrote it: a different initial, spelling, figure or date is not the same."
        }),
    );
    questions.insert(
        ASK_CONFLATED.to_string(),
        Question::yes_no(if tools.is_empty() {
            "Does what the helper says it observed treat two things as one that the page text or the helper's earlier notes show to differ: the same person (a different first name or initial, a different title, employer or place), the same paper, product, place or company (a different title, year, name or number)? A shared surname or a similar title alone does not make them the same. Answer yes only when the text shows the difference."
        } else {
            "Does what the helper says it observed treat two things as one that the page text, the connected tools' results or the helper's earlier notes show to differ: the same person (a different first name or initial, a different title, employer or place), the same paper, product, place or company (a different title, year, name or number)? A shared surname or a similar title alone does not make them the same. Answer yes only when the text shows the difference."
        }),
    );
    questions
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

#[cfg(test)]
mod tests;
