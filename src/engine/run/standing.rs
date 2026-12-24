//! What a call of a run's models begins with, put together in one place for a step and for the run's last word: a provider bills
//! what a prompt shares with the call before it, from the first byte on, at a fraction of the price, and one word that differs
//! near its start makes all of it new.

use super::*;

/// The standing instruction and the form of the reply, which name the parts of a reply as a model is given them
/// (`model::wire`).
pub(super) struct Standing {
    pub system: String,
    pub schema: serde_json::Value,
    /// What the instruction says otherwise now than the model was told, for the look this is made for (`Instruction`).
    pub changed: Option<String>,
}

/// The instruction as the requests of a run begin with it. What the person allows, or what comes to be known of the task, changes it
/// while the run goes on, and one line of it that is another makes the whole history after it new to the provider: a no of the
/// person's had 38 000 tokens read anew (2026-12-24). So it stays as it was sent while the history does, and what has changed is told
/// with the look, where it stands from then on. A fold makes the history new anyway, and takes the turns such a thing was told in:
/// then the instruction is sent as it is by then. A change is told with its look all the same: a turn before it may tell otherwise.
#[derive(Clone, Debug, Default)]
pub(crate) struct Instruction {
    sent: String,
    /// The folds of the history it was sent after.
    folds: u32,
    /// What the model knows it to be, by the looks it has answered.
    known: String,
    /// What it is as the look being answered tells it.
    told: Option<String>,
}

impl Instruction {
    /// What to send for the instruction `now`, and what of it the look has to tell.
    fn send(&mut self, now: String, folds: u32, first: bool) -> (String, Option<String>) {
        if first || self.sent.is_empty() || self.folds != folds {
            self.sent = now.clone();
            self.folds = folds;
        }
        if first || self.known.is_empty() {
            self.known = now.clone();
        }
        let changed = (self.known != now).then(|| changes(&self.known, &now)).filter(|told| !told.is_empty());
        self.told = Some(now);
        (self.sent.clone(), changed)
    }

    /// The look that told it was answered, and stands in the history.
    pub(super) fn answered(&mut self) {
        if let Some(told) = self.told.take() {
            self.known = told;
        }
    }
}

/// The lines of an instruction that are not in the other, each under the heading it stands under.
fn lines_not_in(of: &str, other: &str) -> String {
    let there: std::collections::HashSet<&str> = other.lines().map(str::trim_end).collect();
    let (mut out, mut heading, mut under) = (String::new(), "", "");
    for line in of.lines().map(str::trim_end) {
        if line.starts_with('#') {
            heading = line;
        }
        if line.is_empty() || there.contains(line) {
            continue;
        }
        if heading != under && line != heading {
            out.push_str(&format!("{heading}\n"));
        }
        under = heading;
        out.push_str(&format!("{line}\n"));
    }
    out
}

/// What has changed from one instruction to the next, in its own lines; empty when nothing a reader would see has.
fn changes(known: &str, now: &str) -> String {
    let (new, gone) = (lines_not_in(now, known), lines_not_in(known, now));
    let mut out = String::new();
    if !new.is_empty() {
        out.push_str(&format!("Your instructions have changed. From now on these lines hold:\n{new}"));
    }
    if !gone.is_empty() {
        out.push_str(&format!("{} these lines of them hold no more:\n{gone}", if new.is_empty() { "Your instructions have changed:" } else { "And" }));
    }
    out
}

/// How many bytes two texts share from the first on, up to the end of a character.
fn shared(text: &str, other: &str) -> usize {
    let mut same = text.bytes().zip(other.bytes()).take_while(|(a, b)| a == b).count();
    while !text.is_char_boundary(same) {
        same -= 1;
    }
    same
}

impl Agent {
    /// The same for every call of a run, as long as its history is.
    pub(super) fn standing(&self, s: &mut Session) -> Standing {
        // Whether the checker is wired in at all, and not whether it answers now: a check that fails along the way does not
        // change the cached prompt.
        let checks = self.checks_available();
        let task = &s.task;
        let mut system = prompt::system_prompt(task, &s.profile, &self.config, checks);
        // The run's own part of a task that is worked on in parts: all before it is the same for every part.
        system.push_str(&prompt::own_part(task));
        let schema = model::reply_schema_with_browser(task.survey, checks, task.dom_mode(), task.hybrid(), &s.profile.vault, task.tabs, !task.milestones.is_empty(), !task.skills.is_empty(), task.browser);
        let schema = model::wire::schema(crate::tools::with_tool_schema(schema, &task.tools));
        let (system, changed) = s.instruction.send(system, s.memory.folds(), s.memory.is_empty());
        Standing { system, schema, changed }
    }

    /// The messages of a call: the standing instruction, the history, and what is told and shown now, of which the history will
    /// hold `kept`.
    pub(super) fn messages(&self, s: &Session, system: &str, text: String, images: Vec<String>, kept: &str) -> Vec<Message> {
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
        let kept = shared(&text, kept);
        messages.push(Message { role: Role::User, text, images, kept, ..Default::default() });
        messages
    }
}
