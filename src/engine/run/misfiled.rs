//! An action the model asked for as a connected tool (`read_pages` put in "tool", with its arguments) is that action. Refused as a
//! tool, a run of 2026-12-10 opened the store's pages one by one in view, waiting for each to load, where one read out of sight
//! would have done.

use crate::model::{RawAction, Reply, is_action_kind};
use crate::tools::{Tool, ToolChoice};

/// Moves the reply's tool calls that name an action the harness sends, and no connected tool of the run, to its actions: each with
/// the call's arguments as the action's fields. The other calls stay as they were.
pub(super) fn take_misfiled_actions(reply: &mut Reply, tools: &[Tool]) {
    let calls: Vec<ToolChoice> = reply.tool.take().into_iter().chain(reply.tools.take().unwrap_or_default()).collect();
    let mut kept = Vec::new();
    for call in calls {
        if !tools.iter().any(|tool| tool.id == call.id) && is_action_kind(&call.id) {
            let mut fields = serde_json::from_str::<serde_json::Value>(&call.arguments_json).ok().filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}));
            fields["kind"] = serde_json::json!(call.id);
            if let Ok(action) = serde_json::from_value::<RawAction>(fields) {
                reply.actions.push(action);
                continue;
            }
        }
        kept.push(call);
    }
    let mut kept = kept.into_iter();
    reply.tool = kept.next();
    let rest: Vec<ToolChoice> = kept.collect();
    reply.tools = (!rest.is_empty()).then_some(rest);
}
