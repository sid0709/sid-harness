//! The names a reply is written under between the harness and a model.
//!
//! The order of a reply matters (`reply_schema`): what the model sees comes first, what it does comes last, and an action
//! begins with its kind. A provider may hold a model to the alphabet's order all the same: of the 66 hosts of one model at
//! OpenRouter that answered on 2026-12-23, nine did. Under the harness's own names a model there wrote its "actions" before
//! its "observation", and an action it began with "kind", as it does by itself, could only be of a kind with no "check":
//! `wait`, `resume` or `captcha`. Of the 88 answers of such hosts in the runs of that day none did anything on a page, and
//! five runs ended as stuck without one click. So a model is given names for these three that the alphabet puts where the
//! schema does.
//!
//! Only what goes to a model, and what comes back from it, is written so. The harness's own names stand everywhere else: in
//! the history, in the plans kept for a page, and in the trace of a step.

use serde_json::{Map, Value};

use super::first_json_object;

/// Two names of one thing: the first is the one it has, the second the one it is to have.
type Names = (&'static str, &'static str);

/// The parts of a reply whose place in it matters, by the harness's name and then by a model's.
const PARTS: [Names; 2] = [("observation", "analysis"), ("actions", "then")];
/// An action's kind, by both. No other field of an action comes before a model's name for it in the alphabet.
const KIND: Names = ("kind", "act");

/// The form of a reply as a model is given it.
pub(crate) fn schema(mut form: Value) -> Value {
    for shape in form.pointer_mut("/properties/actions/items/anyOf").and_then(Value::as_array_mut).into_iter().flatten() {
        rename_in_form(shape, &[KIND]);
    }
    rename_in_form(&mut form, &PARTS);
    form
}

/// An answer the history holds, as the model that is shown it writes one. What is no such answer is left as it is.
pub(crate) fn sent(answer: &str) -> String {
    rewritten(answer, PARTS, KIND).unwrap_or_else(|| answer.to_string())
}

/// What a model answered, under the harness's names, and nothing before or after the object. An answer with none of a
/// model's names in it is given back as it came: a model may answer under the harness's, which are read as they are.
pub(crate) fn read(content: &str) -> String {
    let back = |(own, given): Names| (given, own);
    let object = first_json_object(content);
    let named = PARTS.iter().chain([&KIND]).any(|(_, given)| object.contains(&format!("\"{given}\"")));
    named.then(|| rewritten(object, PARTS.map(back), back(KIND))).flatten().unwrap_or_else(|| content.to_string())
}

/// A reply with its parts, and the kind of each action, under their other names. None when it is no JSON object.
fn rewritten(answer: &str, parts: [Names; 2], kind: Names) -> Option<String> {
    let Value::Object(fields) = serde_json::from_str(answer).ok()? else { return None };
    let mut fields = renamed(fields, &parts);
    let (_, actions) = parts[1];
    for action in fields.get_mut(actions).and_then(Value::as_array_mut).into_iter().flatten() {
        if let Value::Object(action) = action {
            *action = renamed(std::mem::take(action), &[kind]);
        }
    }
    Some(Value::Object(fields).to_string())
}

/// The same fields in the same order, those of `names` under their other name.
fn renamed(fields: Map<String, Value>, names: &[Names]) -> Map<String, Value> {
    fields.into_iter().map(|(name, value)| (other_name(&name, names).map_or(name, str::to_string), value)).collect()
}

/// An object's form with those of its properties that `names` holds under their other name.
fn rename_in_form(form: &mut Value, names: &[Names]) {
    if let Some(properties) = form.get_mut("properties").and_then(Value::as_object_mut) {
        *properties = renamed(std::mem::take(properties), names);
    }
    for name in form.get_mut("required").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(other) = name.as_str().and_then(|name| other_name(name, names)) {
            *name = Value::String(other.to_string());
        }
    }
}

fn other_name(name: &str, names: &[Names]) -> Option<&'static str> {
    names.iter().find(|(has, _)| *has == name).map(|(_, other)| *other)
}
