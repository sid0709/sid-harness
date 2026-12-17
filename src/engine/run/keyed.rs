//! A call of a key's tool (`keys`) is what the run does on the page: a click on the field the call names, then the
//! typing of the part by its reference (`key:<name>.<part>`), which the gate holds to the entry's sites and asking
//! (`gate::form::hold_vault`) and the browser types from the platform's store at that moment. A call that names no
//! part or no field is told back to the model with what to name.

use crate::keys::{self, KeyEntry};
use crate::model::{RawAction, Reply};
use crate::tools::ToolChoice;

/// Moves the reply's calls of key tools to its actions, and leaves its other tool calls as they were. What a call
/// failed to name is put in `notes`.
pub(super) fn take_key_calls(reply: &mut Reply, entries: &[KeyEntry], notes: &mut Vec<String>) {
    if entries.is_empty() {
        return;
    }
    let calls: Vec<ToolChoice> = reply.tool.take().into_iter().chain(reply.tools.take().unwrap_or_default()).collect();
    let mut kept = Vec::new();
    for call in calls {
        match keys::use_of(&call.id, &call.arguments_json, entries) {
            None => kept.push(call),
            Some(Err(why)) => notes.push(why),
            Some(Ok(used)) => {
                reply.actions.push(RawAction {
                    kind: "click".into(),
                    label: Some(used.label.clone()),
                    target: used.element,
                    x: used.point.map(|(x, _)| x),
                    y: used.point.map(|(_, y)| y),
                    ..RawAction::default()
                });
                reply.actions.push(RawAction {
                    kind: "type".into(),
                    vault: Some(keys::reference(&used.name, &used.part)),
                    ..RawAction::default()
                });
            }
        }
    }
    let mut kept = kept.into_iter();
    reply.tool = kept.next();
    let rest: Vec<ToolChoice> = kept.collect();
    reply.tools = (!rest.is_empty()).then_some(rest);
}
