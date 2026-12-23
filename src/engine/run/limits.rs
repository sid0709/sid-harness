//! What a run may use, and how it ends when it has used it up: its time and its steps. What it costs and how much it reads have no
//! limit: a long task would end for having been long.

use super::*;

impl Agent {
    /// The step that ends a run which has used up what it was given, with the best answer it has; `None` while there is some left,
    /// the model told as it runs down.
    pub(super) fn over_limit(&self, s: &mut Session, obs: &Observation) -> Option<Step> {
        // The time given for the task, when it has one: the model is told as it runs down, and at the end the run gives the best-supported
        // answer it has, not none.
        if let Some(budget) = self.config.budget.filter(|budget| !budget.is_zero()) {
            let used = s.created.elapsed().unwrap_or_default().as_secs_f64() / budget.as_secs_f64();
            if used >= self.config.budget_end_at {
                self.log_event(s, "deadline", serde_json::json!({"used": used, "ended": true}));
                return Some(self.end_run(
                    s,
                    obs,
                    0,
                    Status::Stuck,
                    format!("The time given for this task ({} s) was used up.", budget.as_secs()),
                    StopInfo {
                        reason: StopReason::TimeLimit,
                        problem: format!("The {} seconds given for this task ran out, so the run stopped with the best answer it had.", budget.as_secs()),
                        action: "Let the run go on with more time, or finish the rest yourself.".to_string(),
                    },
                ));
            }
            if used >= self.config.budget_last_at && !s.time_told_last {
                s.time_told_last = true;
                self.log_event(s, "deadline", serde_json::json!({"used": used, "told": "last"}));
                s.notes.push(format!(
                    "Little time is left for this task (about {:.0} s of {} s). Finish now: read the answer from what you already have, report \"done\" with it, and say in the answer what you could not confirm. An answer given in time is worth more than a better one that comes too late.",
                    (budget.as_secs_f64() * (1.0 - used)).max(0.0),
                    budget.as_secs()
                ));
            } else if used >= self.config.budget_converge_at && !s.time_told_half {
                s.time_told_half = true;
                self.log_event(s, "deadline", serde_json::json!({"used": used, "told": "half"}));
                s.notes.push(format!(
                    "About half of the {} s given for this task is used. Begin to converge: stop widening the search for what is already supported, pick the strongest candidate, and check it.",
                    budget.as_secs()
                ));
            }
        }
        if s.at_step_limit() {
            return Some(self.end_run(
                s,
                obs,
                0,
                Status::Stuck,
                format!("The run reached its limit of {} steps.", s.step_limit),
                StopInfo {
                    reason: StopReason::StepLimit,
                    problem: format!("This task took more than {} steps, so the run stopped.", s.step_limit),
                    action: "Finish the rest yourself, or let the run go on with more steps.".to_string(),
                },
            ));
        }
        None
    }
}
