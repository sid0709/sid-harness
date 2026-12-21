use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use super::*;
use crate::mission::{Teller, Told};

fn read(folder: &Path) -> serde_json::Value {
    let text = fs::read_to_string(folder.join(FILE)).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn cause(folder: &Path) -> String {
    read(folder)["cause"].as_str().unwrap().to_owned()
}

/// Waits up to two seconds for the file to say `wanted`.
fn comes_to(folder: &Path, wanted: &str) -> bool {
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        if cause(folder) == wanted {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn a_run_is_running_until_it_says_how_it_ended() {
    let temp = tempfile::tempdir().unwrap();
    let ending = Ending::begin(temp.path());
    assert_eq!(cause(temp.path()), "running");
    ending.end(&Ok("Done.".into()), false);
    assert_eq!(cause(temp.path()), "answered");
}

#[test]
fn a_stop_a_failure_and_a_panic_are_told_apart() {
    let temp = tempfile::tempdir().unwrap();
    Ending::begin(temp.path()).end(&Err("Stopped.".into()), true);
    assert_eq!(cause(temp.path()), "stopped");
    Ending::begin(temp.path()).end(&Err("The page did not load.".into()), false);
    assert_eq!(cause(temp.path()), "failed");
    let folder = temp.path().to_owned();
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ending = Ending::begin(&folder);
        panic!("a bug in a step");
    }));
    assert_eq!(cause(temp.path()), "crashed");
}

#[test]
fn a_run_that_waits_for_the_person_says_what_for_and_goes_on() {
    let temp = tempfile::tempdir().unwrap();
    let ending = Ending::begin(temp.path());
    let held = waiting("The page cannot be read.");
    assert_eq!(cause(temp.path()), "waiting");
    assert_eq!(read(temp.path())["said"], "The page cannot be read.");
    drop(held);
    assert_eq!(cause(temp.path()), "running");
    ending.end(&Ok("Done.".into()), false);
    assert_eq!(cause(temp.path()), "answered");
    // With no run on the thread, a wait changes nothing.
    drop(waiting("nobody's run"));
}

#[test]
fn a_run_that_does_not_move_is_said_to_have_stalled_and_moves_again() {
    let temp = tempfile::tempdir().unwrap();
    let told = Arc::new(Mutex::new(Vec::new()));
    let teller = {
        let told = told.clone();
        Teller::new(move |message: Told| {
            if let Told::Note { text, .. } = message {
                told.lock().unwrap().push(text);
            }
        })
    };
    let page = temp.path().join("d3056b3b");
    fs::create_dir_all(&page).unwrap();
    let ending = Ending::with_times(
        temp.path(),
        Some(teller),
        Duration::from_millis(300),
        Duration::from_millis(20),
    );
    fs::write(
        page.join("diagnostics.jsonl"),
        "{\"phase\":\"observe\"}\n{\"phase\":\"observe.start\",\"retry\":true}\n",
    )
    .unwrap();
    assert!(comes_to(temp.path(), "stalled"), "{}", read(temp.path()));
    let said = read(temp.path())["said"].as_str().unwrap().to_owned();
    assert!(
        said.contains("the last step it wrote was observe.start"),
        "{said}"
    );
    assert_eq!(told.lock().unwrap().len(), 1, "the person is told once");
    // The run writes again: it moves.
    fs::write(page.join("timeline.txt"), "step 32").unwrap();
    assert!(comes_to(temp.path(), "running"));
    // A run waiting for the person does not stall, however long it waits.
    let held = waiting("Solve the check");
    thread::sleep(Duration::from_millis(500));
    assert_eq!(cause(temp.path()), "waiting");
    drop(held);
    ending.end(&Ok("Done.".into()), false);
    assert_eq!(cause(temp.path()), "answered");
}
