//! A question the run must not go on without an answer to: whether its end meets the request, whether a click pays.

use std::time::SystemTime;

use super::*;
use crate::ports::ErrorKind;
use crate::spoken::Spoken;
use crate::trace::ModelCall;

impl Agent {
    /// Puts `decision` to the decision model and, when that cannot be asked, to the driving model in words (`spoken`), which
    /// the run has just had an answer from. One endpoint that is down is then no reason to take a "done" unread, or to press
    /// a button nobody judged. While the checks rest after a failure (`Session::checker_failed`) the driving model is asked at
    /// once. Each call is logged and counted, named `what` in the trace. The last error when neither answered, or when no
    /// decision model is wired in.
    pub(crate) fn decide_surely(&self, s: &mut Session, decision: Decision, what: &str) -> Result<Verdicts, Error> {
        if !self.checks_available() {
            return Err(Error::new(ErrorKind::Other, "no decision model is wired in"));
        }
        if self.checks_on(s)
            && let Some(decider) = self.decider_for(s)
        {
            match counted(s, decider.as_ref(), decision.clone(), what) {
                Ok(verdicts) => {
                    s.checker_failures = 0;
                    return Ok(verdicts);
                }
                Err(error) => {
                    s.checker_failed();
                    self.log_event(s, "checker_failed", json!({"rule": decision.rule, "error": clip(&error.to_string(), 200)}));
                }
            }
        }
        let driving = self.logged(s, Arc::new(Spoken::new(Box::new(Arc::clone(&self.model)))));
        counted(s, driving.as_ref(), decision, what)
    }
}

/// One call to a decision model, kept for the trace, its usage counted.
fn counted(s: &mut Session, decider: &dyn Decider, decision: Decision, what: &str) -> Result<Verdicts, Error> {
    let started = SystemTime::now();
    let answered = decider.decide(decision);
    s.pending_calls.push(ModelCall::decision(what, answered.as_ref(), started));
    let verdicts = answered?;
    s.usage.add(verdicts.usage);
    Ok(verdicts)
}
