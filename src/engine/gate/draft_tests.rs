use super::*;

use crate::profile::Profile;
use crate::run::Config;
use crate::task::Task;
use crate::testing::{Asked, Sequenced, look};

/// A paste that is a document is read against the request before it is written, once a run: one that speaks against a requirement is held,
/// nothing written and the model told why; the draft that follows goes out. A paste of a few words is not read.
#[test]
fn a_draft_that_speaks_against_the_request_is_held_once_before_it_is_written() {
    let draft = format!("# Record\n\n## Results\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n## Process\n{}", "A step of the work. ".repeat(20));
    let paste = serde_json::json!({"status": "working", "message": "Writing the record.", "actions": [{"kind": "paste", "text": draft}]}).to_string();
    let (model, seen) = Sequenced::new(&[&paste]);
    let (decider, questions) = Asked::of(&[("d1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let mut task = Task::new("write the record: the process first, then the results");
    task.requirements = vec!["the process first, then the results".to_string()];
    task.mode = crate::task::Mode::Dom;
    task.browser.paste = true;
    let id = agent.start(task, Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(first.message, DRAFT_PASS_MESSAGE);
    assert!(matches!(first.actions[0].kind, Kind::Wait { .. }), "{:?}", first.actions);
    let second = agent.step(&id, look(false, &[])).unwrap();
    assert!(matches!(second.actions[0].kind, Kind::Paste { .. }), "{:?}", second.actions);
    let told = seen.lock().unwrap()[1].clone();
    assert!(told.contains("Before it is written") && told.contains("\"the process first, then the results\""), "{told}");
    assert_eq!(questions.lock().unwrap().iter().filter(|q| q.starts_with("What does this draft do with this")).count(), 1);

    // A few words are pasted as they are, and not read.
    let short = r#"{"status":"working","message":"Typing.","actions":[{"kind":"paste","text":"Done at 10:05"}]}"#;
    let (model, _) = Sequenced::new(&[short]);
    let (decider, questions) = Asked::of(&[("d1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let mut task = Task::new("write the time");
    task.mode = crate::task::Mode::Dom;
    task.browser.paste = true;
    let id = agent.start(task, Profile::default());
    assert!(matches!(agent.step(&id, look(false, &[])).unwrap().actions[0].kind, Kind::Paste { .. }));
    assert!(questions.lock().unwrap().iter().all(|q| !q.starts_with("Does this draft")));
}

/// A task in the page's map, with scripts and pastes, for the draft gate.
fn writing_task() -> Task {
    let mut task = Task::new("write the record of the laptops: each model with its price and specifications");
    task.mode = crate::task::Mode::Dom;
    task.browser.paste = true;
    task.browser.session = true;
    task
}

/// A skill's write sends its document from a script (`eval`), not a paste: the text the script carries is the draft, read before it
/// is written as a paste's is. A script that only reads carries none, and is not read.
#[test]
fn a_script_that_writes_a_document_has_its_draft_read_and_one_that_reads_does_not() {
    let source = format!("const MD = `# Record\n{}`;\nreturn sessionFetch(\"https://notes.example/api/save\", {{method: \"POST\", body: MD}}).text;", "A model, its price. ".repeat(20));
    let write = serde_json::json!({"status": "working", "message": "Writing the record.", "actions": [{"kind": "eval", "origin": "https://notes.example", "source": source}]}).to_string();
    let (model, seen) = Sequenced::new(&[&write]);
    let (decider, _) = Asked::of(&[("d1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let id = agent.start(writing_task(), Profile::default());
    let first = agent.step(&id, look(false, &[])).unwrap();
    assert_eq!(first.message, DRAFT_PASS_MESSAGE);
    let second = agent.step(&id, look(false, &[])).unwrap();
    assert!(matches!(second.actions[0].kind, Kind::Eval { .. }), "{:?}", second.actions);
    assert!(seen.lock().unwrap()[1].contains("Before it is written, a checker read your draft: against what the request asks"));

    let read = r#"{"status":"working","message":"Reading.","actions":[{"kind":"eval","origin":"https://notes.example","source":"return sessionFetch(`https://notes.example/api/page`, {method: 'POST', body: {id: 1}}).text;"}]}"#;
    let (model, _) = Sequenced::new(&[read]);
    let (decider, questions) = Asked::of(&[("d1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let id = agent.start(writing_task(), Profile::default());
    assert!(matches!(agent.step(&id, look(false, &[])).unwrap().actions[0].kind, Kind::Eval { .. }));
    assert!(questions.lock().unwrap().iter().all(|q| !q.starts_with("Does this draft")));
}

/// A run read the store's pages out of sight, then wrote "not confirmed" of the specifications they held (2026-12-10). A draft that
/// leaves things as not known is sent back when the run read pages that may hold them; with none read, it is not asked.
#[test]
fn a_draft_that_leaves_things_unknown_is_sent_back_when_pages_were_read() {
    let draft = format!("| Model | Price | Specifications |\n| --- | --- | --- |\n| Air 13 | $1,299 | M5 (ほかの仕様は未確認) |\n{}", "A line of the record. ".repeat(15));
    let paste = serde_json::json!({"status": "working", "message": "Writing the record.", "actions": [{"kind": "paste", "text": draft}]}).to_string();
    let read_look = || {
        let mut obs = look(false, &[]);
        obs.pages_read = vec![crate::observe::ReadPage { url: "https://shop.example/air".into(), title: "Buy Air".into(), text: "Memory: 16GB, 24GB or 32GB".into(), ..Default::default() }];
        obs
    };
    let (model, seen) = Sequenced::new(&[&paste]);
    let (decider, questions) = Asked::of(&[("u1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let id = agent.start(writing_task(), Profile::default());
    assert_eq!(agent.step(&id, read_look()).unwrap().message, DRAFT_PASS_MESSAGE);
    agent.step(&id, look(false, &[])).unwrap();
    let told = seen.lock().unwrap()[1].clone();
    assert!(told.contains("it leaves a whole part as not known or not confirmed, while this run read pages out of sight that may hold it"), "{told}");
    assert!(!told.contains("does not meet these yet"), "no requirement was found unmet: {told}");
    assert_eq!(questions.lock().unwrap().iter().filter(|q| q.starts_with("How much of what this draft lists does it leave as unknown")).count(), 1);

    let (model, _) = Sequenced::new(&[&paste]);
    let (decider, questions) = Asked::of(&[("u1", 0.9)]);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(decider);
    let id = agent.start(writing_task(), Profile::default());
    assert!(matches!(agent.step(&id, look(false, &[])).unwrap().actions[0].kind, Kind::Paste { .. }), "with no page read, the draft goes out");
    assert!(questions.lock().unwrap().iter().all(|q| !q.contains("unknown, not confirmed")));
}

/// What a draft does with a requirement decides whether it is held: a part left out is mended in the draft, and so is a whole part
/// left unknown when pages were read; a requirement no draft holds ("find the page", "read the prompt") and a detail or two left
/// unknown let it go out. A run of 2026-12-10 was held for "find the AI review page", and wrote the record again for 34 s.
#[test]
fn only_what_the_draft_can_mend_holds_it() {
    let draft = format!("| Model | Price |\n| --- | --- |\n| Air 13 | $1,299 |\n{}", "A line of the record. ".repeat(20));
    let paste = serde_json::json!({"status": "working", "message": "Writing the record.", "actions": [{"kind": "paste", "text": draft}]}).to_string();
    let read_look = || {
        let mut obs = look(false, &[]);
        obs.pages_read = vec![crate::observe::ReadPage { url: "https://shop.example/air".into(), title: "Buy Air".into(), text: "Air 13: $1,299".into(), ..Default::default() }];
        obs
    };
    for (option, held) in [("missing", true), ("part", true), ("not_held", false), ("detail", false), ("meets", false)] {
        let (model, _) = Sequenced::new(&[&paste]);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(crate::testing::Chooses::of(option));
        let mut task = writing_task();
        task.requirements = vec!["find the AI review page".to_string(), "each model with its price".to_string()];
        let id = agent.start(task, Profile::default());
        let step = agent.step(&id, read_look()).unwrap();
        assert_eq!(step.message == DRAFT_PASS_MESSAGE, held, "{option}: {:?}", step.actions);
    }
}
