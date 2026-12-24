//! What a call of a run's models begins with, put together in one place for a step and for the run's last word: a provider bills
//! what a prompt shares with the call before it, from the first byte on, at a fraction of the price, and one word that differs
//! near its start makes all of it new.

use super::*;

/// The standing instruction and the form of the reply, which name the parts of a reply as a model is given them
/// (`model::wire`).
pub(super) struct Standing {
    pub system: String,
    pub schema: serde_json::Value,
}

impl Agent {
    /// The same for every call of a run, as long as its task and what is known of the person stay as they are.
    pub(super) fn standing(&self, s: &Session) -> Standing {
        // Whether the checker is wired in at all, and not whether it answers now: a check that fails along the way does not
        // change the cached prompt.
        let checks = self.checks_available();
        let task = &s.task;
        let mut system = prompt::system_prompt(task, &s.profile, &self.config, checks);
        // The run's own part of a task that is worked on in parts: all before it is the same for every part.
        system.push_str(&prompt::own_part(task));
        let schema = model::reply_schema_with_browser(task.survey, checks, task.dom_mode(), task.hybrid(), &s.profile.vault, task.tabs, !task.milestones.is_empty(), !task.skills.is_empty(), task.browser);
        Standing { system, schema: model::wire::schema(crate::tools::with_tool_schema(schema, &task.tools)) }
    }

    /// The messages of a call: the standing instruction, the history, and what is told and shown now.
    pub(super) fn messages(&self, s: &Session, system: &str, text: String, images: Vec<String>) -> Vec<Message> {
        let mut messages = vec![Message { role: Role::System, text: system.to_string(), cache: true, ..Default::default() }];
        messages.extend(s.memory.history(self.config.keep_images).into_iter().map(|mut message| {
            if message.role == Role::Assistant {
                message.text = model::wire::sent(&message.text);
            }
            message
        }));
        // The prompt grows only at its end, so the provider caches up to the end of the history. One that finds a cached prefix
        // only where an earlier request marked one (the recorded runs read the system prompt back and none of the history, though
        // every message before the last look was the same words as the call before) is given that place too: the end of the
        // history the call before sent, a turn back.
        let end = messages.len() - 1;
        messages[end].cache = true;
        if end >= 3 {
            messages[end - 2].cache = true;
        }
        messages.push(Message { role: Role::User, text, images, cache: false });
        messages
    }
}
