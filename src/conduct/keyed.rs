//! A key's model clients (docs/agent-core.md H4.1 in the app): every model a run asks, on OpenRouter, on OpenAI, or on
//! a model server of the person's own that speaks OpenAI's API. The phones run on a key. Sid's desktop also runs on a
//! plan's program, which only it has, and makes a key's clients the same way (`agent_settings/provider.rs` and
//! `sidebar/agent/options.rs` in the app).

use std::time::Duration;

use zeroize::Zeroizing;

use super::options::{Clients, THINKING};
use crate::{
    decisions::Decisions,
    mission::picture::Drawer,
    openrouter::{OpenRouter, Session, Transport, UreqTransport},
    ports::{Decider, Model},
    spoken::{SERVER_CHECK_LIMIT, SERVER_ROUTE_LIMIT, Spoken},
};

/// The provider a key is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyProvider {
    OpenRouter,
    OpenAi,
}

/// The run's clients on a key.
pub struct KeyClients {
    provider: KeyProvider,
    key: Zeroizing<String>,
    /// A model server of the person's own, which takes every call.
    server: Option<String>,
    /// The name the calls of the run go under, with those of the helpers it gives parts of its task to.
    session: Option<Session>,
    /// Whether the driving model thinks before each step.
    thinks: bool,
}

impl KeyClients {
    /// A server of the person's own may need no key: its calls carry `local` then, as Sid's desktop sends them.
    pub fn new(provider: KeyProvider, key: impl Into<String>, server: Option<String>) -> Self {
        let key = key.into();
        let key = if key.trim().is_empty() && server.is_some() { "local".to_owned() } else { key };
        Self { provider, key: Zeroizing::new(key), server, session: Session::new(), thinks: false }
    }

    /// The same clients, with a driving model that thinks before each step (`THINKING`), when the person turned that on.
    pub fn thinking_driver(mut self, on: bool) -> Self {
        self.thinks = on;
        self
    }

    /// How much the driving model is asked to think: not at all, unless the person turned it on. A server of the person's own
    /// is asked for none, as in its other calls.
    fn driving_effort(&self) -> &'static str {
        if self.thinks && self.server.is_none() { THINKING } else { "none" }
    }

    /// Where the calls go: the person's own server, else the provider's.
    fn endpoint(&self) -> &str {
        if let Some(server) = &self.server {
            return server;
        }
        match self.provider {
            KeyProvider::OpenRouter => "https://openrouter.ai/api/v1",
            KeyProvider::OpenAi => "https://api.openai.com/v1",
        }
    }

    /// A model for `model` that asks for the reasoning effort given (empty sends none) and gives a call up after
    /// `timeout`, or after the usual time when there is none.
    fn engine(&self, model: &str, reasoning: &str, timeout: Option<Duration>) -> OpenRouter {
        let transport: Box<dyn Transport + Send + Sync> = match timeout {
            Some(limit) => Box::new(UreqTransport::with_timeout(limit)),
            None => Box::new(UreqTransport::default()),
        };
        self.client_with(model, reasoning, transport)
    }

    fn client_with(&self, model: &str, reasoning: &str, transport: Box<dyn Transport + Send + Sync>) -> OpenRouter {
        let mut client = OpenRouter::new(self.key.as_str(), model, self.endpoint(), reasoning, transport);
        if let Some(session) = &self.session {
            client = client.in_session_of(session);
        }
        match self.provider {
            KeyProvider::OpenRouter => client,
            KeyProvider::OpenAi => client.for_openai(),
        }
    }

    fn bearer(&self) -> Zeroizing<String> {
        Zeroizing::new(format!("Bearer {}", self.key.as_str()))
    }
}

impl Clients for KeyClients {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        Box::new(self.engine(model, "none", None))
    }

    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        match self.driving_effort() {
            "none" => self.client(model),
            effort => self.thinking(model, effort),
        }
    }

    fn summarizer(&self, model: &str, timeout: Duration) -> Box<dyn Model + Send + Sync> {
        Box::new(self.engine(model, "none", Some(timeout)))
    }

    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        self.client_with(model, effort, Box::new(UreqTransport::default()))
    }

    /// A server of the person's own takes every call, whichever provider's key stands beside it.
    fn openrouter(&self) -> bool {
        self.provider == KeyProvider::OpenRouter && self.server.is_none()
    }

    fn decisions(&self, model: &str) -> Decisions {
        Decisions::new(self.provider == KeyProvider::OpenRouter, self.bearer(), model)
    }

    /// A provider's decision model is asked on its Decisions API. A server of the person's own has none, and every call
    /// goes to it: its chat model is asked in words.
    fn decider(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        if self.server.is_some() {
            return Box::new(Spoken::new(Box::new(self.engine(model, "none", Some(SERVER_CHECK_LIMIT)))));
        }
        Box::new(self.decisions(model))
    }

    fn router(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        if self.server.is_some() {
            return Box::new(Spoken::new(Box::new(self.engine(model, "none", Some(SERVER_ROUTE_LIMIT)))));
        }
        Box::new(self.decisions(model).routing())
    }

    /// A key draws with its own provider, or the person's server.
    fn drawer(&self) -> Result<Drawer, String> {
        Ok(Drawer { endpoint: self.endpoint().to_owned(), openai: self.provider == KeyProvider::OpenAi, bearer: self.bearer() })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::Value;

    use super::*;
    use crate::{
        openrouter::HttpResponse,
        ports::{Error, ModelRequest},
    };

    #[test]
    fn a_key_goes_to_its_provider_or_to_the_persons_own_server() {
        let openrouter = KeyClients::new(KeyProvider::OpenRouter, "k1", None);
        let drawer = openrouter.drawer().unwrap();
        assert_eq!((drawer.endpoint.as_str(), drawer.openai, drawer.bearer.as_str()), ("https://openrouter.ai/api/v1", false, "Bearer k1"));
        assert!(openrouter.openrouter());

        let openai = KeyClients::new(KeyProvider::OpenAi, "k2", None);
        let drawer = openai.drawer().unwrap();
        assert_eq!((drawer.endpoint.as_str(), drawer.openai), ("https://api.openai.com/v1", true));
        assert!(!openai.openrouter());

        let own = KeyClients::new(KeyProvider::OpenAi, "k3", Some("http://127.0.0.1:8080/v1".into()));
        assert_eq!(own.drawer().unwrap().endpoint, "http://127.0.0.1:8080/v1");
        assert_eq!(own.client("model-a").name(), "model-a");
    }

    #[test]
    fn the_driving_model_thinks_only_when_the_person_turned_it_on() {
        let key = || KeyClients::new(KeyProvider::OpenRouter, "k1", None);
        assert_eq!(key().driving_effort(), "none");
        assert_eq!(key().thinking_driver(true).driving_effort(), THINKING);
        let own = KeyClients::new(KeyProvider::OpenAi, "k3", Some("http://127.0.0.1:8080/v1".into()));
        assert_eq!(own.thinking_driver(true).driving_effort(), "none", "what such a server takes is not known");
    }

    /// The driver of a run and those of its helpers are made by the one value their options share: all their calls go under one
    /// name, and those of another run under another.
    #[test]
    fn the_clients_of_a_run_share_a_session_and_those_of_another_do_not() {
        struct Kept(Arc<Mutex<Vec<Value>>>);
        impl Transport for Kept {
            fn post(&self, _url: &str, _bearer: &str, body: &[u8]) -> Result<HttpResponse, Error> {
                self.0.lock().unwrap().push(serde_json::from_slice::<Value>(body).unwrap()["session_id"].clone());
                Ok(HttpResponse { status: 200, body: r#"{"choices":[{"message":{"content":"{}"}}]}"#.into(), retry_after: None })
            }
        }
        let sent = Arc::new(Mutex::new(Vec::new()));
        let (run, other) = (KeyClients::new(KeyProvider::OpenRouter, "k1", None), KeyClients::new(KeyProvider::OpenRouter, "k1", None));
        for (clients, model) in [(&run, "driving"), (&run, "driving"), (&run, "thinking"), (&other, "driving")] {
            let client = clients.client_with(model, "", Box::new(Kept(sent.clone())));
            client.complete(ModelRequest::default()).unwrap();
        }
        let sent = sent.lock().unwrap();
        assert!(sent[0].is_string() && sent[1] == sent[0] && sent[2] == sent[0], "{sent:?}");
        assert!(sent[3].is_string() && sent[3] != sent[0], "{sent:?}");
    }

    #[test]
    fn a_server_of_ones_own_takes_the_decisions_too_and_needs_no_key() {
        let own = KeyClients::new(KeyProvider::OpenRouter, " ", Some("http://127.0.0.1:8080/v1".into()));
        assert_eq!(own.drawer().unwrap().bearer.as_str(), "Bearer local");
        assert!(!own.openrouter(), "it serves neither the web search nor another company's model");
        // Asked in words of the server's chat model, not on a provider's Decisions API, whose models have names of their own.
        assert_eq!((own.decider("").name(), own.router("").name()), ("", ""));
        assert_eq!((own.decider("model-d").name(), own.router("model-d").name()), ("model-d", "model-d"));

        let keyed = KeyClients::new(KeyProvider::OpenRouter, "k1", None);
        assert_eq!(keyed.drawer().unwrap().bearer.as_str(), "Bearer k1");
        assert_eq!((keyed.decider("").name(), keyed.router("").name()), ("~typesafe/jev-latest", "~typesafe/jev-latest"), "the provider's own decision model");
        assert!(KeyClients::new(KeyProvider::OpenAi, "", None).drawer().unwrap().bearer.as_str() == "Bearer ");
    }
}
