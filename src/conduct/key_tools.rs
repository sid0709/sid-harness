//! The run's tools with the requests of the person's Key Vault (`keys::request`, the app's docs/diary-memory-keys.md
//! §6.5): a call of a key's tool that names an address is sent here, to the key's hosts only, its value read from the
//! platform's store and taken out of the answer; every other call is the platform's, as before.

use std::sync::Arc;

use serde_json::Value;

use crate::{
    keys::{self, KeyAsk, KeyEntry, KeyValues, request},
    tools::{Tool, ToolPort},
};

pub(crate) struct WithKeys<'a> {
    platform: &'a dyn ToolPort,
    entries: Vec<KeyEntry>,
    values: Option<Arc<dyn KeyValues>>,
    sender: Box<request::Sender>,
}

impl<'a> WithKeys<'a> {
    pub(crate) fn new(platform: &'a dyn ToolPort, entries: Vec<KeyEntry>, values: Option<Arc<dyn KeyValues>>, sender: Box<request::Sender>) -> Self {
        WithKeys { platform, entries, values, sender }
    }

    /// The entry a key's tool stands for.
    fn entry(&self, tool: &Tool) -> Option<&KeyEntry> {
        let name = tool.id.strip_prefix(keys::TOOL_PREFIX)?;
        self.entries.iter().find(|entry| entry.name == name)
    }
}

impl ToolPort for WithKeys<'_> {
    fn approved_read(&self, tool: &Tool) -> bool {
        match self.entry(tool) {
            // A key the person lets go without asking is sent without asking; any other is asked about.
            Some(entry) => entry.asks() == KeyAsk::Never,
            None => self.platform.approved_read(tool),
        }
    }

    fn writes(&self, tool: &Tool) -> bool {
        self.entry(tool).is_none() && self.platform.writes(tool)
    }

    fn changes(&self, tool: &Tool, arguments: &Value) -> bool {
        self.entry(tool).is_none() && self.platform.changes(tool, arguments)
    }

    fn refusal(&self, tool: &Tool, arguments: &Value) -> Option<String> {
        match self.entry(tool) {
            Some(entry) => request::refusal(entry, arguments),
            None => self.platform.refusal(tool, arguments),
        }
    }

    fn call(&self, tool: &Tool, arguments: Value) -> Result<String, String> {
        let Some(entry) = self.entry(tool) else {
            return self.platform.call(tool, arguments);
        };
        let values = self.values.as_ref().ok_or("This platform keeps no Key Vault to read the value from.")?;
        request::send(entry, &arguments, values.as_ref(), &*self.sender)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zeroize::Zeroizing;

    use super::*;
    use crate::{keys::KeyKind, resource::ResourceKind};

    struct Platform;

    impl ToolPort for Platform {
        fn approved_read(&self, _: &Tool) -> bool {
            true
        }
        fn call(&self, tool: &Tool, _: Value) -> Result<String, String> {
            Ok(format!("the platform called {}", tool.id))
        }
    }

    struct One;

    impl KeyValues for One {
        fn value(&self, _: &str, _: &str) -> Option<Zeroizing<String>> {
            Some(Zeroizing::new("sk-weather-12345678".into()))
        }
        fn set(&self, _: &str, _: &str, _: &str) -> bool {
            true
        }
        fn delete(&self, _: &str, _: &str) {}
    }

    #[test]
    fn a_key_s_request_is_sent_by_the_harness_and_every_other_call_is_the_platform_s() {
        let entry = KeyEntry {
            name: "weather".into(),
            label: "Weather API".into(),
            kind: KeyKind::Token,
            parts: vec!["value".into()],
            sites: vec!["api.weather.example".into()],
            http: true,
            ask: KeyAsk::OncePerTask,
            ..KeyEntry::default()
        };
        let sender: Box<request::Sender> = Box::new(|_, _, headers, _| Ok((200, headers[0].1.clone())));
        let tools = WithKeys::new(&Platform, vec![entry], Some(Arc::new(One)), sender);
        let key = Tool { id: "key-weather".into(), title: "Key · Weather API".into(), description: String::new(), kind: ResourceKind::Key, reaches: Vec::new() };
        let app = Tool { id: "gmail-1".into(), kind: ResourceKind::App, ..key.clone() };
        assert!(!tools.approved_read(&key), "asked once a task: not a read let through");
        assert!(tools.approved_read(&app));
        let asked = json!({"url": "https://api.weather.example/v1", "headers": {"X-Key": "{{value}}"}});
        assert_eq!(tools.call(&key, asked.clone()).unwrap(), "HTTP 200\n[private]");
        assert_eq!(tools.call(&app, json!({})).unwrap(), "the platform called gmail-1");
        assert!(tools.refusal(&key, &json!({"url": "https://evil.example/"})).is_some());
        let none = WithKeys::new(&Platform, Vec::new(), None, Box::new(|_, _, _, _| Ok((200, String::new()))));
        assert_eq!(none.call(&key, asked).unwrap(), "the platform called key-weather", "no entry, no key");
    }
}
