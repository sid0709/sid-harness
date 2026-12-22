//! How a model the run asks has been failing, and how long it is let rest for it.

/// How many times a rest doubles, at most: 32 steps.
const MAX_REST_DOUBLINGS: u32 = 5;

/// A model's failures in a row. One that is down is not waited for at every step, and one that answers again is asked again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Failing {
    /// How many times in a row it failed.
    pub times: u32,
    /// The step from which it is asked again.
    pub until: u32,
}

impl Failing {
    /// It failed once more, at `step`: it rests until the run is two steps on, twice as many at each failure in a row. The first
    /// `forgiven` of them cost it no rest.
    pub(crate) fn failed(&mut self, step: u32, forgiven: u32) {
        self.times += 1;
        let doublings = self.times.saturating_sub(forgiven).min(MAX_REST_DOUBLINGS);
        if doublings > 0 {
            self.until = step + 2u32.pow(doublings);
        }
    }

    pub(crate) fn answered(&mut self) {
        self.times = 0;
    }

    pub(crate) fn rests(&self, step: u32) -> bool {
        step < self.until
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rest_doubles_with_each_failure_in_a_row_and_an_answer_ends_the_row() {
        let mut model = Failing::default();
        assert!(!model.rests(0));
        model.failed(3, 0);
        assert!(model.rests(4) && !model.rests(5));
        model.failed(5, 0);
        assert!(model.rests(8) && !model.rests(9));
        for _ in 0..40 {
            model.failed(9, 0);
        }
        assert_eq!(model.until, 9 + 32, "no rest is longer than 32 steps");
        model.answered();
        model.failed(50, 0);
        assert_eq!(model, Failing { times: 1, until: 52 });
        // The failures forgiven are asked again at the very next step.
        let mut forgiven = Failing::default();
        forgiven.failed(1, 1);
        assert!(!forgiven.rests(2));
        forgiven.failed(2, 1);
        assert!(forgiven.rests(3) && !forgiven.rests(4));
    }
}
