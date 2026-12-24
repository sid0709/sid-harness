//! Work on the chat's files, from the request that hands one over to the answer, and what the next request knows of it.

use std::sync::{Arc, Mutex, atomic::Ordering};

use serde_json::json;

use super::{Scripted, begin, conduct};
use crate::{
    mission::{RunCommand, Told},
    resource::ResourceStatus,
    work::{Handed, Origin, WorkFile, named},
};

/// A reply that asks for calls of the files tool.
fn calls(calls: &[serde_json::Value]) -> String {
    let tools: Vec<_> = calls.iter().map(|arguments| json!({"id": "files", "argumentsJson": arguments.to_string()})).collect();
    json!({"status": "working", "message": "Working on the files.", "actions": [], "tool": null, "tools": tools}).to_string()
}

#[test]
fn a_file_handed_over_is_read_and_another_made_with_no_page_opened() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let clients = Scripted::new("work", "{}", &asked);
    let (before, shown) = (clients.before.clone(), clients.shown.clone());
    let (job, lines, seen, _commands, runs) = begin("work", "Make a list of the names in it", clients);
    let given = runs.with_extension("given");
    std::fs::create_dir_all(&given).unwrap();
    std::fs::write(given.join("guests.csv"), "name,table\nAda,1\nBob,2\n").unwrap();
    let chat = job.chat.clone();
    chat.attach(&given.join("guests.csv"), &given.join("files")).unwrap();
    before.lock().unwrap().extend([
        calls(&[json!({"do": "read", "file": "guests.csv"}), json!({"do": "write", "file": "names.md", "text": "- Ada\n- Bob\n", "note": "The guests"})]),
        // The same call again after a file was written may answer otherwise: it is not told that it answers as before.
        calls(&[json!({"do": "list"})]),
        calls(&[json!({"do": "write", "file": "names.md", "text": "- Cleo\n", "add": true})]),
        calls(&[json!({"do": "list"})]),
    ]);
    let answer = conduct(job, &lines).expect("the answer");
    assert!(!answer.is_empty());
    assert!(seen.opened.lock().unwrap().is_empty(), "no page is opened for work on files");

    let shown = shown.lock().unwrap();
    assert!(shown[0].contains("- guests.csv — CSV table, 23 bytes, given by the person\n"), "{}", shown[0]);
    assert!(shown[1].contains("Connected tool \"Files\" returned data.") && shown[1].contains("name,table\nAda,1\nBob,2"), "{}", shown[1]);
    assert!(shown[1].contains("- names.md — Markdown text, 12 bytes, made in this chat: The guests\n"), "{}", shown[1]);
    assert!(!shown[4].contains("You asked \"Files\" with these same arguments"), "{}", shown[4]);
    let files = chat.workspace().unwrap();
    assert_eq!(seen.files.lock().unwrap().as_deref(), Some(files.folder()), "the browser hands a page these, and keeps there what it downloads");
    assert_eq!(std::fs::read_to_string(files.path("names.md").unwrap()).unwrap(), "- Ada\n- Bob\n- Cleo\n");
    assert_eq!(files.files().iter().map(|file| file.origin).collect::<Vec<_>>(), [Origin::Given, Origin::Made]);
    // Nobody is asked about a call, and the person sees that the tool was used.
    let told = seen.told.lock().unwrap();
    assert!(!told.iter().any(|said| matches!(said, Told::Question(_))), "{told:#?}");
    assert!(told.iter().any(|said| matches!(said, Told::Resources(events) if events.iter().any(|event| event.title == "Files" && event.status == ResourceStatus::Succeeded))), "{told:#?}");
    assert!(told.iter().any(|said| matches!(said, Told::File(made) if made.name == "names.md" && made.note == "The guests")), "they get the file, with what it is: {told:#?}");
    let ended = chat.snapshot().into_iter().find_map(|line| match line.item {
        crate::thread::Item::Agent { by, .. } => Some(by),
        _ => None,
    });
    assert_eq!(ended.as_deref(), Some("work"));

    let thread = chat.render();
    assert!(thread.full.contains("Person: Make a list of the names in it [handed over: guests.csv]"), "{}", thread.full);
    assert!(chat.take_attached().is_empty());
    let _ = std::fs::remove_dir_all(runs);
    let _ = std::fs::remove_dir_all(given);
}

/// An action beside two calls: the page is looked at before it, after it, and once both calls have answered, and the model is asked
/// at the first of these looks and the last.
#[test]
fn calls_beside_an_action_follow_it_with_no_look_between_them() {
    let clients = Scripted::new("act", "{}", &Arc::default());
    let (before, shown) = (clients.before.clone(), clients.shown.clone());
    let (job, lines, seen, _commands, runs) = begin("beside", "Note the opening hours of the town library", clients);
    let files = runs.with_extension("files");
    job.chat.keep_files_in(&files);
    let chat = job.chat.clone();
    let write = |name: &str| json!({"id": "files", "argumentsJson": json!({"do": "write", "file": name, "text": "Nine"}).to_string()});
    before.lock().unwrap().push_back(json!({"status": "working", "message": "Noting them.", "actions": [{"kind": "wait", "ms": 100}], "tool": null, "tools": [write("one.md"), write("two.md")]}).to_string());
    conduct(job, &lines).expect("the answer");
    let shown = shown.lock().unwrap();
    assert!(shown[1].contains("- s1a1 done") && shown[1].contains("Written: one.md") && shown[1].contains("Written: two.md"), "{}", shown[1]);
    // What the calls brought is progress, though the page stayed as it was.
    assert!(!shown[1].contains("the screen looks the same"), "{}", shown[1]);
    assert_eq!(chat.workspace().unwrap().files().len(), 2);
    // Two more: one after the answer was asked for with its source, and the one a run ends with.
    assert_eq!(seen.looks.load(Ordering::Relaxed), 5);
    let _ = std::fs::remove_dir_all(runs);
    let _ = std::fs::remove_dir_all(files);
}

/// What is said in a chat that has files may be about them: it is answered with the tool that reads them at hand.
#[test]
fn talk_in_a_chat_with_files_has_the_tool_that_reads_them() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let clients = Scripted::new("talk", "In words alone.", &asked);
    let shown = clients.shown.clone();
    let (job, lines, _seen, _commands, runs) = begin("talk-files", "Is it any good?", clients);
    let files = runs.with_extension("files");
    job.chat.keep_files_in(&files);
    job.chat.workspace().unwrap().write("draft.txt", b"A draft", Origin::Made, "").unwrap();
    conduct(job, &lines).expect("the answer");
    assert!(shown.lock().unwrap()[0].contains("- draft.txt — text, 7 bytes"));
    let _ = std::fs::remove_dir_all(runs);
    let _ = std::fs::remove_dir_all(files);
}

/// Files the chat takes in as the person hands them over, under these names.
fn taken(chat: &crate::chat::Chat, names: &[&str]) -> Vec<WorkFile> {
    let what: Vec<Handed> = names.iter().map(|name| Handed::Bytes { name: (*name).into(), bytes: "9:10,Pier 2\n".as_bytes().into() }).collect();
    let taken = chat.workspace().unwrap().take(&what).unwrap();
    taken.into_iter().map(|one| one.file).collect()
}

#[test]
fn files_handed_over_with_no_words_are_a_request_told_by_them_alone() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let clients = Scripted::new("work", "{}", &asked);
    let instructions = clients.instructions.clone();
    let (mut job, lines, _seen, _commands, runs) = begin("files-alone", "", clients);
    let files = runs.with_extension("files");
    job.chat.keep_files_in(&files);
    let given = taken(&job.chat, &["ferries.csv", "map.txt"]);
    job.chat.hand_over(&given);
    job.goal = named(&given);
    let chat = job.chat.clone();
    conduct(job, &lines).expect("the answer");
    let instructions = instructions.lock().unwrap();
    let told = "[Handed over with this request: ferries.csv (CSV table), map.txt (text)]";
    assert!(instructions[0].contains(told) && !instructions[0].contains("ferries.csv, map.txt"), "the names are told once: {}", instructions[0]);
    let thread = chat.render().full;
    assert!(thread.contains("Person: [handed over: ferries.csv, map.txt]"), "{thread}");
    // The run's folder is known by what was asked, as every other is.
    let folder = std::fs::read_dir(&runs).unwrap().flatten().next().unwrap().path();
    assert_eq!(std::fs::read_to_string(folder.join("task.md")).unwrap(), "ferries.csv, map.txt");
    let _ = std::fs::remove_dir_all(runs);
    let _ = std::fs::remove_dir_all(files);
}

#[test]
fn a_file_handed_over_while_the_run_works_is_told_with_the_words_and_is_among_its_files_at_once() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let clients = Scripted::new("work", "{}", &asked);
    let (before, shown) = (clients.before.clone(), clients.shown.clone());
    let (job, lines, seen, commands, runs) = begin("files-during", "Plan the day", clients);
    let files = runs.with_extension("files");
    job.chat.keep_files_in(&files);
    let chat = job.chat.clone();
    let write = |name: &str| calls(&[json!({"do": "write", "file": name, "text": "Morning\n"})]);
    before.lock().unwrap().extend([write("one.md"), write("two.md"), calls(&[json!({"do": "list"})])]);
    // The person says something when the first file the run made is shown to them, and hands over another alone at the second.
    let person = chat.clone();
    *seen.hears.lock().unwrap() = Some(Box::new(move |told| {
        let Told::File(made) = told else { return };
        let (given, words) = if made.name == "one.md" {
            (taken(&person, &["ferries.csv"]), "Use these times".to_owned())
        } else {
            let given = taken(&person, &["pier.txt"]);
            let words = named(&given);
            (given, words)
        };
        person.hand_over(&given);
        commands.send(RunCommand::Message { text: words }).unwrap();
    }));
    conduct(job, &lines).expect("the answer");
    let shown = shown.lock().unwrap();
    assert!(shown[1].contains("- ferries.csv — CSV table, 12 bytes, given by the person\n"), "{}", shown[1]);
    // The words said when a call's file came are read at the look right after that call.
    assert!(shown[1].contains("Use these times\n\n[Handed over with this request: ferries.csv (CSV table)]"), "{}", shown[1]);
    assert!(shown[2].contains("[Handed over with this request: pier.txt (text)]") && !shown[2].contains("pier.txt\n\n["), "{}", shown[2]);
    let thread = chat.render().full;
    assert!(thread.contains("Person (while you worked): Use these times [handed over: ferries.csv]"), "{thread}");
    assert!(thread.contains("Person (while you worked): [handed over: pier.txt]"), "{thread}");
    assert!(chat.handed_over().is_empty());
    *seen.hears.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(runs);
    let _ = std::fs::remove_dir_all(files);
}

#[test]
fn a_file_handed_over_with_an_answer_is_told_with_it() {
    let clients = Scripted::new("work", "{}", &Arc::default());
    let (before, shown) = (clients.before.clone(), clients.shown.clone());
    let (job, lines, seen, commands, runs) = begin("files-answer", "Order the shoes", clients);
    let files = runs.with_extension("files");
    job.chat.keep_files_in(&files);
    let chat = job.chat.clone();
    before.lock().unwrap().push_back(r#"{"status":"need_person","message":"The sizes are missing.","question":{"text":"Which sizes?","about":"Shoe sizes","options":null,"private":false},"stop":{"reason":"missing_detail","problem":"The sizes are missing.","action":"Give them in the chat."},"actions":[]}"#.into());
    let person = chat.clone();
    *seen.hears.lock().unwrap() = Some(Box::new(move |told| {
        if let Told::Question(asked) = told {
            person.hand_over(&taken(&person, &["sizes.txt"]));
            commands.send(RunCommand::Answer { id: asked.id.clone(), text: "They are in the file".into(), allow: None }).unwrap();
        }
    }));
    conduct(job, &lines).expect("the answer");
    let shown = shown.lock().unwrap();
    assert!(shown[1].contains("They are in the file\\n\\n[Handed over with this request: sizes.txt (text)]") || shown[1].contains("They are in the file\n\n[Handed over with this request: sizes.txt (text)]"), "{}", shown[1]);
    let thread = chat.render().full;
    assert!(thread.contains("They are in the file [handed over: sizes.txt]") && chat.handed_over().is_empty(), "{thread}");
    *seen.hears.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(runs);
    let _ = std::fs::remove_dir_all(files);
}

#[test]
fn a_file_made_right_before_the_person_stops_the_run_is_theirs_all_the_same() {
    let clients = Scripted::new("work", "{}", &Arc::default());
    clients.before.lock().unwrap().push_back(calls(&[json!({"do": "write", "file": "names.md", "text": "- Ada\n"})]));
    let (job, lines, seen, _commands, runs) = begin("files-stopped", "Write the names down", clients);
    let stopped = seen.stopped.clone();
    *seen.hears.lock().unwrap() = Some(Box::new(move |told| {
        if let Told::Resources(events) = told {
            stopped.fetch_or(events.iter().any(|event| event.status == ResourceStatus::Succeeded), Ordering::Release);
        }
    }));
    assert_eq!(conduct(job, &lines), Err("Stopped.".to_owned()));
    let told = seen.told.lock().unwrap();
    assert!(told.iter().any(|said| matches!(said, Told::File(made) if made.name == "names.md")), "{told:#?}");
    *seen.hears.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(runs);
}
