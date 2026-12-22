//! A key's model clients (docs/agent-core.md H4.1 in the app): every model a run asks, on OpenRouter, on OpenAI, or on
//! a model server of the person's own that speaks OpenAI's API. The phones run on a key. Sid's desktop also runs on a
//! plan's program, which only it has, and makes a key's clients the same way (`agent_settings/provider.rs` and
//! `sidebar/agent/options.rs` in the app).

use std::time::Duration;

use zeroize::Zeroizing;

use super::options::Clients;
use crate::{
    decisions::Decisions,
    mission::picture::Drawer,
    openrouter::{OpenRouter, Transport, UreqTransport},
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
}

impl KeyClients {
    /// A server of the person's own may need no key: its calls carry `local` then, as Sid's desktop sends them.
    pub fn new(provider: KeyProvider, key: impl Into<String>, server: Option<String>) -> Self {
        let key = key.into();
        let key = if key.trim().is_empty() && server.is_some() { "local".to_owned() } else { key };
        Self { provider, key: Zeroizing::new(key), server }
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
        let client = OpenRouter::new(self.key.as_str(), model, self.endpoint(), reasoning, transport);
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

    /// A key's models are asked for no reasoning, since the efforts of one company's models are not another's.
    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.client(model)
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
    use super::*;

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
    fn a_server_of_ones_own_takes_the_decisions_too_and_needs_no_key() {
        let own = KeyClients::new(KeyProvider::OpenRouter, " ", Some("http://127.0.0.1:8080/v1".into()));
        assert_eq!(own.drawer().unwrap().bearer.as_str(), "Bearer local");
        assert!(!own.openrouter(), "it serves neither the web search nor another company's model");
        // Asked in words of the server's chat model, not on a provider's Decisions API.
        assert_eq!(own.decider("model-d").name(), "model-d");
        assert_eq!(own.router("model-d").name(), "model-d");

        let keyed = KeyClients::new(KeyProvider::OpenRouter, "k1", None);
        assert_eq!(keyed.drawer().unwrap().bearer.as_str(), "Bearer k1");
        assert_eq!(keyed.decider("").name(), "~typesafe/jev-latest", "the provider's own decision model");
        assert!(KeyClients::new(KeyProvider::OpenAi, "", None).drawer().unwrap().bearer.as_str() == "Bearer ");
    }
}
