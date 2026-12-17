//! A token of the Key Vault sent in a request the model writes (the app's docs/diary-memory-keys.md §6.5): only to an
//! https host of the key's sites, with `{{value}}` filled in the headers or the body (never the address), and the
//! answer given to the model with the value taken out. A call to another host fails before anyone is asked.

use std::{collections::BTreeMap, time::Duration};

use serde::Deserialize;
use serde_json::Value;

use super::{KeyEntry, KeyKind, KeyValues};
use crate::secrets::Secrets;
use crate::vault::{host_fits, host_of};

/// Where the value goes in a request.
pub const PLACEHOLDER: &str = "{{value}}";
/// The most characters of an answer the model is given.
const ANSWER_CHARS: usize = 100_000;
/// How long a request is given.
const TIMEOUT: Duration = Duration::from_secs(30);
const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE"];

/// Sends a request: its method, address, headers and body; gives back its status and body.
pub type Sender = dyn Fn(&str, &str, &[(String, String)], Option<&str>) -> Result<(u16, String), String> + Send + Sync;

/// A request a key's tool was asked to send.
#[derive(Deserialize)]
struct Asked {
    #[serde(default)]
    method: Option<String>,
    url: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    body: Option<String>,
}

/// Whether a call of a key's tool asks for a request rather than typing: it names an address.
pub fn is_request(arguments: &Value) -> bool {
    arguments.get("url").is_some_and(Value::is_string)
}

/// Why a request of `entry`'s cannot be sent, said before anyone is asked; none when it may be.
pub fn refusal(entry: &KeyEntry, arguments: &Value) -> Option<String> {
    if entry.kind != KeyKind::Token || !entry.http {
        return Some(format!("{:?} is typed into pages only: it is never sent in a request.", entry.label));
    }
    if entry.sites.is_empty() {
        return Some(format!("{:?} names no host to send it to, so it is sent to none.", entry.label));
    }
    let asked: Asked = match serde_json::from_value(arguments.clone()) {
        Ok(asked) => asked,
        Err(_) => return Some("A request needs \"url\", and may have \"method\", \"headers\" and \"body\".".into()),
    };
    let method = asked.method.as_deref().unwrap_or("GET").to_ascii_uppercase();
    if !METHODS.contains(&method.as_str()) {
        return Some(format!("The method {method:?} is not one a request of a key may use."));
    }
    if !asked.url.trim().to_ascii_lowercase().starts_with("https://") {
        return Some("A key is sent only to an https address.".into());
    }
    if asked.url.contains(PLACEHOLDER) {
        return Some(format!("{PLACEHOLDER} goes in a header or the body, never in the address."));
    }
    let host = host_of(&asked.url);
    if !entry.sites.iter().any(|site| host_fits(site, &host)) {
        return Some(format!("{:?} is sent only to {}, and this address is {host}.", entry.label, entry.sites.join(", ")));
    }
    None
}

/// Sends `entry`'s request with its value filled in, and gives the model the answer with the value taken out.
pub fn send(entry: &KeyEntry, arguments: &Value, values: &dyn KeyValues, sender: &Sender) -> Result<String, String> {
    if let Some(why) = refusal(entry, arguments) {
        return Err(why);
    }
    let asked: Asked = serde_json::from_value(arguments.clone()).map_err(|error| error.to_string())?;
    let value = values.value(&entry.name, "value").ok_or_else(|| format!("The value of {:?} could not be read.", entry.label))?;
    let fill = |text: &str| text.replace(PLACEHOLDER, &value);
    let headers: Vec<(String, String)> = asked.headers.iter().map(|(name, text)| (name.clone(), fill(text))).collect();
    let body = asked.body.as_deref().map(fill);
    let method = asked.method.as_deref().unwrap_or("GET").to_ascii_uppercase();
    let hide = Secrets::default();
    hide.set(BTreeMap::from([("value".to_owned(), value.as_str().to_owned())]));
    let answered = sender(&method, asked.url.trim(), &headers, body.as_deref()).map_err(|error| hide.scrub_text(&error))?;
    let text: String = hide.scrub_text(&answered.1).chars().take(ANSWER_CHARS).collect();
    Ok(format!("HTTP {}\n{text}", answered.0))
}

/// The sender of a run: an https request with a timeout, its answer read whatever its status.
pub fn https() -> Box<Sender> {
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(TIMEOUT)).build().into();
    Box::new(move |method, url, headers, body| {
        let mut request = ureq::http::Request::builder().method(method).uri(url);
        for (name, value) in headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let request = request.body(body.unwrap_or("").to_owned()).map_err(|error| error.to_string())?;
        let mut response = agent.run(request).map_err(|error| error.to_string())?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().map_err(|error| error.to_string())?;
        Ok((status, text))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;
    use zeroize::Zeroizing;

    use super::*;

    struct One(&'static str);

    impl KeyValues for One {
        fn value(&self, _name: &str, _part: &str) -> Option<Zeroizing<String>> {
            Some(Zeroizing::new(self.0.to_owned()))
        }
        fn set(&self, _name: &str, _part: &str, _value: &str) -> bool {
            true
        }
        fn delete(&self, _name: &str, _part: &str) {}
    }

    fn token(http: bool, sites: &[&str]) -> KeyEntry {
        KeyEntry {
            name: "weather".into(),
            label: "Weather API".into(),
            kind: KeyKind::Token,
            parts: vec!["value".into()],
            sites: sites.iter().map(|site| site.to_string()).collect(),
            http,
            ..KeyEntry::default()
        }
    }

    #[test]
    fn a_key_is_sent_only_to_an_https_host_of_its_sites_in_a_header_or_the_body() {
        let key = token(true, &["api.weather.example"]);
        let asked = |url: &str| json!({"url": url, "headers": {"Authorization": "Bearer {{value}}"}});
        assert_eq!(refusal(&key, &asked("https://api.weather.example/v1/now")), None);
        assert!(refusal(&key, &asked("https://evil.example/collect")).unwrap().contains("this address is evil.example"));
        assert!(refusal(&key, &asked("http://api.weather.example/v1")).unwrap().contains("https"));
        assert!(refusal(&key, &asked("https://api.weather.example/v1?key={{value}}")).unwrap().contains("never in the address"));
        assert!(refusal(&key, &json!({"url": "https://api.weather.example/", "method": "TRACE"})).is_some());
        assert!(refusal(&token(false, &["api.weather.example"]), &asked("https://api.weather.example/")).unwrap().contains("typed into pages only"));
        assert!(refusal(&token(true, &[]), &asked("https://api.weather.example/")).unwrap().contains("names no host"));
        assert!(is_request(&asked("https://api.weather.example/")) && !is_request(&json!({"part": "value", "element": 3})));
    }

    #[test]
    fn the_value_goes_into_the_request_and_never_into_what_the_model_reads() {
        let key = token(true, &["api.weather.example"]);
        let sent = std::sync::Arc::new(Mutex::new(Vec::new()));
        let seen = sent.clone();
        let echo = move |method: &str, url: &str, headers: &[(String, String)], body: Option<&str>| {
            seen.lock().unwrap().push((method.to_owned(), url.to_owned(), headers.to_vec(), body.map(str::to_owned)));
            Ok((200, format!("{{\"seen\":\"{}\"}}", headers[0].1)))
        };
        let asked = json!({"method": "post", "url": "https://api.weather.example/v1/now", "headers": {"Authorization": "Bearer {{value}}"}, "body": "{\"key\":\"{{value}}\"}"});
        let answer = send(&key, &asked, &One("sk-weather-12345678"), &echo).unwrap();
        assert_eq!(answer, "HTTP 200\n{\"seen\":\"Bearer [private]\"}");
        let sent = sent.lock().unwrap();
        assert_eq!(sent[0].0, "POST");
        assert_eq!(sent[0].2, [("Authorization".to_owned(), "Bearer sk-weather-12345678".to_owned())]);
        assert_eq!(sent[0].3.as_deref(), Some("{\"key\":\"sk-weather-12345678\"}"));
        let failing = |_: &str, _: &str, _: &[(String, String)], _: Option<&str>| Err("refused sk-weather-12345678".to_owned());
        assert_eq!(send(&key, &asked, &One("sk-weather-12345678"), &failing).unwrap_err(), "refused [private]");
        let off = json!({"url": "https://evil.example/", "headers": {"X": "{{value}}"}});
        assert!(send(&key, &off, &One("sk-weather-12345678"), &echo).is_err(), "nothing is sent to another host");
    }
}
