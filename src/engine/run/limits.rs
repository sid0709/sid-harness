//! What a run may use, and how it ends when it has used it up: its time, its money, its tokens and its steps.

use super::*;

/// What the model is told to do as a limit comes near.
const FINISH_NOW: &str = "Finish now: read the answer from what you already have, report \"done\" with it, and say in the answer what you could not confirm. An answer given in time is worth more than a better one that comes too late.";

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
                    "Little time is left for this task (about {:.0} s of {} s). {FINISH_NOW}",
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
        if let Some((used, reason)) = self.spending(s) {
            if used >= 1.0 {
                self.log_event(s, "spending", serde_json::json!({"limit": reason, "used": used, "ended": true}));
                let (what, problem) = match reason {
                    StopReason::CostLimit => ("money", format!("This task cost ${:.2}, the most it may cost", self.spent(s).0 - s.spent_before.0)),
                    _ => ("tokens", format!("This task used {} tokens, the most it may use", self.spent(s).1 - s.spent_before.1)),
                };
                return Some(self.end_run(
                    s,
                    obs,
                    0,
                    Status::Stuck,
                    format!("The {what} this task may use was used up."),
                    StopInfo {
                        reason,
                        problem: format!("{problem}, so the run stopped with the best answer it had."),
                        action: "Let the run go on, or finish the rest yourself.".to_string(),
                    },
                ));
            }
            if used >= self.config.spend_last_at && !s.spend_told {
                s.spend_told = true;
                self.log_event(s, "spending", serde_json::json!({"limit": reason, "used": used, "told": true}));
                s.notes.push(format!("Little is left of what this task may use of model calls ({:.0} % of it is used). {FINISH_NOW}", used * 100.0));
            }
        }
        None
    }

    /// What the run has spent so far, in dollars and in tokens: every call of it, as its meter counts them, else those of its steps.
    pub(super) fn spent(&self, s: &Session) -> (f64, u64) {
        let cost = self.meter.as_ref().map_or(s.usage.cost, |meter| meter.total().cost);
        (cost, s.usage.input_tokens + s.usage.output_tokens)
    }

    /// The share it has used of what it may spend, and the limit that is: of its money and its tokens, the one it is nearer to the
    /// end of. `None` for a run with no such limit.
    fn spending(&self, s: &Session) -> Option<(f64, StopReason)> {
        let (cost, tokens) = self.spent(s);
        let step = if s.driven_steps > 0 { s.driven_cost / f64::from(s.driven_steps) } else { 0.0 };
        let steps = step * f64::from(s.task.persistence.max_steps);
        let money = self.config.cost_limit.map(|most| ((cost - s.spent_before.0) / most.max(steps), StopReason::CostLimit));
        let read = self.config.token_limit.map(|most| ((tokens - s.spent_before.1) as f64 / most as f64, StopReason::TokenLimit));
        money.into_iter().chain(read).filter(|(used, _)| used.is_finite()).max_by(|a, b| a.0.total_cmp(&b.0))
    }
}
