//! The model that finds what the Memory Vault should hold (the app's docs/diary-memory-keys.md §5.2): after a run of a
//! mission, it reads what the person said in that run and the memories as they stand, and answers with the changes
//! to make, most often none. It reads the person's own words only, never a page, a tool's answer or the agent's words
//! (the agent's questions are shown beside the answers they asked for, and only so): a page cannot write a memory. What
//! it answers is applied under guards in code: a few changes a run, no pinned memory touched, nothing that looks like a
//! secret, nothing kept twice. It is kept at once here (`remember`), or suggested to the person (`suggested`).

#[cfg(test)]
mod tests;

use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use super::{By, Kind, Memories, Memory, Refusal, Source, change, load};
use crate::mission::{AskKind, Line, MissionSnapshot};
use crate::model::{clip_text, parse_json};
use crate::ports::{Error, ErrorKind, Message, Model, ModelRequest, Role};
use crate::secrets::Secrets;

/// What the writer is asked for.
pub const PROMPT: &str = include_str!("writer.md");
/// The name its reply schema is sent under.
pub const SCHEMA_NAME: &str = "memory_changes";
/// The most changes one run makes.
pub const MAX_CHANGES: usize = 3;
/// The most characters of what was said in a run the writer reads.
const WORDS_CHARS: usize = 12_000;

/// One thing said in a run: by the person, or a question of the agent's shown beside their answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub person: bool,
    pub text: String,
}

/// What the writer asked for: a change, before the guards.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Proposed {
    pub op: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub site: Option<String>,
}

/// How a memory changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    Added,
    Updated,
    Removed,
}

/// A change made, for a view to say: what became of which memory, and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remembered {
    pub how: How,
    pub id: String,
    pub kind: Kind,
    pub text: String,
}

/// What a run came to in the Memory Vault.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub changes: Vec<Remembered>,
    /// A change was left out because it held what looks like a secret: that belongs in the Key Vault.
    pub secret_left_out: bool,
    /// A memory was left out because the Memory Vault holds as many as it can.
    pub full: bool,
}

/// What was said in the mission's last run, in order: the person's words (redacted), and the questions of the
/// agent's that they answered. A private answer says only that it was given privately; a question for a private
/// value is left out.
pub fn words_of_run(mission: &MissionSnapshot) -> Vec<Said> {
    let ends: Vec<usize> = mission.lines.iter().enumerate().filter(|(_, line)| matches!(line, Line::Took { .. })).map(|(at, _)| at).collect();
    let ended = matches!(mission.lines.last(), Some(Line::Took { .. }));
    let from = match (ended, ends.len()) {
        (true, n) if n >= 2 => ends[n - 2] + 1,
        (true, _) => 0,
        (false, 0) => 0,
        (false, n) => ends[n - 1] + 1,
    };
    let none = Secrets::default();
    let mut said = Vec::new();
    for line in &mission.lines[from.min(mission.lines.len())..] {
        match line {
            Line::Person { text } => said.push(Said { person: true, text: crate::diary::clean(text, &none) }),
            Line::Ask { ask } => {
                let Some(asked) = mission.asks.iter().find(|known| known.id == *ask) else { continue };
                if matches!(asked.kind, AskKind::Private | AskKind::Detail { private: true, .. }) {
                    continue;
                }
                said.push(Said { person: false, text: asked.question.text.trim().to_string() });
            }
            Line::Fact { question } => {
                said.push(Said { person: false, text: question.trim().to_string() });
                let answered = mission.facts.iter().rev().find(|fact| fact.question == *question).and_then(|fact| fact.answered);
                if let Some(yes) = answered {
                    said.push(Said { person: true, text: if yes { "Yes" } else { "No" }.to_string() });
                }
            }
            _ => {}
        }
    }
    said.retain(|said| !said.text.is_empty());
    said
}

/// What the writer is given: today's date, the memories as they stand, and what was said in the run.
pub fn material(memories: &[Memory], said: &[Said], today: &str) -> String {
    let mut out = format!("Today is {today}.\n\nThe memories as they stand:\n");
    if memories.is_empty() {
        out.push_str("(none)\n");
    }
    for memory in memories {
        let pinned = if memory.pinned { " · pinned" } else { "" };
        let site = if memory.site.is_empty() { String::new() } else { format!(" · on {}", memory.site) };
        let text = memory.text.lines().collect::<Vec<_>>().join(" / ");
        out.push_str(&format!("- {} · {}{pinned}{site} · {text}\n", memory.id, memory.kind.name()));
    }
    out.push_str("\nWhat was said during the task, in order:\n");
    out.push_str(&spoken(said));
    out
}

/// What was said in a run, a line for each time, as a model reads it.
pub(super) fn spoken(said: &[Said]) -> String {
    let mut words = String::new();
    for said in said {
        let who = if said.person { "The person" } else { "The agent asked" };
        words.push_str(&format!("- {who}: {}\n", said.text.lines().collect::<Vec<_>>().join(" / ")));
    }
    clip_text(&words, WORDS_CHARS)
}

/// The person's own words of a run, which a memory keeps as its source.
pub(super) fn own_words(said: &[Said]) -> String {
    said.iter().filter(|said| said.person).map(|said| said.text.as_str()).collect::<Vec<_>>().join(" / ")
}

fn schema() -> serde_json::Value {
    let or_null = |schema: serde_json::Value| json!({"anyOf": [{"type": "null"}, schema]});
    let change = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["op", "id", "kind", "text", "site"],
        "properties": {
            "op": {"type": "string", "enum": ["add", "update", "remove"]},
            "id": or_null(json!({"type": "string"})),
            "kind": or_null(json!({"type": "string", "enum": ["instruction", "preference", "fact"]})),
            "text": or_null(json!({"type": "string"})),
            "site": or_null(json!({"type": "string"})),
        },
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["changes"],
        "properties": {"changes": {"type": "array", "items": change}},
    })
}

/// Asks `model` what the run changes in the Memory Vault.
pub fn ask(model: &dyn Model, memories: &[Memory], said: &[Said], today: &str) -> Result<Vec<Proposed>, Error> {
    let messages = vec![
        Message { role: Role::System, text: PROMPT.replace("{changes}", &MAX_CHANGES.to_string()), cache: true, ..Default::default() },
        Message { role: Role::User, text: material(memories, said, today), ..Default::default() },
    ];
    let response = model.complete(ModelRequest { messages, schema_name: SCHEMA_NAME.to_string(), schema: schema() })?;
    #[derive(Deserialize)]
    struct Reply {
        #[serde(default)]
        changes: Vec<Proposed>,
    }
    let reply: Reply = parse_json(&response.content)
        .map_err(|why| Error::new(ErrorKind::Server, format!("the memory's changes could not be read: {why}")))?;
    Ok(reply.changes)
}

/// Makes the changes the writer asked for, under the guards: the first `MAX_CHANGES` that hold, from `words` (the
/// person's, kept as the source) on `today`.
pub fn apply(memories: &mut Memories, proposed: Vec<Proposed>, words: &str, today: &str, now_ms: u64) -> Outcome {
    let mut outcome = Outcome::default();
    for change in proposed {
        if outcome.changes.len() >= MAX_CHANGES {
            break;
        }
        let text = change.text.as_deref().unwrap_or("");
        let kind = change.kind.as_deref().and_then(Kind::parse);
        let id = change.id.as_deref().unwrap_or("").trim().to_string();
        let made = match change.op.trim() {
            "add" => {
                let Some(kind) = kind else { continue };
                let source = Source { by: By::Ai, day: today.to_string(), words: words.to_string() };
                let site = change.site.as_deref().unwrap_or("");
                memories.add(kind, text, site, source, now_ms).map(|id| as_kept(memories, How::Added, id))
            }
            "update" => memories.update(&id, kind, text, By::Ai, today, now_ms).map(|()| as_kept(memories, How::Updated, id)),
            "remove" => memories
                .remove(&id, By::Ai)
                .map(|gone| Remembered { how: How::Removed, id: gone.id, kind: gone.kind, text: gone.text }),
            _ => continue,
        };
        match made {
            Ok(remembered) => outcome.changes.push(remembered),
            Err(Refusal::Secret) => outcome.secret_left_out = true,
            Err(Refusal::Full) => outcome.full = true,
            Err(_) => {}
        }
    }
    outcome
}

/// A memory as it was just kept, for a view to say.
pub(super) fn as_kept(memories: &Memories, how: How, id: String) -> Remembered {
    let (kind, text) = memories.get(&id).map(|memory| (memory.kind, memory.text.clone())).unwrap_or_default();
    Remembered { how, id, kind, text }
}

/// Has `model` keep the Memory Vault in `folder` after a run in which `said` was said, on `today`: nothing when the
/// person turned the writer off or said nothing. The model is asked outside the lock, and its changes are made on the
/// file as it is then.
pub fn remember(folder: &Path, model: &dyn Model, said: &[Said], today: &str, now_ms: u64) -> Result<Outcome, String> {
    let memories = load(folder);
    if !memories.automatic || !said.iter().any(|said| said.person) {
        return Ok(Outcome::default());
    }
    let proposed = ask(model, &memories.memories, said, today).map_err(|why| why.message)?;
    if proposed.is_empty() {
        return Ok(Outcome::default());
    }
    change(folder, |memories| apply(memories, proposed, &own_words(said), today, now_ms))
}
