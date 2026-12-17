use serde::{Deserialize, Serialize};

mod memory;
pub use memory::{MEMORY_USE_INSTRUCTION, MemoryPurpose, MemoryUse};

/// The source of a resource used by an agent run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    Skill,
    Memory,
    App,
    Mcp,
    Plugin,
    /// An entry of the person's Key Vault, used without its value being read (`keys`).
    Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceStatus {
    Opened,
    Started,
    Succeeded,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ResourceKey {
    pub kind: ResourceKind,
    pub id: String,
}

/// Display metadata for resource activity. Bodies, tool arguments, results and
/// credentials are kept out of this record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceEvent {
    pub run_id: String,
    pub step: u32,
    pub sequence: usize,
    pub kind: ResourceKind,
    pub id: String,
    pub title: String,
    pub status: ResourceStatus,
    /// How the model reported using a memory it could actually read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<MemoryPurpose>,
    /// The skill or tool the model associated with the memory. Consumers can
    /// confirm it was opened or called from that resource's own activity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<ResourceKey>,
}

impl ResourceEvent {
    pub fn key(&self) -> ResourceKey {
        ResourceKey {
            kind: self.kind,
            id: self.id.clone(),
        }
    }
}

impl crate::session::Session {
    pub(crate) fn record_resource(
        &mut self,
        kind: ResourceKind,
        id: String,
        title: String,
        status: ResourceStatus,
    ) -> &ResourceEvent {
        let sequence = self.resource_events.len();
        self.resource_events.push(ResourceEvent {
            run_id: self.id.clone(),
            step: self.step,
            sequence,
            kind,
            id,
            title,
            status,
            purpose: None,
            related: None,
        });
        &self.resource_events[sequence]
    }
}

impl crate::session::Session {
    pub(crate) fn record_action_resources(&mut self, results: &[crate::observe::ActionResult]) {
        use crate::action::Kind;

        for result in results
            .iter()
            .filter(|result| result.ok && !result.held && !result.skipped && !result.unreached)
        {
            let metadata = match self.by_id.get(&result.id).map(|action| &action.kind) {
                Some(Kind::Upload {
                    resource,
                    file_name,
                    ..
                }) => Some((format!("file:{resource}"), file_name.clone())),
                Some(Kind::Type {
                    vault: Some(id), ..
                }) => self
                    .profile
                    .vault
                    .field(id)
                    .map(|field| (format!("field:{id}"), field.label.clone())),
                _ => None,
            };
            if let Some((id, title)) = metadata
                && self.reported_resource_actions.insert(result.id.clone())
            {
                self.record_resource(ResourceKind::Memory, id, title, ResourceStatus::Succeeded);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        action::{Action, Kind},
        observe::ActionResult,
        profile::Profile,
        session::Session,
        task::Task,
    };

    #[test]
    fn only_a_confirmed_attachment_records_usage_and_it_records_once() {
        let mut session = Session::new(Task::new("Attach the itinerary"), Profile::default());
        let id = "action-1".to_owned();
        session.by_id.insert(
            id.clone(),
            Action::new(
                id.clone(),
                Kind::Upload {
                    x: 10.0,
                    y: 10.0,
                    resource: "itinerary".into(),
                    file_name: "Itinerary.pdf".into(),
                },
            ),
        );
        let mut result = ActionResult {
            id,
            ..ActionResult::default()
        };
        session.record_action_resources(&[result.clone()]);
        assert!(session.resource_events.is_empty());
        result.ok = true;
        session.record_action_resources(&[result.clone(), result]);
        assert_eq!(session.resource_events.len(), 1);
        assert_eq!(session.resource_events[0].id, "file:itinerary");
        assert_eq!(session.resource_events[0].status, ResourceStatus::Succeeded);
    }
}
