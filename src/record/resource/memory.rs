use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ResourceEvent, ResourceKey, ResourceKind, ResourceStatus};
use crate::{session::Session, vault::Vault};

const MAX_MEMORY_USES_PER_STEP: usize = 12;
/// The most characters of a memory a view shows as the title of its use.
const MEMORY_TITLE_CHARS: usize = 80;

pub const MEMORY_USE_INSTRUCTION: &str = "In memoryUses, report only memories that materially informed this step or answer. Use their exact reference IDs as shown, and select a purpose. Set relatedId to the exact skill name or tool ID only when that resource was used with the memory; otherwise use null. Use an empty list when you used no memories. Never include memory values, credentials, or tool arguments in this list.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryPurpose {
    Answer,
    Personalize,
    Choose,
    Fill,
    Verify,
}

/// The model's report, checked against the vault before it becomes activity.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryUse {
    pub id: String,
    pub purpose: MemoryPurpose,
    #[serde(default)]
    pub related_id: Option<String>,
}

impl MemoryUse {
    pub fn schema() -> Value {
        json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "id": {"type": "string"},
                    "purpose": {"type": "string", "enum": ["answer", "personalize", "choose", "fill", "verify"]},
                    "relatedId": {"anyOf": [{"type": "null"}, {"type": "string"}]}
                },
                "required": ["id", "purpose", "relatedId"],
                "additionalProperties": false
            }
        })
    }

    /// Give a saved answer and a vault field distinct references even if their ids match.
    pub fn field_id(key: &str) -> String {
        format!("field:{key}")
    }

    /// Resolve readable memories into display-only activity. The host supplies what was shown
    /// and which skills or tools can be named, so model-provided labels never reach the event.
    pub fn events(
        uses: Vec<Value>,
        vault: &Vault,
        answer_shown: impl Fn(&str) -> bool,
        related: impl Fn(&str) -> Option<ResourceKey>,
        run_id: &str,
        step: u32,
        first_sequence: usize,
    ) -> Vec<ResourceEvent> {
        let mut events: Vec<ResourceEvent> = Vec::new();
        for report in uses.into_iter().take(MAX_MEMORY_USES_PER_STEP) {
            let Ok(report) = serde_json::from_value::<Self>(report) else {
                continue;
            };
            let id = report.id.trim();
            let entry = if id.starts_with("memory:") {
                // A memory of the Memory Vault is named by its reference, and shown by its first words.
                vault
                    .memory(id)
                    .map(|memory| (crate::memories::reference(&memory.id), crate::model::clip_text(memory.text.lines().next().unwrap_or(""), MEMORY_TITLE_CHARS)))
            } else {
                match id.strip_prefix("field:") {
                    Some(key) => vault
                        .field(key)
                        .filter(|field| field.shown())
                        .map(|field| (Self::field_id(&field.key), field.label.clone())),
                    None => vault
                        .answer(id)
                        .filter(|answer| answer_shown(&answer.id))
                        .map(|answer| (answer.id.clone(), answer.title.clone())),
                }
            };
            let Some((id, title)) = entry else {
                continue;
            };
            let related = report
                .related_id
                .as_deref()
                .and_then(|id| related(id.trim()));
            if events.iter().any(|event| {
                event.id == id && event.purpose == Some(report.purpose) && event.related == related
            }) {
                continue;
            }
            events.push(ResourceEvent {
                run_id: run_id.to_owned(),
                step,
                sequence: first_sequence + events.len(),
                kind: ResourceKind::Memory,
                id,
                title,
                status: ResourceStatus::Opened,
                purpose: Some(report.purpose),
                related,
            });
        }
        events
    }
}

impl Session {
    pub(crate) fn record_memory_uses(&mut self, uses: Vec<Value>) {
        let events = MemoryUse::events(
            uses,
            &self.profile.vault,
            |id| self.recalled.iter().any(|opened| opened == id),
            |id| {
                let skill = self.task.skill(id);
                let tool = self.task.tools.iter().find(|tool| {
                    tool.id == id
                        && matches!(
                            tool.kind,
                            ResourceKind::App | ResourceKind::Mcp | ResourceKind::Plugin
                        )
                });
                match (skill, tool) {
                    (Some(skill), None) => Some(ResourceKey {
                        kind: ResourceKind::Skill,
                        id: skill.name.clone(),
                    }),
                    (None, Some(tool)) => Some(ResourceKey {
                        kind: tool.kind,
                        id: tool.id.clone(),
                    }),
                    _ => None,
                }
            },
            &self.id,
            self.step,
            self.resource_events.len(),
        );
        self.resource_events.extend(events);
    }
}
