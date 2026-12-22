//! How a run ends for a click the page refused for a reason that is no answer of the person's: on the page's own sentence, once one
//! other cause was looked at. A "done" is not touched here: it keeps its proof.

use super::{Session, told};
use crate::model::Reply;
use crate::observe::Observation;
use crate::run::Status;
use crate::task::StopReason;

/// Whether a stop for this reason is one for a page that would not do what was asked of it.
pub(in crate::engine::gate) fn ends_for(reason: StopReason) -> bool {
    matches!(reason, StopReason::AccountRejected | StopReason::Unavailable | StopReason::PageProblem | StopReason::Other)
}

impl Session {
    /// Whether the page in view stands by a refusal for another reason than an answer.
    pub(crate) fn refused_for_another_reason(&self, obs: &Observation) -> bool {
        self.refusal_here(obs).is_some_and(|refusal| refusal.other)
    }

    /// The note that sends a stop for such a refusal back, when it comes at the very look the page first gave that reason at;
    /// later it stands, and the page need not be gone through for it.
    pub(in crate::engine::gate) fn send_back_refused(&mut self) -> Option<String> {
        let refusal = self.refusal.as_mut().filter(|refusal| refusal.same == 1 && refusal.looks == 0 && !refusal.sent_back)?;
        refusal.sent_back = true;
        Some(told::check_one_cause(refusal))
    }

    /// Puts the page's sentence into what a stop reports, when the model left it out: the person reads what the site said, not
    /// only what the model made of it.
    pub(in crate::engine::gate) fn quote_refusal(&self, obs: &Observation, reply: &mut Reply) {
        if !matches!(reply.status, Status::Stuck | Status::NeedPerson) || !self.refused_for_another_reason(obs) {
            return;
        }
        let Some(said) = self.refusal.as_ref().map(|refusal| refusal.said.as_str()).filter(|said| !said.is_empty()) else { return };
        if let Some(stop) = reply.stop.as_mut().filter(|stop| ends_for(stop.reason))
            && !crate::page::squeeze(&stop.problem).contains(said)
        {
            stop.problem = format!("{} ({})", stop.problem.trim(), told::quote(said)).trim().to_string();
        }
    }
}
