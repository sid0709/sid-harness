//! The missions of a host (a window, and later a profile). The host numbers each change of a mission, applies it to
//! the mission's snapshot, keeps both in its store, and tells its listeners: each view draws from what it is told.
//! What the person does comes in as an intent. Its changes are recorded here; the rest of its effects (what the run
//! is told, a run to begin or to stop) is for the platform to carry out, until the runs themselves live in the
//! harness (docs/agent-core.md in the app, H2).

use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

use super::form::fill_in;
use super::intend::{Effects, MissionVault, intend};
use super::protocol::{Change, FormId, FormReply, Intent, MissionEvent, MissionSnapshot};
use super::store::MissionStore;

/// Told every change a host records.
pub trait MissionListener: Send {
    fn changed(&self, mission: &str, event: &MissionEvent);
}

pub struct MissionHost {
    missions: HashMap<String, MissionSnapshot>,
    store: Option<MissionStore>,
    listeners: Vec<Box<dyn MissionListener>>,
    /// The moment, in milliseconds since 1970.
    clock: fn() -> u64,
    /// The last thing the store could not keep, for the platform to log.
    store_error: Option<String>,
}

impl MissionHost {
    /// A host that keeps its missions in `store`, or nothing outside memory with none.
    pub fn new(store: Option<MissionStore>) -> Self {
        Self { missions: HashMap::new(), store, listeners: Vec::new(), clock: now_ms, store_error: None }
    }

    /// The same host on another clock, for tests.
    pub fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    pub fn listen(&mut self, listener: Box<dyn MissionListener>) {
        self.listeners.push(listener);
    }

    /// A new, empty mission, and its id: `m-`, the moment in UTC and four hex digits (`m-20261214-093015-07af`).
    pub fn open(&mut self) -> String {
        loop {
            let id = mission_id((self.clock)(), salt());
            let kept = self.store.as_ref().is_some_and(|store| store.has(&id));
            if !kept && !self.missions.contains_key(&id) {
                self.missions.insert(id.clone(), MissionSnapshot::default());
                return id;
            }
        }
    }

    /// Takes up mission `id` as the store kept it. Whether there was one to take up.
    pub fn restore(&mut self, id: &str) -> Result<bool, String> {
        let Some(store) = &self.store else {
            return Ok(false);
        };
        let Some(mission) = store.load(id)? else {
            return Ok(false);
        };
        self.missions.insert(id.to_owned(), mission);
        Ok(true)
    }

    pub fn snapshot(&self, id: &str) -> Option<&MissionSnapshot> {
        self.missions.get(id)
    }

    /// The ids of the missions this host holds.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.missions.keys().map(String::as_str)
    }

    pub fn store(&self) -> Option<&MissionStore> {
        self.store.as_ref()
    }

    /// Lets go of the mission; its store keeps it.
    pub fn close(&mut self, id: &str) -> Option<MissionSnapshot> {
        self.missions.remove(id)
    }

    /// Records a change of mission `id`: numbered after its last change, applied, kept and told. None for a mission
    /// this host does not hold.
    pub fn record(&mut self, id: &str, change: Change) -> Option<MissionEvent> {
        let mission = self.missions.get_mut(id)?;
        let event = MissionEvent { seq: mission.seq + 1, at_ms: (self.clock)(), change };
        mission.apply(&event);
        if let Some(store) = &self.store {
            // Every change goes into the log at once; the snapshot is written again when it holds something a resume
            // needs. Reading the mission back applies the log after the snapshot, so nothing is lost between them. Only a
            // suggestion stands in the snapshot alone, which loses it once it is answered.
            let logged = if matches!(event.change, Change::Suggested { .. }) { Ok(()) } else { store.append(id, &event) };
            let kept = logged.and_then(|()| {
                if rewrites_snapshot(&event.change) { store.save(id, mission) } else { Ok(()) }
            });
            if let Err(error) = kept {
                self.store_error = Some(error);
            }
        }
        for listener in &self.listeners {
            listener.changed(id, &event);
        }
        Some(event)
    }

    /// What the person's intent comes to for mission `id`. Its changes are recorded before this returns. The rest of
    /// the effects is the platform's to carry out. None for a mission this host does not hold.
    pub fn intend(&mut self, id: &str, intent: Intent, vault: &mut dyn MissionVault) -> Option<Effects> {
        let effects = intend(self.missions.get(id)?, intent, vault);
        for change in effects.changes.iter().cloned() {
            self.record(id, change);
        }
        Some(effects)
    }

    /// What the person did with the run's secure form comes to for mission `id` (`fill_in`), recorded and carried out as an intent is.
    pub fn fill_in(&mut self, id: &str, form: FormId, reply: FormReply) -> Option<Effects> {
        let effects = fill_in(self.missions.get(id)?, form, reply);
        for change in effects.changes.iter().cloned() {
            self.record(id, change);
        }
        Some(effects)
    }

    /// What the store last could not keep, taken: the missions go on in memory meanwhile.
    pub fn take_store_error(&mut self) -> Option<String> {
        self.store_error.take()
    }
}

/// Whether a change holds something a resume needs at once: a run's beginning and end, a question and its answer,
/// a wait, an offer, the plan. Lines of work only go into the log, and so do files, whose words come right after.
fn rewrites_snapshot(change: &Change) -> bool {
    !matches!(
        change,
        Change::Given { .. }
            | Change::Step { .. }
            | Change::Note { .. }
            | Change::Status { .. }
            | Change::Resources { .. }
            | Change::Picture { .. }
            | Change::File { .. }
            | Change::Piece { .. }
            | Change::Draft { .. }
            | Change::Form { .. }
            | Change::Reached { .. }
    )
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// Sixteen bits that differ from call to call: the standard library's hasher is keyed at random, and each new one
/// differently.
fn salt() -> u16 {
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos()));
    (hasher.finish() & 0xffff) as u16
}

/// `m-YYYYMMDD-HHMMSS-xxxx`, in UTC.
pub(crate) fn mission_id(at_ms: u64, salt: u16) -> String {
    let secs = i64::try_from(at_ms / 1_000).unwrap_or(i64::MAX);
    let (year, month, day) = crate::trace::civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!("m-{year:04}{month:02}{day:02}-{:02}{:02}{:02}-{salt:04x}", rem / 3_600, rem % 3_600 / 60, rem % 60)
}
