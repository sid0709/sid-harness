//! Work on the chat's files, from the request that hands one over to the answer, and what the next request knows of it.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::{Scripted, begin, conduct};
use crate::{mission::Told, resource::ResourceStatus, work::Origin};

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
    assert_eq!(std::fs::read_to_string(files.path("names.md").unwrap()).unwrap(), "- Ada\n- Bob\n- Cleo\n");
    assert_eq!(files.files().iter().map(|file| file.origin).collect::<Vec<_>>(), [Origin::Given, Origin::Made]);
    // Nobody is asked about a call, and the person sees that the tool was used.
    let told = seen.told.lock().unwrap();
    assert!(!told.iter().any(|said| matches!(said, Told::Question(_))), "{told:#?}");
    assert!(told.iter().any(|said| matches!(said, Told::Resources(events) if events.iter().any(|event| event.title == "Files" && event.status == ResourceStatus::Succeeded))), "{told:#?}");

    let thread = chat.render();
    assert!(thread.full.contains("Person: Make a list of the names in it [handed over: guests.csv]"), "{}", thread.full);
    assert!(chat.take_attached().is_empty());
    let _ = std::fs::remove_dir_all(runs);
    let _ = std::fs::remove_dir_all(given);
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
