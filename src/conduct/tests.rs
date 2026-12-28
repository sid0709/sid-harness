use std::fs;

use crate::resource::ResourceKind;
use crate::route::Routing;

use super::{history::{history_budget, history_read_back}, steps::in_view, *};

#[test]
fn the_browser_is_told_the_conversation_only_when_the_message_belongs_to_it() {
    let routed = |refers_back: Option<f64>| Routing {
        route: Route::Act,
        weights: Default::default(),
        usage: Default::default(),
        latency: Default::default(),
        attempts: 1,
        refers_back,
        apps_offered: false,
        followed: false,
        deep: None,
        services: Vec::new(),
    };
    assert_eq!(
        conversation_for_browser(Some(&routed(Some(0.9))), "record"),
        "record"
    );
    assert_eq!(
        conversation_for_browser(Some(&routed(Some(0.1))), "record"),
        ""
    );
    assert_eq!(
        conversation_for_browser(Some(&routed(None)), "record"),
        "record"
    );
    assert_eq!(conversation_for_browser(None, "record"), "record");
    assert_eq!(history_budget("openai/gpt-6-luna"), 20_000);
    assert_eq!(history_budget("anthropic/claude-opus-5-5"), 30_000);
    assert_eq!(history_budget("google/gemini-3-pro"), 70_000);
    // Longer where the provider reads it back from its cache, and never half of what the model takes in.
    assert_eq!(history_read_back("openai/gpt-6-luna"), 57_600);
    assert_eq!(history_read_back("anthropic/claude-opus-5-5"), 90_000);
    assert_eq!(history_read_back("google/gemini-3-pro"), 100_000);
}

#[test]
fn the_search_is_asked_in_the_persons_words_and_never_by_the_names_of_their_files() {
    let folder = tempfile::tempdir().unwrap();
    let files = crate::work::Workspace::open(folder.path());
    let letter = files.write("Letter to River Lane.txt", b"Dear", crate::work::Origin::Given, "").unwrap();
    let routed = |route| Routing {
        route,
        weights: Default::default(),
        usage: Default::default(),
        latency: Default::default(),
        attempts: 1,
        refers_back: None,
        apps_offered: false,
        followed: false,
        deep: None,
        services: Vec::new(),
    };
    let (fact, act) = (routed(Route::Fact), routed(Route::Act));
    let given = std::slice::from_ref(&letter);
    assert_eq!(search::words(&fact, "When does it open?", &[]), Some("When does it open?"));
    assert_eq!(search::words(&fact, "When does it open?", given), Some("When does it open?"));
    assert_eq!(search::words(&act, "When does it open?", &[]), None);
    assert_eq!(search::words(&fact, &letter.name, given), None);
}

#[test]
fn the_router_is_offered_what_the_connected_apps_can_do() {
    let tool = |id: &str, kind, title: &str| Tool {
        id: id.into(),
        title: title.into(),
        description: "Does things".into(),
        kind,
        reaches: Vec::new(),
    };
    let lines = offer(&[
        tool("get-current-time", ResourceKind::App, "Current time"),
        tool("mcp-1-0", ResourceKind::Mcp, "Notes · search"),
    ]);
    assert_eq!(lines, [format!("Notes (search) {}", route::ASKS_FIRST)]);
    assert!(offer(&[]).is_empty());
}

#[test]
fn each_run_gets_a_folder_of_its_own_with_the_task() {
    let temp = tempfile::tempdir().unwrap();
    let (folder, name) = run_folder(temp.path(), "Find the hours").unwrap();
    assert_eq!(
        fs::read_to_string(folder.join("task.md")).unwrap(),
        "Find the hours"
    );
    assert_eq!(name.len(), "20261204-101500-abcd".len(), "{name}");
}

/// A tool of a service that writes where the request is about.
struct Writes;

impl crate::tools::ToolPort for Writes {
    fn writes(&self, _: &Tool) -> bool {
        true
    }

    fn call(&self, _: &Tool, _: serde_json::Value) -> Result<String, String> {
        Ok(String::new())
    }
}

struct Quiet;

impl crate::ports::Model for Quiet {
    fn complete(
        &self,
        _: crate::ports::ModelRequest,
    ) -> Result<crate::ports::ModelResponse, crate::ports::Error> {
        Ok(crate::ports::ModelResponse {
            content: r#"{"status":"working","message":"Reading.","actions":[]}"#.to_string(),
            ..Default::default()
        })
    }

    fn name(&self) -> &str {
        "quiet"
    }
}

/// A run held 15 minutes at its first write waited for a person who was at another task, and the request is read in 15 to 35 seconds, too
/// long to wait for before beginning: the run begins, and the request is told to it when it is read, with the question for what it writes
/// asked then and only once.
#[test]
fn a_request_read_while_the_run_went_on_is_told_to_it_and_the_question_for_its_writes_is_asked_once()
 {
    let (sent, got) = mpsc::channel();
    let mut journey = Journey::default();
    journey.sheet = Some(got);
    let mut task = Task::new("Do the task and write it up in my docs");
    task.tools = vec![Tool {
        id: "docs-insert".into(),
        title: "Docs · add to a page".into(),
        description: String::new(),
        kind: ResourceKind::App,
        reaches: vec!["docs.example".into()],
    }];
    let agent = crate::run::Agent::new(Default::default(), Box::new(Quiet));
    let id = agent.start(task, Default::default());
    // Not read yet: nothing is told, and it is looked for again at the next look.
    assert!(journey.apply_sheet(&agent, &id, &Writes).is_none());
    assert!(journey.sheet.is_some());
    sent.send(Ok(crate::intake::Sheet {
        start_url: Some("https://docs.example/".into()),
        requirements: vec!["The closing line is at the top of the record page".into()],
        writes: true,
        ..Default::default()
    }))
    .unwrap();
    let offer = journey
        .apply_sheet(&agent, &id, &Writes)
        .expect("the request writes with a tool that reaches the site");
    assert_eq!(offer.grants, vec!["docs-insert"]);
    assert!(journey.sheet.is_none());
    assert!(journey.apply_sheet(&agent, &id, &Writes).is_none());

    // A request that only reads asks nothing, and one that could not be read leaves the run as it was.
    for read in [
        Ok(crate::intake::Sheet::default()),
        Err("the request could not be understood".to_string()),
    ] {
        let (sent, got) = mpsc::channel();
        let mut journey = Journey::default();
        journey.sheet = Some(got);
        let mut task = Task::new("Read my plan in my docs");
        task.tools = vec![Tool {
            id: "docs-insert".into(),
            title: "Docs · add to a page".into(),
            description: String::new(),
            kind: ResourceKind::App,
            reaches: vec!["docs.example".into()],
        }];
        let id = agent.start(task, Default::default());
        sent.send(read).unwrap();
        assert!(journey.apply_sheet(&agent, &id, &Writes).is_none());
        assert!(journey.sheet.is_none());
    }
    // A reading that stopped is not waited for again.
    let (sent, got) = mpsc::channel::<Result<crate::intake::Sheet, String>>();
    let mut journey = Journey::default();
    journey.sheet = Some(got);
    drop(sent);
    assert!(journey.apply_sheet(&agent, &id, &Writes).is_none());
    assert!(journey.sheet.is_none());
}

/// The page the person has open as they ask is the one the platform shows them, and only a web page
/// counts.
#[test]
fn the_page_in_view_is_the_platforms_and_only_a_web_page_counts() {
    struct Shows(&'static str);
    impl RunHost for Shows {
        fn page_in_view(&self) -> Option<(String, String)> {
            Some((self.0.to_owned(), "Notes | Example".to_owned()))
        }
        fn browser(&self, _tabs: bool, _read_only: bool) -> Box<dyn RunBrowser> {
            unreachable!("no browser is asked for")
        }
        fn on_sites(&self, _sites: &[String], _address: &str) -> bool {
            unreachable!("no scheduled run")
        }
    }
    assert_eq!(
        in_view(&Shows("https://app.example/p/Notes-12ab?view=1")),
        Some((
            "https://app.example/p/Notes-12ab?view=1".to_owned(),
            "Notes | Example".to_owned()
        ))
    );
    assert_eq!(in_view(&Shows("about:blank")), None);
    assert_eq!(in_view(&Shows("chrome://newtab/")), None);
}
