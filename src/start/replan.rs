//! The milestones made again in the middle of a run, when a result says the plan may no longer hold
//! (`docs/milestones-plan.md`, B3): a stage the model reported failed, a message from the person, a stop the gate sent back
//! as the site having nothing for the task, a stage the checker twice did not see done. Only these: a page that will not
//! change, or a control the run keeps changing, is the step's trouble, which the stronger model takes on
//! (`Agent::with_escalation`), not the plan's.
//!
//! One call of the planning model, on a thread of its own (`Agent::start_replan`), told the request, when it is done, the
//! stages with what was found at each, what happened, the page's title and address and the agent's notes; never the page's
//! text, which is the site's to write and not a plan's to follow. It answers whether the stages from the one in progress on
//! change, the new ones, a line for the driving model, and, in ask mode, a question for the person that does not hold the
//! run. Its rules keep the run on the site the request names: the nearest thing that site offers comes first, and leaving
//! it is the person's word.

use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::milestones::{Milestones, State};
use crate::model::{clip_text, parse_json};
use crate::ports::{Error, Message, ModelRequest, ModelResponse, Role};
use crate::prompt::render;
use crate::run::{Agent, Question};
use crate::session::Session;
use crate::task::{Autonomy, By, Milestone, Task};
use crate::trace::ModelCall;

const REPLAN_TEMPLATE: &str = include_str!("prompts/replan.md");

/// The most new plans a run asks for.
pub const MAX_REPLANS: u32 = 3;
/// The longest the look after a stage failed waits for the new plan; any other is taken in at the first look after it came.
pub const AFTER_FAILED_WAIT: Duration = Duration::from_secs(6);
/// The most stages a new plan keeps, and the most characters of a title and of a line, as the intake's.
const MAX_STAGES: usize = 5;
const MAX_TITLE_CHARS: usize = 80;
const MAX_LINE_CHARS: usize = crate::TEXT_CHARS;
/// The most characters of what the planning model tells the agent, and of its question for the person.
const MAX_TELL_CHARS: usize = crate::TEXT_CHARS;
const MAX_ASK_CHARS: usize = crate::TEXT_CHARS;

/// A plan being made again on a thread of its own.
#[derive(Debug)]
pub struct PendingReplan {
    /// What happened, as the planning model was told it.
    pub why: String,
    /// Whether the next look waits for it: a stage failed, and no stage is in progress meanwhile.
    pub urgent: bool,
    pub started: SystemTime,
    /// What the planning model was asked, for the trace.
    pub prompt: String,
    pub answer: mpsc::Receiver<Result<ModelResponse, Error>>,
}

/// What the planning model answered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Replan {
    pub change: bool,
    pub milestones: Vec<Milestone>,
    pub tell: String,
    pub ask: Option<String>,
}

#[derive(Deserialize)]
struct RawReplan {
    #[serde(default)]
    change: bool,
    #[serde(default)]
    milestones: Vec<RawStage>,
    #[serde(default)]
    tell: String,
    #[serde(default)]
    ask: Option<String>,
}

#[derive(Deserialize)]
struct RawStage {
    #[serde(default)]
    title: String,
    #[serde(default)]
    done_when: String,
    #[serde(default)]
    by: String,
}

/// The request for a new plan.
pub fn request(task: &Task, milestones: &Milestones, why: &str, page: &str, memo: &str) -> ModelRequest {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("goal", task.goal.trim().to_string());
    values.insert("done_when", task.done_when.trim().to_string());
    values.insert("milestones", stages_text(milestones));
    values.insert("why", why.trim().to_string());
    values.insert("page", page.trim().to_string());
    values.insert("memo", memo.trim().to_string());
    let auto = task.autonomy == Autonomy::Auto;
    values.insert("ask", if auto { String::new() } else { "yes".to_string() });
    values.insert("auto", if auto { "yes".to_string() } else { String::new() });
    values.insert("today", crate::prompt::today().unwrap_or_default());
    let mut text = render(REPLAN_TEMPLATE, &values);
    // The words for the person in the language they chose, when they chose one.
    if !task.language.trim().is_empty() {
        text = text.replace("in the language they wrote in", &format!("in {}", task.language.trim()));
    }
    ModelRequest {
        messages: vec![Message { role: Role::User, text, images: vec![], cache: false }],
        schema_name: "replan".to_string(),
        schema: schema(),
    }
}

/// The stages as the planning model is told them, each with where it stands and what was found at it.
fn stages_text(milestones: &Milestones) -> String {
    milestones
        .items
        .iter()
        .enumerate()
        .map(|(at, item)| {
            let state = match (item.by, item.state) {
                (By::Apps, State::Waiting) => "after the run, by the connected apps",
                (_, State::Now) => "in progress",
                (_, State::Done) => "done",
                (_, State::Failed) => "failed",
                (_, State::Waiting) => "waiting",
            };
            let found = if item.result.is_empty() { String::new() } else { format!(" Result: {}", item.result) };
            format!("{}. {state}: {}. Done when: {}.{found}", at + 1, item.title, item.done_when)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reads the planning model's answer, the new stages kept as a run can take them: the empty ones dropped, a stage of the
/// apps only after the last of the browser, at most five.
pub fn read(content: &str) -> Result<Replan, String> {
    let raw: RawReplan = parse_json(content)?;
    let stages: Vec<Milestone> = raw
        .milestones
        .into_iter()
        .map(|raw| Milestone {
            title: clip_text(raw.title.trim(), MAX_TITLE_CHARS),
            done_when: clip_text(raw.done_when.trim(), MAX_LINE_CHARS),
            by: if raw.by.trim() == "apps" { By::Apps } else { By::Browser },
        })
        .filter(|stage| !stage.title.is_empty() && !stage.done_when.is_empty())
        .collect();
    let last_browser = stages.iter().rposition(|stage| stage.by == By::Browser);
    let stages = stages.into_iter().enumerate().filter(|(at, stage)| stage.by == By::Browser || last_browser.is_none_or(|last| *at > last)).map(|(_, stage)| stage).take(MAX_STAGES).collect();
    Ok(Replan {
        change: raw.change,
        milestones: if raw.change { stages } else { Vec::new() },
        tell: clip_text(raw.tell.trim(), MAX_TELL_CHARS),
        ask: raw.ask.map(|ask| clip_text(ask.trim(), MAX_ASK_CHARS)).filter(|ask| !ask.is_empty()),
    })
}

pub(crate) fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["change", "milestones", "tell", "ask"],
        "properties": {
            "change": {"type": "boolean"},
            "milestones": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["title", "done_when", "by"],
                    "properties": {"title": {"type": "string"}, "done_when": {"type": "string"}, "by": {"type": "string", "enum": ["browser", "apps"]}}
                }
            },
            "tell": {"type": "string"},
            "ask": {"anyOf": [{"type": "null"}, {"type": "string"}]}
        }
    })
}

impl Agent {
    /// Has the milestones planned again on a thread of its own, for one of the signals that may change them. One at a time
    /// (a later signal while one is out makes the look wait for it when it is urgent), at most three a run, and only for a
    /// task in milestones that has not ended.
    pub(crate) fn start_replan(&self, s: &mut Session, why: String, urgent: bool, url: &str, title: &str) {
        if s.task.milestones.is_empty() || s.finished {
            return;
        }
        if let Some(pending) = s.replan.as_mut() {
            pending.urgent |= urgent;
            return;
        }
        if s.replans >= MAX_REPLANS {
            return;
        }
        s.replans += 1;
        let page = if title.trim().is_empty() { url.to_string() } else { format!("{} ({url})", title.trim()) };
        let request = request(&s.task, &s.milestones, &why, &page, &s.memo);
        let prompt = request.messages[0].text.clone();
        let planner = self.planner.clone().unwrap_or_else(|| Arc::clone(&self.model));
        let (sent, answer) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sent.send(planner.complete(request));
        });
        s.replan = Some(PendingReplan { why, urgent, started: SystemTime::now(), prompt, answer });
    }

    /// Takes in the new plan once it has come, waiting for it at the look after a stage failed (at most 6 s): the stages
    /// from the one in progress on are replaced, or go on as they were; the model is told what the plan is now and why; and
    /// in ask mode the person is asked what is theirs to choose, with a question that does not hold the run.
    pub(crate) fn settle_replan(&self, s: &mut Session) {
        let Some(pending) = s.replan.take() else { return };
        let wait = if pending.urgent { AFTER_FAILED_WAIT } else { Duration::ZERO };
        let answered = match pending.answer.recv_timeout(wait) {
            Ok(answered) => answered,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Still out: taken in at a later look, which does not wait for it again.
                s.replan = Some(PendingReplan { urgent: false, ..pending });
                return;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        s.pending_calls.push(ModelCall::planning(&pending.prompt, answered.as_ref(), pending.started));
        let Ok(response) = answered else { return };
        s.usage.add(response.usage);
        let Ok(replan) = read(&response.content) else { return };
        let mut note = if replan.change {
            s.milestones.replace(&replan.milestones, &pending.why);
            format!("The milestones were planned again, after this: {} {}", pending.why, replan.tell)
        } else {
            s.milestones.resume();
            format!("The milestones were looked at again, after this: {} They hold. {}", pending.why, replan.tell)
        };
        if let Some(ask) = replan.ask.filter(|_| s.task.autonomy != Autonomy::Auto) {
            let question = Question { id: format!("q{}", s.questions.len() + 1), text: ask.clone(), ..Default::default() };
            s.questions.push(question.clone());
            s.asked_now.push(question);
            note.push_str(&format!(" The person was asked: {ask:?}. Their answer comes to you as a message; meanwhile do what does not depend on it."));
        }
        s.notes.push(note.trim().to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_plan_is_read_as_a_run_can_take_it() {
        let read = read(r#"{"change":true,"milestones":[{"title":"Receipt","done_when":"in the mail","by":"apps"},{"title":"Find a nearby date","done_when":"a date with seats is shown","by":"browser"},{"title":" ","done_when":"x","by":"browser"},{"title":"Receipt","done_when":"in the mail","by":"apps"}],"tell":"The site has no seats tomorrow.","ask":"  "}"#).unwrap();
        assert_eq!(read.milestones.iter().map(|m| (m.title.as_str(), m.by)).collect::<Vec<_>>(), vec![("Find a nearby date", By::Browser), ("Receipt", By::Apps)]);
        assert_eq!(read.ask, None);
        let held = super::read(r#"{"change":false,"milestones":[{"title":"x","done_when":"y","by":"browser"}],"tell":"It holds.","ask":null}"#).unwrap();
        assert!(!held.change && held.milestones.is_empty());
    }

    #[test]
    fn the_planning_model_is_told_the_stages_and_never_to_leave_the_site_on_its_own() {
        let mut task = Task::new("Book a flight tomorrow at 8:00 to Los Angeles on the site");
        task.milestones = vec![
            Milestone { title: "Find the flight".into(), done_when: "the site shows the flight".into(), by: By::Browser },
            Milestone { title: "Pay".into(), done_when: "the booking is confirmed".into(), by: By::Browser },
        ];
        let mut milestones = Milestones::of(&task.milestones);
        milestones.report(&crate::model::MilestoneReport { status: "failed".into(), result: "The site sells stays, not flights.".into() });
        let asked = request(&task, &milestones, "Milestone 1 failed: The site sells stays, not flights.", "Stays (https://site.example/)", "");
        let text = &asked.messages[0].text;
        assert!(text.contains("1. failed: Find the flight. Done when: the site shows the flight. Result: The site sells stays, not flights."), "{text}");
        assert!(text.contains("2. waiting: Pay."), "{text}");
        assert!(text.contains("Never plan to leave that site unless the request or the person's own words say so"), "{text}");
        assert!(text.contains("and ask in \"ask\"") && !text.contains("{{"), "{text}");
        task.autonomy = Autonomy::Auto;
        let auto = request(&task, &milestones, "x", "p", "").messages[0].text.clone();
        assert!(auto.contains("null: the person handed over every decision") && !auto.contains("and ask in \"ask\""), "{auto}");
    }
}
