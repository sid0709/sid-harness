//! A host's missions: numbered, applied, kept, told, and taken up again.

use std::sync::{Arc, Mutex};

use super::{FakeVault, plain, scratch};
use crate::mission::{
    AskState, Change, Intent, MissionEvent, MissionHost, MissionListener, MissionStore, RunCommand,
};

/// Keeps which mission changed, and the change's number.
struct Heard(Arc<Mutex<Vec<(String, u64)>>>);

impl MissionListener for Heard {
    fn changed(&self, mission: &str, event: &MissionEvent) {
        self.0.lock().expect("the list").push((mission.to_owned(), event.seq));
    }
}

#[test]
fn changes_are_numbered_applied_kept_and_told() {
    let root = scratch("host-told");
    let heard = Arc::new(Mutex::new(Vec::new()));
    let mut host = MissionHost::new(Some(MissionStore::new(&root)));
    host.listen(Box::new(Heard(heard.clone())));
    let id = host.open();
    let first = host.record(&id, Change::Begun { goal: "Find a flight".into() }).expect("held");
    let second = host.record(&id, Change::Step { text: "Looking at fares".into() }).expect("held");
    assert_eq!((first.seq, second.seq), (1, 2));
    assert_eq!(*heard.lock().expect("the list"), vec![(id.clone(), 1), (id.clone(), 2)]);
    let kept = MissionStore::new(&root).load(&id).expect("read back");
    assert_eq!(kept.as_ref(), host.snapshot(&id));
    assert_eq!(host.take_store_error(), None);
}

#[test]
fn an_intent_s_changes_are_recorded_and_what_the_run_is_told_comes_back() {
    let mut host = MissionHost::new(None);
    let id = host.open();
    host.record(&id, Change::Begun { goal: "Book a table".into() });
    host.record(&id, Change::Asked { question: plain("q1", "Which day?") });
    let effects = host.intend(&id, Intent::Type { text: "Friday".into() }, &mut FakeVault::default()).expect("held");
    assert_eq!(effects.commands, vec![RunCommand::Answer { id: "q1".into(), text: "Friday".into(), allow: None }]);
    let mission = host.snapshot(&id).expect("held");
    assert_eq!(mission.seq, 3);
    assert_eq!(mission.asks[0].state, AskState::Answered { card: "Friday".into() });
}

#[test]
fn a_mission_kept_by_one_host_is_taken_up_by_the_next() {
    let root = scratch("host-next");
    let id = {
        let mut host = MissionHost::new(Some(MissionStore::new(&root)));
        let id = host.open();
        host.record(&id, Change::Begun { goal: "Fill the form".into() });
        host.record(&id, Change::Step { text: "Typing the name".into() });
        id
    };
    let mut next = MissionHost::new(Some(MissionStore::new(&root)));
    assert!(next.restore(&id).expect("read back"));
    let mission = next.snapshot(&id).expect("held");
    assert_eq!(mission.seq, 2);
    assert!(mission.run.is_running(), "its run was cut off, and the platform says so");
    assert_eq!(next.record(&id, Change::Stopped { message: "Sid was closed.".into() }).expect("held").seq, 3);
    assert!(!next.restore("m-none").expect("an unknown id is no error"));
    assert!(!MissionHost::new(None).restore(&id).expect("no store"), "a host with no store has nothing to take up");
}

#[test]
fn a_mission_id_is_the_moment_in_utc_with_four_hex_digits_and_is_never_given_twice() {
    let mut host = MissionHost::new(None).with_clock(|| 86_400_000 + 3_661_000);
    let first = host.open();
    let second = host.open();
    assert!(first.starts_with("m-19700102-010101-"), "{first}");
    assert_eq!(first.len(), "m-19700102-010101-07af".len());
    assert_ne!(first, second);
    assert_eq!(crate::mission::host::mission_id(0, 0x07af), "m-19700101-000000-07af");
}

#[test]
fn a_change_for_a_mission_the_host_does_not_hold_is_refused() {
    let mut host = MissionHost::new(None);
    assert!(host.record("m-none", Change::Resumed).is_none());
    assert!(host.intend("m-none", Intent::Stop, &mut FakeVault::default()).is_none());
    let id = host.open();
    assert!(host.close(&id).is_some());
    assert!(host.record(&id, Change::Resumed).is_none());
}

#[test]
fn what_the_store_cannot_keep_is_kept_for_the_platform_to_say_and_the_mission_goes_on() {
    let root = scratch("host-broken");
    std::fs::write(&root, "not a folder").expect("a file where the store's folder would be");
    let mut host = MissionHost::new(Some(MissionStore::new(&root)));
    let id = host.open();
    assert!(host.record(&id, Change::Begun { goal: "Read the page".into() }).is_some());
    assert_eq!(host.snapshot(&id).expect("held").seq, 1);
    assert!(host.take_store_error().is_some());
    assert_eq!(host.take_store_error(), None, "it is said once");
    let _ = std::fs::remove_file(&root);
}
