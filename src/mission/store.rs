//! Where missions are kept. Each mission has a folder with two files:
//!
//! - `events.jsonl`, its numbered changes, appended to;
//! - `snapshot.json`, its snapshot, written whole through a temporary file and a rename, so it is never half
//!   written.
//!
//! A mission is read back from its snapshot and the changes logged after it, so a quit or a crash between the two
//! writes loses nothing. A host that keeps nothing (a private window) has no store.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use super::protocol::{How, MissionEvent, MissionSnapshot};

const EVENTS: &str = "events.jsonl";
const SNAPSHOT: &str = "snapshot.json";

/// A kept mission, as a list of missions shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissionSummary {
    pub id: String,
    pub title: String,
    /// A run was going on when it was last kept. Read back by a new host, that run was cut off.
    pub running: bool,
    /// How its last run ended.
    pub ended: Option<How>,
    /// When its last change happened, in milliseconds since 1970.
    pub updated_ms: u64,
}

/// The folder that holds a host's missions.
#[derive(Clone, Debug)]
pub struct MissionStore {
    root: PathBuf,
}

impl MissionStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder of mission `id`. An id names a folder of the store and nothing outside it.
    fn folder(&self, id: &str) -> Result<PathBuf, String> {
        let valid = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if valid { Ok(self.root.join(id)) } else { Err(format!("not a mission id: {id:?}")) }
    }

    /// Whether the store has anything of mission `id`.
    pub fn has(&self, id: &str) -> bool {
        self.folder(id).is_ok_and(|folder| folder.exists())
    }

    /// Appends one numbered change to the mission's log.
    pub fn append(&self, id: &str, event: &MissionEvent) -> Result<(), String> {
        let folder = self.made(id)?;
        let mut line = serde_json::to_string(event).map_err(|e| format!("write a change of {id}: {e}"))?;
        line.push('\n');
        let path = folder.join(EVENTS);
        let mut file =
            OpenOptions::new().create(true).append(true).open(&path).map_err(|e| format!("open {}: {e}", path.display()))?;
        file.write_all(line.as_bytes()).map_err(|e| format!("write {}: {e}", path.display()))
    }

    /// Writes the mission's snapshot whole, through a temporary file and a rename.
    pub fn save(&self, id: &str, snapshot: &MissionSnapshot) -> Result<(), String> {
        let path = self.made(id)?.join(SNAPSHOT);
        let json = serde_json::to_vec(snapshot).map_err(|e| format!("write the snapshot of {id}: {e}"))?;
        let temporary = crate::kept::temporary(&path);
        fs::write(&temporary, json).map_err(|e| format!("write {}: {e}", temporary.display()))?;
        fs::rename(&temporary, &path).map_err(|e| format!("replace {}: {e}", path.display()))
    }

    /// The mission as it was kept: its snapshot, with the changes logged after it applied. None when the store has
    /// nothing of it.
    pub fn load(&self, id: &str) -> Result<Option<MissionSnapshot>, String> {
        let folder = self.folder(id)?;
        let (snapshot, events) = (folder.join(SNAPSHOT), folder.join(EVENTS));
        if !snapshot.exists() && !events.exists() {
            return Ok(None);
        }
        let mut mission = match fs::read(&snapshot) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("read {}: {e}", snapshot.display()))?,
            Err(error) if error.kind() == ErrorKind::NotFound => MissionSnapshot::default(),
            Err(error) => return Err(format!("read {}: {error}", snapshot.display())),
        };
        match fs::read_to_string(&events) {
            // The snapshot's own changes are skipped by their numbers. A line a crash cut off is the last one, and is
            // left out.
            Ok(log) => {
                for event in log.lines().filter_map(|line| serde_json::from_str::<MissionEvent>(line).ok()) {
                    mission.apply(&event);
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("read {}: {error}", events.display())),
        }
        Ok(Some(mission))
    }

    /// The missions kept, the one changed last first. A mission that cannot be read is left out.
    pub fn list(&self) -> Vec<MissionSummary> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut missions: Vec<MissionSummary> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .filter_map(|id| {
                let mission = self.load(&id).ok()??;
                Some(MissionSummary {
                    id,
                    title: mission.title,
                    running: mission.run.is_running(),
                    ended: mission.ended.map(|ended| ended.how),
                    updated_ms: mission.updated_ms,
                })
            })
            .collect();
        missions.sort_by(|a, b| b.updated_ms.cmp(&a.updated_ms).then_with(|| b.id.cmp(&a.id)));
        missions
    }

    /// Forgets the mission and everything kept of it.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let folder = self.folder(id)?;
        match fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(format!("remove {}: {error}", folder.display())),
            _ => Ok(()),
        }
    }

    /// The mission's folder, made when it is not there yet.
    fn made(&self, id: &str) -> Result<PathBuf, String> {
        let folder = self.folder(id)?;
        fs::create_dir_all(&folder).map_err(|e| format!("make {}: {e}", folder.display()))?;
        Ok(folder)
    }
}
