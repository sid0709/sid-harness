//! The calls of connected tools the model asked for beside actions. The actions go out first, on the page they were planned on, and the
//! calls follow at the look after them with no model call between: the model reads at one look what the page did and what the tools
//! answered. The actions of such an answer were dropped before, with no word of it: in 186 answers of the saved runs, and 137 of them had
//! to plan the same again (2026-12-24).

use super::*;
use crate::observe::{ActionResult, Observation};

/// Why calls beside a plan that did not run whole are not made: one of them may be there to record what the plan was to do.
pub(crate) const NOT_WHOLE: &str = "not all of that plan was carried out";
/// Why the calls still to be made are let go when the person writes: their words come first.
pub(crate) const PERSON_WROTE: &str = "the person wrote to you meanwhile";

impl Session {
    /// Lets go of the calls that are still to be made and tells the model: it counts on none of them, and asks again for what it needs.
    pub(crate) fn drop_calls(&mut self, why: &str) {
        let calls: Vec<ToolChoice> = self.after_plan.drain(..).chain(self.queued_tools.drain(..)).collect();
        if calls.is_empty() {
            return;
        }
        let titles: Vec<String> = calls
            .iter()
            .map(|call| format!("{:?}", self.task.tools.iter().find(|tool| tool.id == call.id).map_or(call.id.as_str(), |tool| tool.title.as_str())))
            .collect();
        self.notes.push(format!("Asked for with your last plan and not called, because {why}: {}. Call again what is still needed.", titles.join(", ")));
    }

    /// Asks for the next of the calls that wait their turn, the ones that cannot be made left out (a note says why).
    pub(crate) fn next_queued(&mut self) -> Option<Question> {
        while let Some(choice) = self.queued_tools.pop_front() {
            let question = self.request_tool(choice);
            if question.is_some() {
                return question;
            }
        }
        None
    }
}

impl Agent {
    /// The step that makes the calls asked for beside the plan that has just run. None when there are none, and when the plan did not run
    /// whole (an action failed, or the page refused what it sent): then they are let go, and the model, which looks next, is told.
    pub(crate) fn calls_after_plan(&self, s: &mut Session, obs: &Observation, results: &[ActionResult], ran: &[ActionResult]) -> Option<Step> {
        if s.after_plan.is_empty() {
            return None;
        }
        if !s.inbox.is_empty() {
            s.drop_calls(PERSON_WROTE);
            return None;
        }
        let done = s.sent_actions.is_empty() || (!ran.is_empty() && ran.iter().all(|result| result.ok));
        if !s.plan.is_empty() || !done || s.refused_now(obs) {
            s.drop_calls(NOT_WHOLE);
            return None;
        }
        s.queued_tools = std::mem::take(&mut s.after_plan);
        let question = s.next_queued()?;
        // What the actions did is told at the look the model answers. What the tools answer is progress, whatever the page did: such a
        // step is no stall (`run::look`).
        s.carried = results.to_vec();
        s.last_plan_read_only = true;
        Some(Step { status: Status::Working, message: s.message.clone(), number: s.step, usage: s.usage, questions: vec![question], waiting_for_tool: true, ..Step::default() })
    }

    /// The next of the calls asked for together, to be made with no look at the page between them: nothing is done to it meanwhile. None
    /// when there is none left, while one is still open, and once the person wrote: the run looks first then.
    pub fn next_call(&self, id: &str) -> Option<Question> {
        let session = self.session(id)?;
        let mut s = session.lock().unwrap();
        if s.finished || s.pending_tool.is_some() || s.tool_running || !s.inbox.is_empty() {
            return None;
        }
        s.next_queued()
    }
}
