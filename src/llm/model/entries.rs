//! What a `fill` holds: the controls of the page it names, each with what it is to hold, spread into the harness's own
//! single actions.
//!
//! One answer that fills a whole form is worth a look for every field of it. So the model writes what each control is to
//! hold and nothing of how, and what the control is on the map says how: text is typed, an option chosen, a box set, a
//! file attached. An entry is from there on the single action of that kind, marked as an entry (`action::Entry`):
//! whatever judges, holds back, hides or remembers an action does the same with it, and the browser brings all of a fill
//! about together (`browse/tab/act/fill.rs`).
//!
//! A list gets written in more ways than the one asked for (a number as text, the label in its place, pairs, an object of
//! labels, the whole list as text). What can mean one thing only is read as that, since an answer thrown away costs
//! another; what cannot be read is told to the model, and holds nothing else up.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use super::{Kind, NOT_KEPT, Point, RawAction, Target, clip_text};
use crate::act::fill::{ends_at, on_of};
use crate::action::{Action, label_words};
use crate::anchor;
use crate::check::{Check, Node, Test};
use crate::ledger::PRIVATE;
use crate::observe::Viewport;
use crate::page::{PageMap, PageNode, SEEN};

/// One entry of a `fill` as the model wrote it: a control, by its number or by what the page calls it, and what it is to
/// hold.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RawEntry {
    pub target: Option<u32>,
    pub label: Option<String>,
    /// The part of the page the control is in, as the map names the parts, for one named by its label.
    #[serde(rename = "in")]
    pub within: Option<String>,
    pub value: Value,
    pub vault: Option<String>,
    pub secret: Option<bool>,
    pub commit: Option<String>,
    /// What stood in the list and could not be read as an entry, for the model to be told of.
    pub unread: Option<String>,
    /// The file the value names, when it is one the run may attach, which the run says before the plan is checked
    /// (`Session::name_files`): on a control that only opens a picker the value is that file, and not an option.
    #[serde(skip)]
    pub file: Option<String>,
}

/// The names a control's number, what it is to hold, and the rest of an entry are written under.
const CONTROL: &[&str] = &["target", "id", "node", "control", "field"];
const VALUE: &[&str] = &["value", "text", "option", "checked"];
const FILE: &[&str] = &["resource", "file"];
const REST: &[&str] = &["label", "name", "in", "within", "section", "vault", "secret", "commit"];

/// Reads the entries of a fill, however they were written: never an error, since one entry must not cost the answer.
pub(super) fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<RawEntry>, D::Error> {
    Ok(entries_of(Value::deserialize(deserializer)?))
}

/// The number of a node, written as a number or as text (`4`, `"4"`, `"[4]"`, `"textbox[4]"`).
pub(super) fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    let written = Value::deserialize(deserializer)?;
    match number_in(&written) {
        None if !written.is_null() => Err(serde::de::Error::custom(format!("{written} is not the number of a node"))),
        number => Ok(number),
    }
}

fn number_in(written: &Value) -> Option<u32> {
    match written {
        Value::Number(number) => {
            let whole = number.as_u64().or_else(|| number.as_f64().filter(|n| *n >= 0.0 && n.fract() == 0.0).map(|n| n as u64));
            whole.and_then(|n| u32::try_from(n).ok())
        }
        Value::String(text) => {
            let text = text.trim();
            match text.split_once('[') {
                Some((role, rest)) if role.chars().all(|c| c.is_ascii_alphabetic()) => rest.split(']').next()?.trim().parse().ok(),
                _ => text.parse().ok(),
            }
        }
        _ => None,
    }
}

fn entries_of(written: Value) -> Vec<RawEntry> {
    match written {
        Value::Null => Vec::new(),
        Value::Array(items) => items.into_iter().map(entry_of).collect(),
        Value::Object(fields) if is_entry(&fields) => vec![entry_of(Value::Object(fields))],
        // An object of controls: each name in it is a number or a label, with what that control is to hold.
        Value::Object(fields) => fields.into_iter().map(|(control, value)| pair(Value::String(control), value)).collect(),
        Value::String(text) => match serde_json::from_str::<Value>(&text) {
            Ok(inner @ (Value::Array(_) | Value::Object(_))) => entries_of(inner),
            _ => vec![unread(&Value::String(text))],
        },
        other => vec![unread(&other)],
    }
}

/// Whether an object is one entry, and not controls with what each is to hold.
fn is_entry(fields: &Map<String, Value>) -> bool {
    let named = |names: &[&str], name: &String| names.contains(&name.as_str());
    fields.keys().any(|name| named(CONTROL, name) || name == "label") || fields.keys().all(|name| named(VALUE, name) || named(FILE, name) || named(REST, name))
}

fn entry_of(item: Value) -> RawEntry {
    match item {
        Value::Object(mut fields) if is_entry(&fields) => {
            let mut take = |names: &[&str]| names.iter().filter_map(|name| fields.remove(*name)).find(|value| !value.is_null()).unwrap_or_default();
            let control = take(CONTROL);
            let text = |value: Value| value.as_str().map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
            let label = text(take(&["label", "name"]));
            let (value, file) = (take(VALUE), take(FILE));
            let named = pair(control, if value.is_null() { file.clone() } else { value });
            RawEntry {
                file: words(&file),
                label: label.or(named.label),
                within: text(take(&["in", "within", "section"])),
                vault: text(take(&["vault"])),
                secret: take(&["secret"]).as_bool(),
                commit: text(take(&["commit"])),
                ..named
            }
        }
        // `{"4": "River"}`, and `[4, "River"]`.
        Value::Object(fields) if fields.len() == 1 => fields.into_iter().map(|(control, value)| pair(Value::String(control), value)).next().unwrap_or_default(),
        Value::Array(mut items) if items.len() == 2 && !items[0].is_object() => {
            let value = items.remove(1);
            pair(items.remove(0), value)
        }
        other => unread(&other),
    }
}

/// An entry of a control, by its number or its label, and a value.
fn pair(control: Value, value: Value) -> RawEntry {
    let target = number_in(&control);
    let label = if target.is_none() { control.as_str().map(|label| label.trim().to_string()).filter(|label| !label.is_empty()) } else { None };
    RawEntry { target, label, value, ..Default::default() }
}

fn unread(written: &Value) -> RawEntry {
    RawEntry { unread: Some(clip_text(&written.to_string(), 80)), ..Default::default() }
}

/// An action of the plan on its way through `check_actions`: one the model wrote, or the single action an entry of a fill
/// comes to.
#[derive(Default)]
pub(super) struct Single {
    /// The place in the plan, from 1, of the action the model wrote.
    pub n: usize,
    /// What an entry's id ends with (`e3`, `e3.2` for the second item of a list), and how a message places it
    /// (`, entry 3`); both empty for an action of its own.
    pub mark: String,
    pub place: String,
    pub input: RawAction,
    /// The state a box is to be in (`Entry::on`).
    pub on: Option<bool>,
    /// Why nothing of it can be sent.
    pub refused: Option<String>,
}

/// The plan with each fill of it spread into the single actions its entries come to. An entry named by its label alone is
/// found on the map when nothing but entries comes before it; what an action before it does may bring its control, which
/// is then found when its turn comes (`Action::deferred`).
pub(super) fn spread(raw: Vec<RawAction>, page: Option<&PageMap>) -> Vec<Single> {
    let mut out = Vec::new();
    let mut first = true;
    for (at, mut input) in raw.into_iter().enumerate() {
        let n = at + 1;
        let check = input.check.clone();
        if input.kind != "fill" {
            first = false;
            out.push(Single { n, input, ..Default::default() });
            continue;
        }
        for (at, entry) in input.fill_entries().iter().enumerate() {
            let (mark, place) = (format!("e{}", at + 1), format!(", entry {}", at + 1));
            match singles(entry, page, first) {
                Ok(several) => {
                    let many = several.len() > 1;
                    for (item, (single, on)) in several.into_iter().enumerate() {
                        let mark = if many { format!("{mark}.{}", item + 1) } else { mark.clone() };
                        // What the model expects of the fill is for the last entry that goes out (`settle_checks`).
                        out.push(Single { n, mark, place: place.clone(), input: RawAction { check: check.clone(), ..single }, on, refused: None });
                    }
                }
                Err(why) => out.push(Single { n, mark, place, input: RawAction { kind: "fill".into(), ..Default::default() }, on: None, refused: Some(why) }),
            }
        }
    }
    out
}

impl RawAction {
    /// The entries of a fill. One written without a list is one entry, which stands in the action itself.
    pub(crate) fn fill_entries(&mut self) -> &mut Vec<RawEntry> {
        if self.kind == "fill" && self.entries.is_empty() {
            self.entries.push(alone(self));
        }
        &mut self.entries
    }
}

/// What an answer types as secret, in its words: what it says is one, and what goes into a password box.
pub(crate) fn secrets(actions: &mut [RawAction], page: Option<&PageMap>) -> Vec<String> {
    let password = |target: Option<u32>, label: Option<&str>, within: Option<&str>| {
        let Some(page) = page else { return false };
        let at = match (target, label) {
            (Some(id), _) => page.nodes.iter().position(|node| node.id == id),
            (None, Some(label)) => anchor::find_field(page, label, within.unwrap_or("")).ok(),
            (None, None) => None,
        };
        at.is_some_and(|at| page.nodes[at].kind == "password")
    };
    let mut found = Vec::new();
    for action in actions {
        if action.kind == "type" && (action.secret == Some(true) || password(action.target, None, None)) {
            found.extend(action.text.clone());
        }
        if action.kind == "fill" {
            let secret = |entry: &&RawEntry| entry.secret == Some(true) || password(entry.target, entry.label.as_deref(), entry.within.as_deref());
            found.extend(action.fill_entries().iter().filter(secret).filter_map(|entry| words(&entry.value)));
        }
    }
    found.retain(|text| !text.is_empty() && text != PRIVATE);
    found
}

fn alone(input: &RawAction) -> RawEntry {
    let words = [&input.text, &input.option, &input.resource].into_iter().flatten().next().map(|words| Value::String(words.clone()));
    RawEntry {
        target: input.target,
        label: input.label.clone(),
        within: input.within.clone(),
        value: input.value.clone().or(words).unwrap_or_default(),
        vault: input.vault.clone(),
        secret: input.secret,
        commit: input.commit.clone(),
        file: input.resource.clone(),
        ..Default::default()
    }
}

/// How a control takes what it is to hold, by what it is on the map.
enum Takes {
    File,
    Text,
    /// An option of a list, or of a group of boxes, by its words.
    Option,
    /// One of two states.
    State,
    /// A press; or, given words, the option with these words in the list it opens.
    Press,
}

fn takes(node: &PageNode) -> Result<Takes, String> {
    Ok(match node.role.as_str() {
        _ if node.kind == "file" => Takes::File,
        "textbox" | "searchbox" | "spinbutton" | "slider" => Takes::Text,
        "combobox" | "listbox" | "radiogroup" | "group" => Takes::Option,
        "checkbox" | "switch" | "menuitemcheckbox" | "radio" | "menuitemradio" => Takes::State,
        "link" | "frame" | SEEN => return Err(format!("[{}] is a {}, which holds no value: a click on it is an action of its own", node.id, node.role)),
        _ if node.is_control() => Takes::Press,
        role => return Err(format!("[{}] is a {role}, not a control that holds a value", node.id)),
    })
}

/// The single actions an entry comes to: one, or one for each item where a list of options is given; each with the state a
/// box is to be in.
fn singles(entry: &RawEntry, page: Option<&PageMap>, first: bool) -> Result<Vec<(RawAction, Option<bool>)>, String> {
    if let Some(written) = &entry.unread {
        return Err(format!("{written} cannot be read as a control and its value"));
    }
    if let Some(commit) = entry.commit.as_deref().filter(|commit| !matches!(*commit, "attest" | "none")) {
        return Err(format!("a press that commits ({commit}) is an action of its own"));
    }
    let Some(page) = page else { return Err("the look carried no page map to fill in by".into()) };
    let mut at = match (entry.target, entry.label.as_deref()) {
        (Some(id), _) => Some(page.nodes.iter().position(|node| node.id == id).ok_or_else(|| format!("there is no node [{id}] on the page map"))?),
        (None, Some(label)) if first => anchor::find_field(page, label, entry.within.as_deref().unwrap_or("")).ok(),
        (None, Some(_)) => None,
        (None, None) => return Err("it names no control".into()),
    };
    if entry.value.as_str() == Some(PRIVATE) {
        return Err(NOT_KEPT.to_string());
    }
    let vault = entry.vault.as_deref().filter(|key| !key.trim().is_empty());
    if entry.value.is_null() && vault.is_none() {
        return Err(format!("{}no value was given for it (\"\" empties a field)", at.map(|at| format!("[{}]: ", page.nodes[at].id)).unwrap_or_default()));
    }
    // An option named itself is one of its list.
    let mut value = entry.value.clone();
    if let Some(option) = at.map(|at| &page.nodes[at]).filter(|node| node.role == "option")
        && let Some(list) = at.and_then(|at| list_of(page, at))
    {
        if state_of(&value, option) != Some(true) {
            return Err(format!("[{}] is an option: name the one to choose instead, on its list", option.id));
        }
        value = Value::String(option.name.clone());
        at = Some(list);
    }
    let node = at.map(|at| &page.nodes[at]);
    let single = |kind: &str| RawAction {
        kind: kind.into(),
        target: node.map(|node| node.id),
        label: entry.label.clone().or_else(|| node.map(|node| node.name.clone())),
        within: entry.within.clone(),
        commit: entry.commit.clone(),
        ..Default::default()
    };
    let typed = |text: String| {
        let secret = entry.secret == Some(true) || node.is_some_and(|node| node.kind == "password");
        vec![(RawAction { text: Some(text), secret: Some(secret), ..single("type") }, None)]
    };
    let chosen = |value: &Value| -> Result<Vec<_>, String> {
        let options = match value {
            Value::Array(items) => items.iter().map(words).collect::<Option<Vec<_>>>(),
            value => words(value).map(|option| vec![option]),
        };
        let options = options.ok_or_else(|| "it holds one of its options: give the words of the one to choose".to_string())?;
        Ok(options.into_iter().map(|option| (RawAction { option: Some(option), ..single("choose") }, None)).collect())
    };
    let attached = |value: &Value| {
        let file = entry.file.clone().or_else(|| words(value)).filter(|name| !name.trim().is_empty()).ok_or_else(|| "it takes a file: give the file's name".to_string())?;
        Ok(vec![(RawAction { resource: Some(file), ..single("upload") }, None)])
    };
    if let Some(key) = vault {
        return Ok(vec![(RawAction { vault: Some(key.to_string()), ..single("type") }, None)]);
    }
    let Some(node) = node else {
        // Its control is not there yet: the browser sees what it is when it comes, and the value says enough until then.
        return match &value {
            _ if entry.file.is_some() => attached(&value),
            Value::Bool(on) => Ok(vec![(single("click"), Some(*on))]),
            value => words(value).map(typed).ok_or_else(|| "its value cannot be read".to_string()),
        };
    };
    match takes(node)? {
        Takes::File => attached(&value),
        Takes::Text => words(&value).map(typed).ok_or_else(|| format!("[{}] takes text, not {value}", node.id)),
        Takes::Option => chosen(&value),
        Takes::Press if entry.file.is_some() => attached(&value),
        Takes::State | Takes::Press => match state_of(&value, node) {
            Some(on) => Ok(vec![(single("click"), Some(on))]),
            None if TWO_STATES.contains(&node.role.as_str()) => Err(format!("[{}] is a {}: its value is true or false", node.id, node.role)),
            None => chosen(&value),
        },
    }
}

/// A value as the words a person would type for it. A list is its items, for a field that takes them in one line.
fn words(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Array(items) => items.iter().map(words).collect::<Option<Vec<_>>>().map(|items| items.join(", ")),
        _ => None,
    }
}

/// The boxes that stand for themselves, where a yes or a no in words is their state.
const TWO_STATES: &[&str] = &["checkbox", "switch", "menuitemcheckbox"];

/// The state a value asks a control for: true, false, or its own name, which picks it. On one of several to pick from (a radio, a
/// button that opens a list) any other word is the name of an option, a "Yes" and a "1" too.
fn state_of(value: &Value, node: &PageNode) -> Option<bool> {
    let written = match value {
        Value::Bool(on) => return Some(*on),
        Value::Array(_) => return None,
        value => words(value)?,
    };
    let said = label_words(&written);
    let plain = said == label_words(&node.name) || said == "true" || said == "false";
    (plain || TWO_STATES.contains(&node.role.as_str())).then(|| on_of(&written, &node.name)).flatten()
}

/// The list an option of the map belongs to.
fn list_of(page: &PageMap, at: usize) -> Option<usize> {
    let mut depth = page.nodes[at].depth;
    for above in (0..at).rev() {
        if page.nodes[above].depth < depth {
            depth = page.nodes[above].depth;
            if matches!(page.nodes[above].role.as_str(), "combobox" | "listbox") {
                return Some(above);
            }
        }
    }
    None
}

/// The kind of an entry's action. An empty text is typed as one, since the field is to hold nothing: typing of its own with no text is
/// the keys that empty the box in front.
pub(super) fn kind_of(input: &RawAction, vp: &Viewport, aimed: Option<Point>) -> Result<Kind, String> {
    if input.kind == "type" && input.vault.is_none() && input.text.as_deref() == Some("") {
        return Ok(Kind::Type { text: String::new(), secret: input.secret.unwrap_or(false), vault: None });
    }
    super::kind_of(input, vp, aimed)
}

/// Leaves the check of a fill on the last of its entries that goes out, and on none when it would hold a secret the fill types
/// (a check is sent to the checker and kept in the trace), or only says of one of its controls what that one is to hold: the
/// browser reads that back from each, and asking the checker too would cost a call for nothing.
pub(super) fn settle_checks(actions: &mut [Action]) {
    for at in 0..actions.len() {
        let Some(of) = actions[at].entry.as_ref().map(|entry| entry.of.clone()) else { continue };
        if !ends_at(actions, at) {
            actions[at].check.clear();
            continue;
        }
        let named = match Check::parse(&actions[at].check) {
            Some(Check { node: Some(Node::Ref(named)), test: Test::Value(_) | Test::Typed(_) | Test::Checked(_) }) => Some(named),
            _ => None,
        };
        let needless = actions.iter().filter(|action| action.entry.as_ref().is_some_and(|entry| entry.of == of)).any(|action| {
            let secret = matches!(&action.kind, Kind::Type { text, secret: true, .. } if !text.is_empty() && actions[at].check.contains(text.as_str()));
            let own = |target: &Target| named.as_ref().is_some_and(|named| (&named.role, &named.name, &named.section) == (&target.role, &target.name, &target.section));
            secret || action.target.as_ref().is_some_and(own)
        });
        if needless {
            actions[at].check.clear();
        }
    }
}
