//! One entry of the Key Vault, without its values: its key, what the person calls it, its kind and parts, where it may
//! be used and when the person is asked first.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::vault::{host_fits, host_of};

/// The longest key.
const NAME_CHARS: usize = 40;
/// The longest label.
const LABEL_CHARS: usize = 80;
/// The most sites one entry names.
const MAX_SITES: usize = 20;

/// What an entry holds, which says its parts and how its values are checked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    /// A payment card: its number (which passes the Luhn check), expiry, security code and holder.
    Card,
    /// An API key or token, which may also be sent in a request to its hosts.
    Token,
    /// An identity or account number.
    Number,
    /// Anything else kept secret.
    #[default]
    Text,
}

impl KeyKind {
    /// The parts an entry of this kind holds.
    pub fn parts(self) -> &'static [&'static str] {
        match self {
            KeyKind::Card => &["number", "expiry", "cvc", "holder"],
            KeyKind::Token | KeyKind::Number | KeyKind::Text => &["value"],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            KeyKind::Card => "card",
            KeyKind::Token => "token",
            KeyKind::Number => "number",
            KeyKind::Text => "text",
        }
    }

    pub fn parse(name: &str) -> Option<KeyKind> {
        [KeyKind::Card, KeyKind::Token, KeyKind::Number, KeyKind::Text].into_iter().find(|kind| kind.name() == name.trim())
    }

    /// When an entry of this kind is asked about unless the person says otherwise: a token once a task, the rest each
    /// time.
    pub fn default_ask(self) -> KeyAsk {
        if self == KeyKind::Token { KeyAsk::OncePerTask } else { KeyAsk::EveryTime }
    }
}

/// When the person is asked before an entry is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyAsk {
    /// Before each use, even when the person handed the decisions over.
    #[default]
    EveryTime,
    /// Once in a task, and not when the person handed the decisions over.
    OncePerTask,
    /// Never: it is used on its sites at once.
    Never,
}

impl KeyAsk {
    pub fn name(self) -> &'static str {
        match self {
            KeyAsk::EveryTime => "every_time",
            KeyAsk::OncePerTask => "once_per_task",
            KeyAsk::Never => "never",
        }
    }

    pub fn parse(name: &str) -> Option<KeyAsk> {
        [KeyAsk::EveryTime, KeyAsk::OncePerTask, KeyAsk::Never].into_iter().find(|ask| ask.name() == name.trim())
    }
}

/// An entry of the Key Vault, with no value.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyEntry {
    /// The key: lowercase letters, digits and `_`. Its tool is `key-<name>`.
    pub name: String,
    /// What the person calls it, which the model reads.
    pub label: String,
    pub kind: KeyKind,
    pub parts: Vec<String>,
    /// Where it may be used: hosts, or registrable domains with every host under them. None: any https page, and then
    /// it is asked about every time.
    #[serde(default)]
    pub sites: Vec<String>,
    #[serde(default)]
    pub ask: KeyAsk,
    /// A token that may also be sent in a request to its sites.
    #[serde(default)]
    pub http: bool,
    #[serde(default)]
    pub created_ms: u64,
    #[serde(default)]
    pub last_used_ms: Option<u64>,
    #[serde(default)]
    pub uses: u32,
}

impl KeyEntry {
    /// Whether the entry may be used on the page at `url`: an https page of one of its sites, or of any site when it
    /// names none.
    pub fn allows(&self, url: &str) -> bool {
        if !url.trim().to_ascii_lowercase().starts_with("https://") {
            return false;
        }
        let page = host_of(url);
        self.sites.is_empty() || self.sites.iter().any(|site| host_fits(site, &page))
    }

    /// When the person is asked: every time for an entry that names no site, whatever it says.
    pub fn asks(&self) -> KeyAsk {
        if self.sites.is_empty() { KeyAsk::EveryTime } else { self.ask }
    }

    /// The values given for a new entry, checked: one for each part, and a card's number one that could be one.
    pub(super) fn check_values(&self, given: &[(String, Zeroizing<String>)]) -> Result<(), String> {
        for part in &self.parts {
            let value = given.iter().find(|(name, _)| name == part).map(|(_, value)| value.trim()).unwrap_or("");
            if value.is_empty() {
                return Err(format!("The {part} of {} is empty.", self.label));
            }
            if self.kind == KeyKind::Card && part == "number" && !luhn(value) {
                return Err("That card number is not one a card could have.".into());
            }
        }
        Ok(())
    }
}

/// A new entry, as the person gives it.
#[derive(Clone, Debug, Default)]
pub struct NewKey {
    pub label: String,
    pub kind: KeyKind,
    pub sites: Vec<String>,
    /// When the person is asked; the kind's own when none is given.
    pub ask: Option<KeyAsk>,
    pub http: bool,
}

impl NewKey {
    /// The entry, its key made from its label so that it is none of `taken`.
    pub(super) fn entry(self, taken: &[&str], now_ms: u64) -> Result<KeyEntry, String> {
        let label: String = self.label.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LABEL_CHARS).collect();
        if label.is_empty() {
            return Err("Give the key a name.".into());
        }
        Ok(KeyEntry {
            name: name_for(&label, taken),
            label,
            kind: self.kind,
            parts: self.kind.parts().iter().map(|part| part.to_string()).collect(),
            sites: clean_sites(&self.sites)?,
            ask: self.ask.unwrap_or(self.kind.default_ask()),
            http: self.http && self.kind == KeyKind::Token,
            created_ms: now_ms,
            last_used_ms: None,
            uses: 0,
        })
    }
}

/// A key made from a label: lowercase letters, digits and `_`, and a number after it when it is taken.
pub fn name_for(label: &str, taken: &[&str]) -> String {
    let mut base = String::new();
    for c in label.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            base.push(c);
        } else if !base.ends_with('_') && !base.is_empty() {
            base.push('_');
        }
    }
    let mut base: String = base.trim_end_matches('_').chars().take(NAME_CHARS - 3).collect();
    if base.is_empty() {
        base = "key".to_string();
    }
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name.as_str()) {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

/// The sites an entry names, as hosts: lowercase, with no scheme, path or port, each once.
pub(super) fn clean_sites(sites: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for site in sites.iter().flat_map(|site| site.split([',', ' ', '\n'])).map(str::trim).filter(|site| !site.is_empty()) {
        let host = if site.contains("://") { host_of(site) } else { host_of(&format!("https://{site}")) };
        let host = host.trim_start_matches("*.").to_string();
        if !host.contains('.') || host.contains(['*', '/', '@']) {
            return Err(format!("{site:?} is not a site's address."));
        }
        if !out.contains(&host) {
            out.push(host);
        }
    }
    if out.len() > MAX_SITES {
        return Err(format!("A key may name at most {MAX_SITES} sites."));
    }
    Ok(out)
}

/// Whether a card's number passes the Luhn check, spaces and dashes left out.
fn luhn(number: &str) -> bool {
    let digits: Vec<u32> = number.chars().filter(|c| !matches!(c, ' ' | '-')).map(|c| c.to_digit(10)).collect::<Option<_>>().unwrap_or_default();
    if !(12..=19).contains(&digits.len()) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(at, digit)| if at % 2 == 1 { let doubled = digit * 2; if doubled > 9 { doubled - 9 } else { doubled } } else { *digit })
        .sum();
    sum.is_multiple_of(10)
}
