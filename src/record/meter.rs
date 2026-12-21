//! What the model calls of one run cost, added up as they answer. A run gives every client it makes the same meter
//! (`conduct::metered`): the router, the reader of the request, the planner, the writer of an answer, the model that
//! drives the page, the decision model and the web search all add to it. Its total is what the chat's thread keeps of
//! the run's ending, so the person sees what each task cost.

use std::sync::{Arc, Mutex};

use crate::ports::{
    Decider, Decision, Error, Model, ModelRequest, ModelResponse, Usage, Verdicts,
};

/// The calls' tokens and dollars so far, shared by every client of one run.
#[derive(Clone, Debug, Default)]
pub struct Meter(Arc<Mutex<Usage>>);

impl Meter {
    /// One call answered: what it cost is added.
    pub fn add(&self, usage: Usage) {
        self.0.lock().unwrap_or_else(|error| error.into_inner()).add(usage);
    }

    /// What every call so far cost.
    pub fn total(&self) -> Usage {
        *self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

/// A model or decision model whose answers are counted on a meter.
pub struct Metered<T> {
    inner: T,
    meter: Meter,
}

impl<T> Metered<T> {
    pub fn new(inner: T, meter: Meter) -> Self {
        Self { inner, meter }
    }
}

impl<M: Model + ?Sized> Model for Metered<Box<M>> {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let answered = self.inner.complete(request);
        if let Ok(response) = &answered {
            self.meter.add(response.usage);
        }
        answered
    }

    fn complete_streaming(&self, request: ModelRequest, on_text: &mut dyn FnMut(&str)) -> Result<ModelResponse, Error> {
        let answered = self.inner.complete_streaming(request, on_text);
        if let Ok(response) = &answered {
            self.meter.add(response.usage);
        }
        answered
    }

    fn name(&self) -> &str {
        self.inner.name()
    }
}

impl<D: Decider + ?Sized> Decider for Metered<Box<D>> {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let answered = self.inner.decide(decision);
        if let Ok(verdicts) = &answered {
            self.meter.add(verdicts.usage);
        }
        answered
    }

    fn name(&self) -> &str {
        self.inner.name()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ErrorKind;

    struct Priced(f64);

    impl Model for Priced {
        fn complete(&self, _: ModelRequest) -> Result<ModelResponse, Error> {
            if self.0 < 0. {
                return Err(Error::new(ErrorKind::Transport, "down"));
            }
            Ok(ModelResponse { usage: Usage { input_tokens: 10, cost: self.0, ..Usage::default() }, ..ModelResponse::default() })
        }

        fn name(&self) -> &str {
            "priced"
        }
    }

    impl Decider for Priced {
        fn decide(&self, _: Decision) -> Result<Verdicts, Error> {
            Ok(Verdicts { usage: Usage { output_tokens: 2, cost: self.0, ..Usage::default() }, ..Verdicts::default() })
        }

        fn name(&self) -> &str {
            "priced"
        }
    }

    #[test]
    fn every_answer_of_every_client_adds_to_the_one_meter() {
        let meter = Meter::default();
        let model = Metered::new(Box::new(Priced(0.01)) as Box<dyn Model + Send + Sync>, meter.clone());
        let decider = Metered::new(Box::new(Priced(0.0025)) as Box<dyn Decider + Send + Sync>, meter.clone());
        let failing = Metered::new(Box::new(Priced(-1.)) as Box<dyn Model + Send + Sync>, meter.clone());
        model.complete(ModelRequest::default()).unwrap();
        model.complete_streaming(ModelRequest::default(), &mut |_| {}).unwrap();
        decider.decide(Decision::default()).unwrap();
        assert!(failing.complete(ModelRequest::default()).is_err(), "a failed call costs nothing known");
        let total = meter.total();
        assert!((total.cost - 0.0225).abs() < 1e-12, "{}", total.cost);
        assert_eq!((total.input_tokens, total.output_tokens), (20, 2));
        assert_eq!(model.name(), "priced");
    }
}
