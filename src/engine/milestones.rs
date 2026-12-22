//! The milestones of a run as it goes (`docs/milestones-plan.md`): the stages the intake wrote (`Task::milestones`),
//! each waiting, in progress, done or failed, with what the model found at it.
//!
//! The task keeps the plan as it was written, fixed for the whole run, and decides once whether the standing prompt
//! speaks of milestones and the reply has a `milestone`: the prompt the provider caches stays the same at every step.
//! The list as it goes lives here, in the session, and is shown in the look alone, beside the table of what was filled
//! in, never in the history: a list that changes would otherwise be told again at every step it was true for.
//!
//! A stage the model says is done is taken at its word at once, and the decision model looks on a thread of its own at
//! whether the page shows it done (`Agent::check_stage`): the answer is in before the next look, so it costs no wait,
//! except for a plan that commits something, which waits for it at most 1.5 s. A stage the page does not show done is
//! put back once; the second time the model's word stands.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::model::MilestoneReport;
use crate::observe::Observation;
use crate::ports::{Decision, Error, Question, Verdicts};
use crate::run::Agent;
use crate::session::Session;
use crate::task::{By, Milestone};
use crate::trace::ModelCall;

/// The most characters of what the model found at a stage.
pub const MAX_RESULT_CHARS: usize = crate::TEXT_CHARS;
/// How sure the checker must be that the page shows a stage done for the model's word to stand without a second look.
pub const STAGE_CONFIRM: f64 = 0.6;
/// The longest a plan that commits something waits for the check of the stage just said done; and the longest the next
/// look waits for one still out, after which the model's word stands.
pub const STAGE_COMMIT_WAIT: Duration = Duration::from_millis(1500);
pub const STAGE_LOOK_WAIT: Duration = Duration::from_secs(8);
/// The key the checker's answer comes back under.
const ASK_STAGE: &str = "stage";

/// The check of a stage the model said was done, made on a thread of its own while the run goes on.
#[derive(Debug)]
pub struct PendingStage {
    pub id: u32,
    pub started: SystemTime,
    pub answer: mpsc::Receiver<Result<Verdicts, Error>>,
}

/// Where a stage stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Waiting,
    /// The stage the run works on: one at a time, and only a stage of the browser.
    Now,
    Done,
    Failed,
}

/// One stage of the run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Its place in the plan as first written, from 1.
    pub id: u32,
    pub title: String,
    pub done_when: String,
    pub by: By,
    pub state: State,
    /// What the model found or did at it, in one sentence, once it is done or failed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub result: String,
    /// How many times a "done" for it was put back because the page did not show it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub sent_back: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The stages of the run, and what last changed them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Milestones {
    pub items: Vec<Item>,
    /// What last changed the list, for the person ("1 done: ..."); empty for the plan as written.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// Set when a stage failed, until the plan is made again or found to hold (`replan.rs`): no stage is in progress
    /// meanwhile.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub halted: bool,
    /// The current host can run connected tools during the mission.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub integrated_apps: bool,
}

impl Milestones {
    /// The plan as the intake wrote it: its first stage of the browser in progress, the rest waiting.
    pub fn of(plan: &[Milestone]) -> Self {
        Self::with_tools(plan, false)
    }

    /// Creates a plan whose connected stages advance in order when tool I/O is available.
    pub fn with_tools(plan: &[Milestone], integrated_apps: bool) -> Self {
        let items = plan
            .iter()
            .enumerate()
            .map(|(at, stage)| Item { id: at as u32 + 1, title: stage.title.clone(), done_when: stage.done_when.clone(), by: stage.by, state: State::Waiting, result: String::new(), sent_back: 0 })
            .collect();
        let mut milestones = Milestones { items, why: String::new(), halted: false, integrated_apps };
        milestones.advance();
        milestones
    }

    /// Replaces the stages from the one in progress on with a new plan (`replan.rs`): the stages done or failed stay, as
    /// what happened; the new ones follow, the first of the browser in progress.
    pub fn replace(&mut self, stages: &[Milestone], why: &str) {
        self.items.retain(|item| matches!(item.state, State::Done | State::Failed));
        let next = self.items.iter().map(|item| item.id).max().unwrap_or(0) + 1;
        self.items.extend(stages.iter().enumerate().map(|(at, stage)| Item {
            id: next + at as u32,
            title: stage.title.clone(),
            done_when: stage.done_when.clone(),
            by: stage.by,
            state: State::Waiting,
            result: String::new(),
            sent_back: 0,
        }));
        self.halted = false;
        self.why = format!("planned again: {}", why.trim());
        self.advance();
    }

    /// The plan holds after a stage failed: the next stage goes on.
    pub fn resume(&mut self) {
        if self.halted {
            self.halted = false;
            self.why = "the plan holds".to_string();
            self.advance();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The stage in progress, when one is.
    pub fn now(&self) -> Option<&Item> {
        self.items.iter().find(|item| item.state == State::Now)
    }

    /// Puts the next stage of the browser in progress, when none is and the list is not halted: after a failure, what comes
    /// next is a new plan's to say.
    fn advance(&mut self) {
        if self.halted || self.items.iter().any(|item| item.state == State::Now) {
            return;
        }
        if let Some(next) = self.items.iter_mut().find(|item| item.state == State::Waiting && (self.integrated_apps || item.by == By::Browser)) {
            next.state = State::Now;
        }
    }

    /// Takes what the model said became of the stage in progress: done moves the list on, failed stops it there. The id of
    /// the stage it was about, when the list changed.
    pub fn report(&mut self, report: &MilestoneReport) -> Option<u32> {
        let reached = report.reached()?;
        let now = self.items.iter_mut().find(|item| item.state == State::Now)?;
        now.state = if reached { State::Done } else { State::Failed };
        now.result = crate::model::clip_text(report.result.trim(), MAX_RESULT_CHARS);
        let id = now.id;
        self.halted = !reached;
        self.why = format!("{} {}{}", self.number_of(id), if reached { "done" } else { "failed" }, if report.result.trim().is_empty() { String::new() } else { format!(": {}", report.result.trim()) });
        self.advance();
        Some(id)
    }

    /// A stage's number in the list as the look shows it, from 1.
    pub fn number_of(&self, id: u32) -> usize {
        self.items.iter().position(|item| item.id == id).map_or(0, |at| at + 1)
    }

    /// Puts a stage the model said was done back in progress, once, since the page does not show it done: the stage after
    /// it, which had begun, waits again. Whether it was put back (the second time, the model's word stands).
    pub fn send_back(&mut self, id: u32) -> bool {
        let Some(at) = self.items.iter().position(|item| item.id == id) else { return false };
        if self.items[at].state != State::Done || self.items[at].sent_back > 0 {
            return false;
        }
        for item in self.items.iter_mut().filter(|item| item.state == State::Now) {
            item.state = State::Waiting;
        }
        let item = &mut self.items[at];
        item.state = State::Now;
        item.sent_back += 1;
        item.result.clear();
        self.why = format!("{} is not shown done yet", at + 1);
        true
    }

    /// The run ended done: the task's "done when" is its last browser stage's, and the gate took it, so every stage of
    /// the browser that did not fail is done. The stages of the apps wait for their turn after the run. Whether the list
    /// changed.
    pub fn finish_done(&mut self) -> bool {
        let mut changed = false;
        for item in self.items.iter_mut().filter(|item| item.by == By::Browser && matches!(item.state, State::Now | State::Waiting)) {
            item.state = State::Done;
            changed = true;
        }
        if changed {
            self.halted = false;
            self.why = "the task is done".to_string();
        }
        changed
    }

    /// The list as the look tells it, with the stage the model works on marked, and, after a failure, whether a new plan is
    /// on its way (`replanning`); empty for none.
    pub fn text(&self, replanning: bool) -> String {
        if self.items.is_empty() {
            return String::new();
        }
        let mut out = String::from("MILESTONES (\"now\" is the one you work on):\n");
        for (at, item) in self.items.iter().enumerate() {
            let number = at + 1;
            let found = if item.result.is_empty() { String::new() } else { format!(" Result: {}", item.result) };
            let line = match (item.by, item.state) {
                (By::Apps, _) if !self.integrated_apps => format!("{number}. after the run, by the connected apps: {}", item.title),
                (By::Apps, State::Now) => format!("{number}. now, use a connected tool: {}. Done when: {}", item.title, item.done_when),
                (_, State::Now) => format!("{number}. now: {}. Done when: {}", item.title, item.done_when),
                (_, State::Done) => format!("{number}. done: {}.{found}", item.title),
                (_, State::Failed) => format!("{number}. failed: {}.{found}", item.title),
                (_, State::Waiting) => format!("{number}. later: {}", item.title),
            };
            out.push_str(&line);
            out.push('\n');
        }
        if self.halted && replanning {
            out.push_str("No milestone is in progress since one failed: the plan is being made again and comes with a later look. Meanwhile do only what can be undone.\n");
        } else if self.halted {
            out.push_str("No milestone is in progress since one failed, and no new plan comes: go on with the task as its \"done when\" says.\n");
        }
        out
    }
}

impl Agent {
    pub(crate) fn update_milestone(&self, s: &mut Session, obs: &Observation, report: &MilestoneReport, status: crate::run::Status) {
        let Some(stage) = s.milestones.now().filter(|_| !s.task.milestones.is_empty()) else {
            return;
        };
        let connected = stage.by == By::Apps;
        if connected && report.reached() == Some(true) && s.tool_verified_milestone != Some(stage.id) {
            s.notes.push("This connected stage needs a successful tool call before it can be marked done.".into());
            return;
        }
        if let Some(id) = s.milestones.report(report) && status == crate::run::Status::Working {
            if report.reached() == Some(true) {
                if !connected {
                    self.check_stage(s, obs, id);
                }
            } else {
                let why = format!("Milestone {} failed: {}", s.milestones.number_of(id), report.result.trim());
                self.start_replan(s, why, true, &obs.url, &obs.title);
            }
        }
    }

    /// Has the decision model look, on a thread of its own, at whether the page shows the stage the model just said was
    /// done; the next stage is "now" already. The answer is taken in before the next look (`settle_stage`), or before a plan
    /// that commits something goes out. No checker, or one that failed this run: the model's word.
    pub(crate) fn check_stage(&self, s: &mut Session, obs: &Observation, id: u32) {
        if !self.checks_on(s) {
            return;
        }
        let Some(decider) = self.decider_for(s) else { return };
        let Some(stage) = s.milestones.items.iter().find(|item| item.id == id) else { return };
        let mut questions = BTreeMap::new();
        let mut background = if s.research_status.is_empty() { String::new() } else {
            let rows = s.research_status.values().filter(|(ok,_)| *ok).count();
            let complete = s.research_status.values().filter(|(_,full)| *full).count();
            format!(" Background research evidence across this run: {} distinct requested sources, {rows} extracted, {complete} with all requested fields present. Count this for research stages only. It does not establish a successful save or the accuracy of classifications.", s.research_status.len())
        };
        background.push_str(&crate::work::shown(s.files.as_ref()));
        questions.insert(
            ASK_STAGE.to_string(),
            Question::yes_no(format!(
                "A helper doing a task in stages says it has finished this stage: {:?}, which is done when: {:?}. Its words: {:?}. {background} Does the available evidence show that stage done, or the step after it under way (a site that moved on to its next step has confirmed the one before)? Answer no when the page shows the stage still open, refused, or not reached.",
                stage.title, stage.done_when, stage.result
            )),
        );
        let state = crate::gate::page_state(obs, s.task.dom_mode(), s.task.hybrid());
        let (sent, answer) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sent.send(decider.decide(Decision { state, questions, rule: "stage" }));
        });
        s.stage_check = Some(PendingStage { id, started: SystemTime::now(), answer });
    }

    /// Takes in the check of a stage (`check_stage`), waiting for it at most `wait`; one that has not come by then is kept
    /// for later with `keep`, and otherwise left (the model's word stands), as is one that could not be made. When the page
    /// does not show the stage done, it is "now" again the first time, and the note for the model comes back.
    pub(crate) fn settle_stage(&self, s: &mut Session, wait: Duration, keep: bool) -> Option<String> {
        let pending = s.stage_check.take()?;
        let answered = match pending.answer.recv_timeout(wait) {
            Ok(answered) => answered,
            Err(mpsc::RecvTimeoutError::Timeout) if keep => {
                s.stage_check = Some(pending);
                return None;
            }
            Err(_) => return None,
        };
        let number = s.milestones.number_of(pending.id);
        s.pending_calls.push(ModelCall::decision(&format!("the page shows milestone {number} done"), answered.as_ref(), pending.started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        let shown = verdicts.yes(ASK_STAGE)?;
        if shown >= STAGE_CONFIRM {
            return None;
        }
        if !s.milestones.send_back(pending.id) {
            // The second time the model's word stands; the stages after it rest on it, so the plan is looked at again.
            if s.milestones.items.iter().any(|item| item.id == pending.id && item.state == State::Done && item.sent_back > 0) {
                let (url, title) = (s.page_url.clone(), s.page_title.clone());
                self.start_replan(s, format!("A checker twice did not see milestone {number} done on the page, though the agent reported it done."), false, &url, &title);
            }
            return None;
        }
        let stage = s.milestones.items.iter().find(|item| item.id == pending.id)?;
        Some(format!(
            "A checker did not see milestone {number} (\"{}\") done on the page ({:.0}% sure it was), so it is \"now\" again: finish it (done when: {}) before going on, or report it failed if this site cannot do it.",
            stage.title,
            shown * 100.0,
            stage.done_when
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Vec<Milestone> {
        vec![
            Milestone { title: "Find the ticket".into(), done_when: "the site shows the ticket or says it has none".into(), by: By::Browser },
            Milestone { title: "Book it".into(), done_when: "the page confirms the booking".into(), by: By::Browser },
            Milestone { title: "Find the receipt".into(), done_when: "the receipt is in the mail".into(), by: By::Apps },
        ]
    }

    fn said(status: &str, result: &str) -> MilestoneReport {
        MilestoneReport { status: status.into(), result: result.into() }
    }

    #[test]
    fn the_stages_go_one_at_a_time_and_a_failure_stops_them() {
        let mut milestones = Milestones::of(&plan());
        assert_eq!(milestones.now().map(|item| item.id), Some(1));
        assert!(milestones.report(&said("working", "")).is_none(), "a status that is neither done nor failed is nothing");
        assert_eq!(milestones.report(&said("done", "It sells the ticket for 120 USD.")), Some(1));
        assert_eq!(milestones.now().map(|item| item.id), Some(2));
        assert_eq!(milestones.why, "1 done: It sells the ticket for 120 USD.");
        let text = milestones.text(false);
        assert!(text.contains("1. done: Find the ticket. Result: It sells the ticket for 120 USD.") && text.contains("2. now: Book it. Done when: the page confirms the booking"), "{text}");
        assert!(text.contains("3. after the run, by the connected apps: Find the receipt"), "{text}");

        assert_eq!(milestones.report(&said("failed", "The seats are sold out.")), Some(2));
        assert!(milestones.now().is_none(), "the stage of the apps is never the run's");
        assert!(milestones.text(false).contains("No milestone is in progress since one failed, and no new plan comes"));
        assert!(milestones.text(true).contains("the plan is being made again and comes with a later look"));
        assert!(!milestones.finish_done(), "a failed stage stays failed");

        // A new plan: what happened stays, the new stages follow, the first in progress.
        milestones.replace(&[Milestone { title: "Find a seat tomorrow evening".into(), done_when: "a seat is shown".into(), by: By::Browser }], "2 failed");
        assert_eq!(
            milestones.items.iter().map(|item| (item.id, item.state)).collect::<Vec<_>>(),
            vec![(1, State::Done), (2, State::Failed), (3, State::Now)]
        );
        assert!(!milestones.halted && milestones.text(false).contains("3. now: Find a seat tomorrow evening."));
    }

    #[test]
    fn a_stage_the_page_does_not_show_done_is_put_back_once() {
        let mut milestones = Milestones::of(&plan());
        milestones.report(&said("done", "Found it."));
        assert!(milestones.send_back(1));
        assert_eq!(milestones.items.iter().map(|item| item.state).collect::<Vec<_>>(), vec![State::Now, State::Waiting, State::Waiting]);
        assert!(milestones.items[0].result.is_empty());
        milestones.report(&said("done", "Found it, really."));
        assert!(!milestones.send_back(1), "the second time the model's word stands");
        assert_eq!(milestones.now().map(|item| item.id), Some(2));
    }

    #[test]
    fn a_run_that_ends_done_has_done_every_stage_of_the_browser() {
        let mut milestones = Milestones::of(&plan());
        assert!(milestones.finish_done());
        assert_eq!(milestones.items.iter().map(|item| item.state).collect::<Vec<_>>(), vec![State::Done, State::Done, State::Waiting]);
        assert!(Milestones::of(&[]).text(false).is_empty());
    }
}
