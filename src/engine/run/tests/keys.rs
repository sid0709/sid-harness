//! Keys go out as the hand's platform presses them (`act::keys`).

use super::*;

/// A run on a Mac pressed Control+Shift+End and Backspace fifteen times to clear a section; each press took one character away
/// (2026-12-10). The chord the model writes goes out as the hand's platform presses it: a Mac's chord on a Mac.
#[test]
fn a_key_action_goes_out_as_the_hands_platform_presses_it() {
    let reply = r#"{"status":"working","message":"Clearing.","actions":[{"kind":"key","keys":"Control+Shift+End Backspace"}]}"#;
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Fixed(reply)));
    let id = agent.start(Task::new("clear the section"), Profile::default());
    let step = agent.step(&id, look()).unwrap();
    let Kind::Key { keys } = &step.actions[0].kind else { panic!("{:?}", step.actions) };
    assert_eq!(keys, &crate::act::keys::for_hand("Control+Shift+End Backspace"));
    if cfg!(target_os = "macos") {
        assert_eq!(keys, "Meta+Shift+ArrowDown Backspace");
    }
}
