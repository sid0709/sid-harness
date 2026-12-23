use super::*;

/// What a run clicked when the person wrote `words` while its one click was planned, and what the model was shown next.
fn written_meanwhile(name: &str, words: &'static str, sure: &'static [(&'static str, f64)]) -> (Vec<String>, String) {
    let mut clients = Scripted::new("work", "{}", &Arc::default());
    clients.sure = sure;
    let (before, shown) = (clients.before.clone(), clients.shown.clone());
    before.lock().unwrap().push_back(r#"{"status":"working","message":"I am opening the timetable.","actions":[{"kind":"click","x":5,"y":5,"label":"Timetable"}]}"#.into());
    let (job, lines, seen, commands, runs) = begin(name, "Read the opening hours", clients);
    *seen.hears.lock().unwrap() = Some(Box::new(move |told| {
        if matches!(told, Told::Progress(said) if said == "I am opening the timetable.") {
            commands.send(RunCommand::Message { text: words.into() }).unwrap();
        }
    }));
    conduct(job, &lines).expect("the answer");
    *seen.hears.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(runs);
    let next = shown.lock().unwrap()[1].clone();
    let acted = seen.acted.lock().unwrap().iter().filter(|done| done.starts_with("click")).cloned().collect();
    (acted, next)
}

#[test]
fn a_message_that_asks_for_just_what_is_planned_does_not_call_it_off() {
    let (acted, next) = written_meanwhile("heard-same", "Try the timetable", &[("same_wish", 0.95)]);
    assert_eq!(acted, ["click at 5,5"]);
    assert!(next.contains("Try the timetable") && next.contains("s1a1 done"), "the message and what came of the click are both read next: {next}");
}

#[test]
fn any_other_message_calls_off_what_was_planned_before_it() {
    let (acted, next) = written_meanwhile("heard-other", "No, the other library", &[("same_wish", 0.3)]);
    assert!(acted.is_empty(), "{acted:?}");
    assert!(next.contains("No, the other library") && !next.contains("s1a1"), "{next}");
}
