//! The run's tools on a platform that answers from a script: what reads without a question, what writes, what is
//! refused before anyone is asked, and what the model reads of an answer.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::{
    AppCall, Connected, DataAsk, ServerTool, SiteAsk, ToolHost, Toolbox, has_connected,
    site::{CALL, READ, REQUESTS},
};
use crate::{ports::ToolPort, resource::ResourceKind, tools::Tool};

/// A platform that shows `page`, answers the page's requests with `answer`, and keeps what it was asked.
#[derive(Clone, Default)]
struct Platform {
    page: Option<String>,
    answer: Value,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Platform {
    fn showing(page: &str) -> Self {
        Self { page: Some(page.into()), ..Self::default() }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl ToolHost for Platform {
    fn page_address(&self) -> Option<String> {
        self.asked.lock().unwrap().push("page".into());
        self.page.clone()
    }
    fn site(&self, ask: SiteAsk) -> Result<Value, String> {
        self.asked.lock().unwrap().push(format!("{ask:?}"));
        Ok(self.answer.clone())
    }
    fn browser_data(&self, ask: DataAsk) -> Result<Value, String> {
        self.asked.lock().unwrap().push(format!("{ask:?}"));
        Ok(self.answer.clone())
    }
    fn app(&self, call: AppCall) -> Result<String, String> {
        self.asked.lock().unwrap().push(format!("{call:?}"));
        Ok("answered".into())
    }
}

/// All a run of the app is told at every step, with every tool of its own and every skill that is on: its rules, and what it can do.
#[test]
fn a_run_with_every_tool_and_skill_is_told_no_more_than_it_needs() {
    let (mut tools, mut catalog) = Toolbox::new(Some(Vec::new()), Box::new(Platform::default()));
    catalog.push(tools.with_clock());
    catalog.extend(tools.with_site());
    catalog.extend(tools.with_browser());
    catalog.push(crate::work::tool::tool(&crate::work::Nothing, true));
    catalog.push(crate::work::code::tool("Python 3"));
    catalog.push(crate::conduct::workers::tool(12));
    let mut task = crate::task::Task::new("Find the hours.").with_autonomy(crate::task::Autonomy::Auto);
    task.mode = crate::task::Mode::Hybrid;
    task.tabs = true;
    task.browser = crate::task::BrowserActions { read_pages: true, read_document: true, paste: true, files: true, chrome: true, session: true };
    task.skills = crate::skill::load_list(std::path::Path::new("no such list")).0;
    task.tools = catalog;
    let told = crate::prompt::system_prompt(&task, &Default::default(), &Default::default(), true);
    let (rules, rest) = told.split_once("# Skills").unwrap();
    let (skills, tools) = rest.split_once("Connected tools available").unwrap();
    let sizes = [rules, skills, tools].map(|part| part.chars().count());
    println!("rules {}, {} skills {}, {} tools and the task {}", sizes[0], task.skills.len(), sizes[1], task.tools.len(), sizes[2]);
    assert!(task.tools.len() == 12 && task.skills.len() > 30, "{} tools, {} skills", task.tools.len(), task.skills.len());
    assert!(sizes.iter().sum::<usize>() < 31_000, "{sizes:?}");
}

fn tool(id: &str) -> Tool {
    Tool { id: id.into(), title: id.into(), description: String::new(), kind: ResourceKind::App, reaches: Vec::new() }
}

/// A run with no connected profile has only the clock: a tool it was never given asks first, writes nothing on its own, and
/// is unavailable when called.
#[test]
fn a_tool_the_run_was_not_given_is_unavailable() {
    let (tools, catalog) = Toolbox::new(None, Box::new(Platform::default()));
    assert!(catalog.is_empty());
    let missing = tool("missing");
    assert!(!tools.approved_read(&missing));
    assert!(!tools.writes(&missing));
    assert!(tools.call(&missing, json!({})).is_err());
}

#[test]
fn the_clock_is_a_read_that_asks_no_question_and_takes_no_arguments() {
    let (mut tools, catalog) = Toolbox::new(None, Box::new(Platform::default()));
    assert!(catalog.is_empty(), "a profile with no connections has no tools of its own");
    let clock = tools.with_clock();
    assert_eq!(clock.id, "get-current-time");
    assert_eq!(clock.title, "Current time");
    assert_eq!(clock.kind, ResourceKind::App);
    assert!(clock.reaches.is_empty(), "it stands in for no site's pages");
    assert!(clock.description.starts_with("getCurrentTime"));
    assert!(tools.approved_read(&clock), "reading the clock needs no yes");
    // Whatever arguments come with the call, the answer is the same kind of answer.
    for arguments in [json!({}), json!({"timezone": "UTC"})] {
        let answer: Value = serde_json::from_str(&tools.call(&clock, arguments).unwrap()).unwrap();
        assert!(answer["iso8601"].as_str().is_some());
        assert!(answer["weekday"].as_str().is_some());
        assert!(answer["taskElapsedSeconds"].as_u64().is_some(), "the answer says how long the task has gone: {answer}");
    }
    assert!(!has_connected(&[]));
    assert!(!has_connected(std::slice::from_ref(&clock)));
    assert!(has_connected(&[clock, tool("calendar-1")]));
}

#[test]
fn the_site_tools_read_without_a_question_and_a_request_of_the_run_s_own_is_a_write_made_through_the_page() {
    let platform = Platform {
        answer: json!({"result": {"value": {"status": 201, "type": "text/plain", "text": "made"}}}),
        ..Platform::default()
    };
    let (mut tools, _) = Toolbox::new(None, Box::new(platform.clone()));
    let catalog = tools.with_site();
    let ids: Vec<&str> = catalog.iter().map(|tool| tool.id.as_str()).collect();
    assert_eq!(ids, [REQUESTS, READ, CALL]);
    assert!(tools.approved_read(&catalog[0]) && tools.approved_read(&catalog[1]) && !tools.approved_read(&catalog[2]));
    assert!(!tools.writes(&catalog[1]) && tools.writes(&catalog[2]));
    assert!(!has_connected(&catalog), "the site tools are no connected app");
    // The platform takes the request to the page in view, and the answer comes back to the model.
    let answer = tools.call(&catalog[2], json!({"url": "/api/items", "method": "POST", "body": "{}"})).unwrap();
    assert_eq!(answer, "HTTP 201 text/plain\n\nmade");
    let asked = platform.asked();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].starts_with("Call(") && asked[0].contains("POST"), "{asked:?}");
}

/// A run sent a site a request from a page of another site, waited two minutes for the person to allow it, and the page then refused
/// it: the address is judged against the page in view first, and such a call fails before anyone is asked.
#[test]
fn a_request_to_another_site_than_the_page_in_view_is_refused_before_anyone_is_asked() {
    let platform = Platform::showing("https://www.example.com/pricing?plan=1");
    let (mut tools, _) = Toolbox::new(None, Box::new(platform.clone()));
    let catalog = tools.with_site();
    let other = json!({"url": "https://app.example/api/x", "method": "POST"});
    assert_eq!(
        tools.refusal(&catalog[2], &other).as_deref(),
        Some(
            "The page in view is at https://www.example.com: a request goes only to the site of the page in view. Go to a page of the site first."
        )
    );
    let own = json!({"url": "https://www.example.com/api/y"});
    assert_eq!(tools.refusal(&catalog[1], &own), None, "the page's own site");
    // An address written from the site's root is the page's own; the list of the page's requests names no address. Neither asks
    // the platform for the page.
    assert_eq!(tools.refusal(&catalog[2], &json!({"url": "/api/items"})), None);
    assert_eq!(tools.refusal(&catalog[0], &json!({})), None);
    assert_eq!(platform.asked(), ["page", "page"]);
}

/// A tab that shows no web page (the start page) names no site to judge a request against: nothing is refused here, and the page
/// decides, as before. Before, its address was read as the site "null".
#[test]
fn a_tab_with_no_web_page_refuses_nothing_before_the_page_decides() {
    let (mut tools, _) = Toolbox::new(None, Box::new(Platform::showing("about:blank")));
    let catalog = tools.with_site();
    let other = json!({"url": "https://app.example/api/x", "method": "POST"});
    assert_eq!(tools.refusal(&catalog[2], &other), None);
}

/// The person's browser data is offered only where the platform keeps a profile, and read through it; the apps and servers
/// the person connected are offered by what they hold, and called through the platform.
#[test]
fn browser_data_and_connected_apps_are_offered_by_what_the_platform_keeps_and_called_through_it() {
    let (mut none, _) = Toolbox::new(None, Box::new(Platform::default()));
    assert!(none.with_browser().is_empty(), "a platform that keeps nothing has no browser data");
    let platform = Platform { answer: json!([{"title": "Notes", "url": "https://notes.example/"}]), ..Platform::default() };
    let connected = vec![
        Connected::Server {
            id: "s1".into(),
            title: "Files".into(),
            tools: vec![ServerTool {
                name: "list".into(),
                description: "Lists the files.".into(),
                input_schema: Some(json!({"type": "object"})),
                ..ServerTool::default()
            }],
            address: None,
        },
    ];
    let (mut tools, catalog) = Toolbox::new(Some(connected), Box::new(platform.clone()));
    let ids: Vec<&str> = catalog.iter().map(|tool| tool.id.as_str()).collect();
    assert_eq!(ids, ["mcp-s1-0"]);
    assert_eq!(catalog[0].title, "Files · list");
    assert_eq!(catalog[0].description, "Call list with an object of arguments. Lists the files. Input schema: {\"type\":\"object\"}");
    assert!(has_connected(&catalog));
    assert_eq!(tools.call(&catalog[0], json!({"path": "/"})).unwrap(), "answered");
    let browser = tools.with_browser();
    // The browser's history, bookmarks and a bookmark to add; the reminders and a reminder to add.
    assert_eq!(browser.len(), 5);
    assert!(!has_connected(&browser), "the browser's own data and reminders are no connected app");
    let (list, add) = (&browser[3], &browser[4]);
    assert_eq!((list.id.as_str(), add.id.as_str()), ("browser-reminders", "browser-reminder-add"));
    assert!(tools.approved_read(list) && !tools.writes(list));
    assert!(!tools.approved_read(add) && tools.writes(add), "adding a reminder is asked first");
    assert!(tools.call(&browser[0], json!({"words": "notes"})).unwrap().contains("notes.example"));
    assert_eq!(
        platform.asked(),
        [
            "Server { id: \"s1\", tool: \"list\", arguments: Object {\"path\": String(\"/\")} }",
            "History(\"notes\")"
        ]
    );
}

/// A catalog app's server is taken at its word: a tool it says only reads goes unasked, one that
/// changes something is asked about once a task, and an app that moves money is asked about each
/// call. A server added by its own address is asked about each call, whatever it says.
#[test]
fn a_catalog_apps_hints_count_and_a_server_added_by_address_is_asked_each_call() {
    let tool = |name: &str, read_only: Option<bool>| ServerTool { name: name.into(), read_only, ..ServerTool::default() };
    let server = |id: &str, address: &str| Connected::Server {
        id: id.into(),
        title: id.into(),
        tools: vec![tool("read", Some(true)), tool("write", Some(false)), tool("unsaid", None)],
        address: Some(address.into()),
    };
    let connected = vec![
        server("catalog", "https://mcp.linear.app/mcp"),
        server("money", "https://mcp.stripe.com"),
        server("own", "https://tools.example/mcp"),
    ];
    let (tools, catalog) = Toolbox::new(Some(connected), Box::new(Platform::default()));
    let by = |id: &str| catalog.iter().find(|tool| tool.id == id).unwrap();
    assert!(tools.approved_read(by("mcp-catalog-0")), "a catalog app's read");
    assert!(!tools.approved_read(by("mcp-catalog-1")) && tools.writes(by("mcp-catalog-1")), "its change: once a task");
    assert!(tools.writes(by("mcp-catalog-2")), "no word is no read");
    assert!(!tools.approved_read(by("mcp-money-0")) || !tools.writes(by("mcp-money-0")));
    assert!(!tools.writes(by("mcp-money-1")) && !tools.approved_read(by("mcp-money-1")), "money: each call");
    for index in 0..3 {
        let own = by(&format!("mcp-own-{index}"));
        assert!(!tools.approved_read(own) && !tools.writes(own), "a server added by address: each call");
    }
    let destructive = Connected::Server {
        id: "d".into(),
        title: "d".into(),
        tools: vec![ServerTool { name: "wipe".into(), read_only: Some(true), destructive: Some(true), ..ServerTool::default() }],
        address: Some("https://mcp.linear.app/mcp".into()),
    };
    let (tools, catalog) = Toolbox::new(Some(vec![destructive]), Box::new(Platform::default()));
    assert!(!tools.approved_read(&catalog[0]), "a tool that may destroy is never a read");
}
