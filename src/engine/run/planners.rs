//! Which of the run's models plans a step, and what the step ends with when none of them could.

use std::collections::VecDeque;

use super::*;

/// How many failures in a row the driving model is asked again after, at the very next step: a request that was lost once says
/// little of the next. From the second on it rests (`session::Failing`), when another model stands in for it: a provider that
/// answered nothing cost a run two minutes at every step, for as long as it was down.
const FORGIVEN: u32 = 1;

/// A model a step may be asked of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Planner {
    /// The one that drives the run.
    Driving,
    /// The one a step goes to once the run goes round in circles (`Agent::with_escalation`).
    Stronger,
    /// The one that takes a step the driving model failed (`Agent::with_stand_in`).
    StandIn,
}

impl Planner {
    fn name(self) -> &'static str {
        match self {
            Planner::Driving => "driving model",
            Planner::Stronger => "stronger model",
            Planner::StandIn => "stand-in model",
        }
    }
}

/// How a model failed a step: its call did, or its reply never fitted.
#[derive(Debug)]
pub(super) enum Failure {
    Call(Error),
    Reply(String),
}

impl Failure {
    /// What `recover::ask` gave up with: how, what it cost, and the calls made.
    pub(super) fn of(error: recover::AskError) -> (Failure, Usage, Vec<recover::Call>) {
        match error {
            recover::AskError::Model { error, calls } => (Failure::Call(error), Usage::default(), calls),
            recover::AskError::Reply { why, usage, calls } => (Failure::Reply(why), usage, calls),
        }
    }

    /// Whether the model turned the prompt down for its length, which says nothing of how it answers another.
    pub(super) fn for_length(&self) -> bool {
        matches!(self, Failure::Call(error) if error.kind == ErrorKind::ContextWindow)
    }

    fn words(&self) -> &str {
        match self {
            Failure::Call(error) => &error.message,
            Failure::Reply(why) => why,
        }
    }
}

/// What a step ends with once every model it was asked of failed: as the driving model did, in its own kind, with how each of the
/// others did after it. What is no failure of a model (`ErrorKind::Other`: the person stopped the run) is said once.
pub(super) fn all_failed(mut failures: Vec<(Planner, Failure)>) -> StepError {
    let at = failures.iter().position(|(planner, _)| *planner == Planner::Driving).unwrap_or(0);
    let (_, own) = failures.remove(at);
    let others: String = failures
        .iter()
        .filter(|(_, failure)| !matches!(failure, Failure::Call(error) if error.kind == ErrorKind::Other && error.message == own.words()))
        .map(|(planner, failure)| format!("; the {} failed too: {}", planner.name(), failure.words()))
        .collect();
    match own {
        Failure::Call(error) => StepError::Model(Error::new(error.kind, error.message + &others)),
        Failure::Reply(why) => StepError::Reply(why + &others),
    }
}

impl Agent {
    /// The models a step is asked of, in order, each only when the one before it failed. A step the run is `stuck` at begins with the
    /// stronger model. A driving model that fails leaves the step to the stand-in, or with none wired in to the stronger model, so
    /// that a run does not end on the one model that did not answer while it has another to ask; one that rests for its failures is
    /// asked after the stand-in, not before it.
    pub(super) fn planners(&self, s: &Session, stuck: bool) -> VecDeque<Planner> {
        let rests = self.driver_rests(s);
        // The driving model itself, asked to think, is down when the driving model is.
        let stuck = stuck && !(rests && self.escalation.as_ref().is_some_and(|stronger| stronger.name() == self.model.name()));
        let after = match (&self.stand_in, &self.escalation) {
            (Some(_), _) => Some(Planner::StandIn),
            (None, Some(_)) if !stuck => Some(Planner::Stronger),
            _ => None,
        };
        let order = if rests { [after, Some(Planner::Driving)] } else { [Some(Planner::Driving), after] };
        stuck.then_some(Planner::Stronger).into_iter().chain(order.into_iter().flatten()).collect()
    }

    pub(super) fn planner_model(&self, planner: Planner) -> &(dyn Model + Send + Sync) {
        let other = match planner {
            Planner::Driving => None,
            Planner::Stronger => self.escalation.as_deref(),
            Planner::StandIn => self.stand_in.as_deref(),
        };
        other.unwrap_or(self.model.as_ref())
    }

    /// The driving model answered, or failed, the step being planned.
    pub(super) fn driver_told(&self, s: &mut Session, answered: bool) {
        if answered {
            s.driver.answered();
        } else {
            s.driver.failed(s.step + 1, FORGIVEN);
        }
    }

    /// Whether the driving model rests for its failures at the step being planned, another standing in for it.
    pub(crate) fn driver_rests(&self, s: &Session) -> bool {
        self.stand_in.is_some() && s.driver.rests(s.step + 1)
    }

    /// The model to ask in passing, beside the steps: the driving one, or while it rests the one that stands in for it.
    pub(crate) fn answering(&self, s: &Session) -> Arc<dyn Model + Send + Sync> {
        match &self.stand_in {
            Some(stand_in) if self.driver_rests(s) => Arc::clone(stand_in),
            _ => Arc::clone(&self.model),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_ends_as_its_driving_model_did_with_how_the_others_did_and_a_run_stopped_says_so_once() {
        let call = |kind, words: &str| Failure::Call(Error::new(kind, words));
        let ends = |failures| match all_failed(failures) {
            StepError::Model(error) => (Some(error.kind), error.message),
            StepError::Reply(why) => (None, why),
            other => panic!("{other}"),
        };
        let timeout = || call(ErrorKind::Transport, "timeout");
        assert_eq!(
            ends(vec![(Planner::Stronger, call(ErrorKind::Server, "overloaded")), (Planner::Driving, timeout()), (Planner::StandIn, Failure::Reply("no JSON".into()))]),
            (Some(ErrorKind::Transport), "timeout; the stronger model failed too: overloaded; the stand-in model failed too: no JSON".to_string())
        );
        assert_eq!(ends(vec![(Planner::Driving, Failure::Reply("no JSON".into())), (Planner::StandIn, timeout())]), (None, "no JSON; the stand-in model failed too: timeout".to_string()));
        let stopped = || call(ErrorKind::Other, "Stopped.");
        assert_eq!(ends(vec![(Planner::Driving, stopped()), (Planner::StandIn, stopped())]), (Some(ErrorKind::Other), "Stopped.".to_string()));
    }
}
