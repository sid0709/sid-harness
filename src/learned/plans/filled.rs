//! A `fill` in a plan that is kept: what of it may be made again, and with which numbers. It is kept as the list it is asked
//! for as, each entry a control by its number or its label with a value; one written any other way is planned anew.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::is_theirs;
use crate::task::Resource;

/// Whether every entry may be made again: a state, a yes or a no, a file of the person's, or words that are their own. What
/// agrees to something in their name is their setting each time, and a secret the model wrote itself is never kept.
pub(super) fn safe(fill: &Value, ground: &str, resources: &[Resource]) -> bool {
    let Some(entries) = fill.get("entries").and_then(Value::as_array).filter(|entries| !entries.is_empty()) else { return false };
    entries.iter().all(|entry| {
        let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or("").trim();
        if (number_of(entry).is_none() && text("label").is_empty()) || !text("commit").is_empty() || entry.get("secret").and_then(Value::as_bool) == Some(true) {
            return false;
        }
        if !text("vault").is_empty() {
            // The value is the vault's, typed by the runner: nothing of it is in the reply.
            return entry.get("value").is_none_or(Value::is_null) || text("value").is_empty();
        }
        match entry.get("value") {
            Some(Value::Bool(_)) => true,
            Some(Value::Number(number)) => is_theirs(&number.to_string(), ground),
            Some(Value::String(value)) => {
                matches!(value.trim().to_lowercase().as_str(), "yes" | "no") || resources.iter().any(|resource| resource.id == value.trim()) || is_theirs(value, ground)
            }
            _ => false,
        }
    })
}

fn number_of(entry: &Value) -> Option<u32> {
    entry.get("target").and_then(Value::as_u64).and_then(|number| u32::try_from(number).ok())
}

/// The numbers the entries of an action name, none for one that is no fill.
pub(super) fn ids(action: &Value, ids: &mut BTreeSet<u32>) {
    ids.extend(action.get("entries").and_then(Value::as_array).into_iter().flatten().filter_map(number_of));
}

/// Gives the entries of an action the numbers their controls have now; nothing when one has none.
pub(super) fn renumber(action: &mut Value, numbers: &BTreeMap<u32, u32>) -> Option<()> {
    for entry in action.get_mut("entries").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(old) = number_of(entry) {
            entry["target"] = json!(numbers.get(&old)?);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::page::PageNode;

    fn page(first: u32) -> PageMap {
        let node = |at: u32, role: &str, name: &str| PageNode { id: first + at, role: role.into(), name: name.into(), ..Default::default() };
        PageMap { nodes: vec![node(0, "heading", "About you"), node(1, "textbox", "City"), node(2, "checkbox", "Send me news"), node(3, "combobox", "Been here before?"), node(4, "button", "Next")] }
    }

    #[test]
    fn a_fill_is_kept_when_all_of_it_is_the_persons_own_and_made_again_with_the_pages_numbers() {
        let profile = Profile::new("City: Fresno");
        let plan = |entries: &str| format!(r#"{{"status":"working","message":"Filling.","actions":[{{"kind":"fill","entries":[{entries}],"check":null}},{{"kind":"click","target":5,"commit":"next","check":"the next page opens"}}]}}"#);
        let kept = |entries: &str| origin_of("forms.example", "k", &plan(entries), &page(1), &profile, &[]);
        for not_kept in [
            r#"{"target":2,"value":"A letter written for this one page"}"#,
            r#"{"target":2,"value":"77-12","secret":true}"#,
            r#"{"target":3,"value":true,"commit":"attest"}"#,
            r#"{"target":2,"value":null}"#,
            r#"{"target":9,"value":"Fresno"}"#,
            r#"[2,"Fresno"]"#,
        ] {
            assert!(kept(not_kept).is_none(), "{not_kept}");
        }
        assert!(kept(r#"{"target":2,"value":null,"vault":"national_id"}"#).is_some());
        // A control may be named by its label alone. A detail that came with a value, and a fill of nothing, are none to make again.
        assert!(kept(r#"{"label":"City","value":"Fresno"}"#).is_some());
        for not_kept in [r#"{"value":"Fresno"}"#, r#"{"target":2,"value":"Fresno","vault":"national_id"}"#, r#"{"target":2,"value":"Fresno","secret":true}"#, ""] {
            assert!(kept(not_kept).is_none(), "{not_kept}");
        }
        // A file is the person's by its id; what no longer stands among theirs is not given again.
        let files = [Resource { id: "r1".into(), ..Default::default() }];
        let with = |value: &str| origin_of("forms.example", "k", &plan(&format!(r#"{{"target":2,"value":"{value}"}}"#)), &page(1), &profile, &files);
        assert!(with(" r1").is_some() && with("r2").is_none());
        let origin = kept(r#"{"target":2,"value":"Fresno"},{"target":3,"value":false},{"target":4,"value":"No"}"#).unwrap();
        let plan = Plan { site: origin.site, key: origin.key, reply: origin.reply, identities: origin.identities, ok: 1, ..Default::default() };
        let (content, _) = replay_of(&plan, &page(40), &profile, &[]).unwrap();
        let read: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(read["actions"][0]["entries"], json!([{"target":41,"value":"Fresno"},{"target":42,"value":false},{"target":43,"value":"No"}]));
        assert!(replay_of(&plan, &page(40), &Profile::new("City: Oakland"), &[]).is_none(), "their city is another one now");
    }
}
