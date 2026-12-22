//! The platform's clients, each made to count its answers on the run's meter (`crate::meter`): what every model call
//! of a run cost, from the router to the model that drives the page, is what the chat keeps of its ending.

use std::{sync::Arc, time::Duration};

use super::options::Clients;
use crate::{
    decisions::Decisions,
    meter::{Meter, Metered},
    mission::picture::Drawer,
    openrouter::OpenRouter,
    ports::{Decider, Model},
};

/// The run's clients on its meter.
pub(super) struct MeteredClients {
    inner: Arc<dyn Clients>,
    meter: Meter,
}

impl MeteredClients {
    pub(super) fn new(inner: Arc<dyn Clients>, meter: Meter) -> Self {
        Self { inner, meter }
    }

    fn model(&self, model: Box<dyn Model + Send + Sync>) -> Box<dyn Model + Send + Sync> {
        Box::new(Metered::new(model, self.meter.clone()))
    }

    fn decision(&self, decider: Box<dyn Decider + Send + Sync>) -> Box<dyn Decider + Send + Sync> {
        Box::new(Metered::new(decider, self.meter.clone()))
    }
}

impl Clients for MeteredClients {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.model(self.inner.client(model))
    }

    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.model(self.inner.driver(model))
    }

    fn summarizer(&self, model: &str, timeout: Duration) -> Box<dyn Model + Send + Sync> {
        self.model(self.inner.summarizer(model, timeout))
    }

    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        self.inner.keyed(model, effort).metered(self.meter.clone())
    }

    fn meter(&self) -> Option<Meter> {
        Some(self.meter.clone())
    }

    fn openrouter(&self) -> bool {
        self.inner.openrouter()
    }

    fn decisions(&self, model: &str) -> Decisions {
        self.inner.decisions(model).metered(self.meter.clone())
    }

    fn decider(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        self.decision(self.inner.decider(model))
    }

    fn router(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        self.decision(self.inner.router(model))
    }

    fn drawer(&self) -> Result<Drawer, String> {
        self.inner.drawer()
    }
}
