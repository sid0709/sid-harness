//! Each entry of the Key Vault as a tool of the run (`key-<name>`), and a call of one as what the run does on the
//! page: a click on the field, then the typing of the part by its reference (`key:<name>.<part>`), which the harness
//! holds to the entry's sites and asking (`gate::form::hold_vault`) and the browser types from the platform's store
//! at that moment. The model names a part and a field; it never sees a value, and no answer holds one.

use serde::Deserialize;

use super::{KeyAsk, KeyEntry, KeyKind};
use crate::{resource::ResourceKind, tools::Tool};

/// The start of the id of a key's tool.
pub const TOOL_PREFIX: &str = "key-";

/// How the browser and the gate name one part of an entry: `key:<name>.<part>`.
pub fn reference(name: &str, part: &str) -> String {
    format!("key:{name}.{part}")
}

/// The entry and the part a reference names.
pub fn parse_reference(reference: &str) -> Option<(&str, &str)> {
    reference.trim().strip_prefix("key:")?.split_once('.')
}

/// The tools of the run's keys, one for each entry.
pub fn tools(entries: &[KeyEntry]) -> Vec<Tool> {
    entries
        .iter()
        .map(|entry| Tool {
            id: format!("{TOOL_PREFIX}{}", entry.name),
            title: format!("Key · {}", entry.label),
            description: description(entry),
            kind: ResourceKind::Key,
            reaches: Vec::new(),
        })
        .collect()
}

/// What the model is told of a key's tool: what it types and where, and never anything of its value.
fn description(entry: &KeyEntry) -> String {
    let what = match entry.kind {
        KeyKind::Card => "a part of the person's payment card",
        KeyKind::Token => "the person's API key",
        KeyKind::Number => "the person's number",
        KeyKind::Text => "the person's private value",
    };
    let parts = entry.parts.iter().map(|part| format!("{part:?}")).collect::<Vec<_>>().join(" | ");
    let sites = if entry.sites.is_empty() { "any https page".to_string() } else { entry.sites.join(", ") };
    let asked = match entry.asks() {
        KeyAsk::EveryTime => "The person is asked each time.",
        KeyAsk::OncePerTask => "The person is asked once in the task.",
        KeyAsk::Never => "It is typed at once.",
    };
    let request = if entry.http && entry.kind == KeyKind::Token && !entry.sites.is_empty() {
        format!(
            " It may also be sent in a request to {} instead: {{\"url\": \"https://...\", \"method\": \"GET\" | \"POST\" | ..., \"headers\": {{...}}, \"body\": \"...\"}}, with {} where the value goes in a header or the body; the answer comes with the value taken out.",
            entry.sites.join(", "),
            super::request::PLACEHOLDER
        )
    } else {
        String::new()
    };
    format!(
        "Types {what} ({}) into a field of the page, on {sites} only. You never see the value, and no answer holds it. Arguments: {{\"part\": {parts}, \"element\": the number of the field in your look}}; on a look with no numbers, {{\"part\": ..., \"x\": ..., \"y\": ...}} on the field instead. {asked}{request}",
        entry.label
    )
}

/// A call of a key's tool, as the run carries it out.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyUse {
    pub name: String,
    pub part: String,
    /// What the field is called in the run's table of what it filled: the entry's label and the part.
    pub label: String,
    /// The field, by its number in the look's map.
    pub element: Option<u32>,
    /// The field, by a point on the screenshot.
    pub point: Option<(f64, f64)>,
}

#[derive(Deserialize)]
struct Arguments {
    #[serde(default)]
    part: Option<String>,
    #[serde(default)]
    element: Option<u32>,
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
}

/// What a call of a key's tool asks, from the entries the run has: none when `tool` is no key's; why not, when the
/// call names no part of it or no field.
pub fn use_of(tool: &str, arguments: &str, entries: &[KeyEntry]) -> Option<Result<KeyUse, String>> {
    let name = tool.strip_prefix(TOOL_PREFIX)?;
    let entry = entries.iter().find(|entry| entry.name == name)?;
    // A call that names an address is a request (`request`), made as a tool's call.
    if serde_json::from_str::<serde_json::Value>(arguments).is_ok_and(|value| super::request::is_request(&value)) {
        return None;
    }
    let arguments: Arguments = match serde_json::from_str(arguments) {
        Ok(arguments) => arguments,
        Err(_) => return Some(Err(format!("The call of {:?} needs a JSON object of arguments.", entry.label))),
    };
    let part = match arguments.part.as_deref().map(str::trim) {
        Some(part) if entry.parts.iter().any(|known| known == part) => part.to_string(),
        // An entry of one part needs none named.
        None if entry.parts.len() == 1 => entry.parts[0].clone(),
        _ => return Some(Err(format!("Name one of the parts of {:?}: {}.", entry.label, entry.parts.join(", ")))),
    };
    let point = arguments.x.zip(arguments.y);
    if arguments.element.is_none() && point.is_none() {
        return Some(Err(format!("Name the field to type {:?} into: its element, or x and y.", entry.label)));
    }
    let label = format!("{} ({part})", entry.label);
    Some(Ok(KeyUse { name: entry.name.clone(), part, label, element: arguments.element, point }))
}
