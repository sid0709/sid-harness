//! Missions kept in a store and read back.

use std::fs::{self, OpenOptions};
use std::io::Write;

use super::{plain, scratch};
use crate::mission::{Change, How, MissionEvent, MissionSnapshot, MissionStore};

fn event(seq: u64, change: Change) -> MissionEvent {
    MissionEvent { seq, at_ms: 1_000 * seq, change }
}

#[test]
fn a_mission_comes_back_from_its_snapshot_and_the_changes_logged_after_it() {
    let store = MissionStore::new(scratch("back"));
    let changes = vec![
        Change::Begun { goal: "Find a flight".into() },
        Change::Asked { question: plain("q1", "Which day?") },
        Change::Step { text: "Looking at fares".into() },
    ];
    let mut mission = MissionSnapshot::default();
    for (at, change) in (1..).zip(changes) {
        let event = event(at, change);
        mission.apply(&event);
        store.append("m-1", &event).expect("the change is kept");
        if at == 2 {
            store.save("m-1", &mission).expect("the snapshot is kept");
        }
    }
    assert_eq!(store.load("m-1").expect("it is read back"), Some(mission));
}

#[test]
fn a_change_a_crash_cut_off_is_left_out_and_the_log_alone_rebuilds_the_mission() {
    let root = scratch("cut");
    let store = MissionStore::new(&root);
    store.append("m-2", &event(1, Change::Begun { goal: "Read the page".into() })).expect("kept");
    store.append("m-2", &event(2, Change::Step { text: "Reading".into() })).expect("kept");
    let mut log = OpenOptions::new().append(true).open(root.join("m-2").join("events.jsonl")).expect("the log is there");
    log.write_all(b"{\"seq\":3,\"atMs\":3000,\"change\":{\"kind\":\"st").expect("a half-written line");
    let mission = store.load("m-2").expect("read back").expect("the mission is there");
    assert_eq!(mission.seq, 2);
    assert_eq!(mission.lines.len(), 2);
}

#[test]
fn an_id_names_a_folder_of_the_store_and_nothing_outside_it() {
    let store = MissionStore::new(scratch("ids"));
    for id in ["", "../m", "m/1", "m 1", ".", ".."] {
        assert!(store.append(id, &event(1, Change::Resumed)).is_err(), "{id:?}");
        assert!(store.load(id).is_err(), "{id:?}");
        assert!(!store.has(id), "{id:?}");
    }
    assert_eq!(store.load("m-none").expect("an unknown id is no error"), None);
}

#[test]
fn the_list_shows_the_mission_changed_last_first_and_a_removed_one_goes() {
    let store = MissionStore::new(scratch("list"));
    let mut done = MissionSnapshot::default();
    done.apply(&event(1, Change::Begun { goal: "Order the gift".into() }));
    done.apply(&event(2, Change::Finished { answered: true, text: "Ordered.".into(), sources: Vec::new() }));
    store.save("m-done", &done).expect("kept");
    let mut working = MissionSnapshot::default();
    working.apply(&event(5, Change::Begun { goal: "Book a table".into() }));
    store.save("m-working", &working).expect("kept");
    let list = store.list();
    let ids: Vec<&str> = list.iter().map(|mission| mission.id.as_str()).collect();
    assert_eq!(ids, ["m-working", "m-done"]);
    assert!(list[0].running);
    assert_eq!(list[1].ended, Some(How::Done));
    assert_eq!(list[1].title, "Order the gift");
    store.remove("m-working").expect("removed");
    store.remove("m-working").expect("removing it again is no error");
    assert_eq!(store.list().len(), 1);
}

#[test]
fn the_snapshot_is_replaced_whole_and_leaves_no_temporary_file() {
    let root = scratch("whole");
    let store = MissionStore::new(&root);
    let mut mission = MissionSnapshot::default();
    for seq in 1..=3 {
        mission.apply(&event(seq, Change::Step { text: format!("Step {seq}") }));
        store.save("m-3", &mission).expect("kept");
    }
    let files: Vec<String> = fs::read_dir(root.join("m-3"))
        .expect("the folder is there")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, ["snapshot.json"]);
    assert_eq!(store.load("m-3").expect("read back"), Some(mission));
}
