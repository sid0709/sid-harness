use super::*;
use crate::ports::ModelResponse;

#[test]
fn a_request_with_no_conversation_is_read_with_the_prompt_it_always_had() {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("request", "Find the opening hours of the town library".to_string());
    values.insert("profile", "Name: B.".to_string());
    values.insert("site_notes", notes_text(&["library.example:".to_string(), "  The hours are on /visit/hours.html.".to_string()]));
    let alone = render(INTAKE_TEMPLATE, &values);
    // After a change that is meant: SID_WRITE_PROMPTS=1 cargo test a_request_with_no_conversation
    if std::env::var_os("SID_WRITE_PROMPTS").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/start/fixtures/prompt-intake.txt"), &alone).unwrap();
    }
    assert!(alone == include_str!("../fixtures/prompt-intake.txt"));
    // With a conversation, it is told before the request.
    values.insert("conversation", "Person: read my mail".to_string());
    let told = render(INTAKE_TEMPLATE, &values);
    assert!(told.find("# The conversation so far").unwrap() < told.find("# The request").unwrap() && told.contains("Person: read my mail"));
}

#[test]
fn a_request_that_goes_on_with_a_page_is_told_that_the_page_is_open_and_that_no_address_opens_it_again() {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("request", "Please click submit button.".to_string());
    let alone = render(INTAKE_TEMPLATE, &values);
    assert!(!alone.contains("still open") && !alone.contains("clears what was typed"), "a request with no conversation is told nothing of it");
    values.insert("conversation", "Person said: \"https://jobs.test/apply Apply with this link\" -> handled by the act route".to_string());
    let told = render(INTAKE_TEMPLATE, &values);
    let rule = told.find("that page is still open in the browser: \"start_url\" is null").expect("the rule");
    // It is part of what is said of the conversation: after the record, before the request.
    assert!(told.find("jobs.test/apply").unwrap() < rule && rule < told.find("# The request").unwrap());
    assert!(told.contains("clears what was typed on it") && told.contains("Give an address only when the request itself names another site or page."));
}

#[test]
fn an_answer_to_what_the_agent_asked_is_told_to_belong_to_the_task_that_was_being_done() {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("request", "Yes, click Create Account".to_string());
    let alone = render(INTAKE_TEMPLATE, &values);
    assert!(!alone.contains("waiting for the person's answer"), "a request with no conversation is told nothing of it");
    values.insert("conversation", "- Person said: \"apply with this link\" -> handled by the act route\nThe agent stopped there, waiting for the person's answer to: \"May I create an account?\".".to_string());
    let told = render(INTAKE_TEMPLATE, &values);
    let rule = told.find("the task is still the one that was being done").expect("the rule");
    assert!(told.find("waiting for the person's answer to: \"May I create an account?\"").unwrap() < rule && rule < told.find("# The request").unwrap());
    assert!(told.contains("Never make the answer itself the whole task"));
    assert!(told.contains("write \"keep\" in \"allow\"") && !alone.contains("\"keep\""), "only a request with a conversation is told of keeping what was allowed");
}

#[test]
fn in_auto_mode_the_sheet_is_told_the_agent_answers_every_question_itself() {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("request", "Apply for the job".to_string());
    let ask = render(INTAKE_TEMPLATE, &values);
    assert!(!ask.contains("In auto mode") && !ask.contains("The person works in auto mode"), "{ask}");
    values.insert("auto", "1".to_string());
    let auto = render(INTAKE_TEMPLATE, &values);
    assert!(auto.contains("The person works in auto mode and has handed over every decision"), "{auto}");
    assert!(auto.contains("In auto mode the agent answers every question itself") && auto.contains("most favorable to what the person is trying to do"), "{auto}");
    assert!(!auto.contains("{{"), "{auto}");
}

#[test]
fn what_the_person_allowed_before_is_kept_when_the_answer_says_nothing_new() {
    let model = Fixed(r#"{"start_url":null,"done_when":"draw a flowchart","approach":[],"watch_out":[],"allow":{"send":"keep","pay":"keep","post":"ask","delete":"never","create_account":"keep"},"relentless":false,"show_screen":false,"summary":"draw a flowchart"}"#);
    let in_force: BTreeMap<Irreversible, Allowance> = [(Irreversible::Send, Allowance::Auto), (Irreversible::CreateAccount, Allowance::Auto)].into();
    let sheet = understand(&model, "draw a flowchart", &Profile::new(""), &[], "- Person said: \"draw it and send it\"", &in_force).unwrap();
    assert_eq!(sheet.allowances.get(&Irreversible::Send), Some(&Allowance::Auto));
    assert_eq!(sheet.allowances.get(&Irreversible::CreateAccount), Some(&Allowance::Auto));
    // Nothing was in force for pay: asking first. What the request says itself is as it says.
    assert_eq!(sheet.allowances.get(&Irreversible::Pay), Some(&Allowance::Ask));
    assert_eq!(sheet.allowances.get(&Irreversible::Post), Some(&Allowance::Ask));
    assert_eq!(sheet.allowances.get(&Irreversible::Delete), Some(&Allowance::Never));
    // The word is offered only to a request that has a conversation behind it.
    assert!(schema(true, &[]).to_string().contains("keep") && !schema(false, &[]).to_string().contains("keep"));
    let told = schema(false, &["gmail"]);
    assert_eq!(told["properties"]["skills"]["items"]["enum"], json!(["gmail"]));
    assert!(told["required"].to_string().contains("skills") && !schema(false, &[]).to_string().contains("skills"));
}

#[test]
fn the_permissions_of_a_task_are_carried_to_a_follow_up_as_the_thread_keeps_them() {
    let mut task = Task::new("apply").allow(Irreversible::Send, Allowance::Auto).allow(Irreversible::CreateAccount, Allowance::Auto).allow(Irreversible::Pay, Allowance::Never);
    task.done_when = "the application is submitted".to_string();
    let carried = carried(&task, " Apply for the job ");
    assert_eq!((carried.summary.as_str(), carried.done_when.as_str()), ("Apply for the job", "the application is submitted"));
    assert_eq!(carried.allow.get("create_account").map(String::as_str), Some("auto"));
    assert_eq!(in_force(&carried), task.allowances);
}

struct Fixed(&'static str);

impl Model for Fixed {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        assert!(request.messages[0].text.contains("draw a flowchart"));
        assert_eq!(request.schema_name, "task_sheet");
        Ok(ModelResponse { content: self.0.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "fixed"
    }
}

#[test]
fn a_request_becomes_a_sheet_that_fills_what_the_task_lacks() {
    let model = Fixed(r#"{"start_url":"https://excalidraw.com","done_when":"the canvas shows a flowchart","requirements":["a flowchart"," ","of a login flow","drawn in excalidraw"],"approach":["If a shape tool is in view, pick the rectangle first.","  ","Join the boxes with the arrow tool."],"watch_out":["A library panel may cover the canvas; close it."],"allow":{"send":"ask","pay":"never","post":"auto","delete":"ask","create_account":"ask"},"relentless":true,"show_screen":true,"summary":"Draw a flowchart in Excalidraw"}"#);
    let sheet = understand(&model, "draw a flowchart of a login flow in excalidraw", &Profile::new(""), &[], "", &BTreeMap::new()).unwrap();
    assert_eq!(sheet.start_url.as_deref(), Some("https://excalidraw.com"));
    assert_eq!(sheet.allowances.get(&Irreversible::Post), Some(&Allowance::Auto));
    assert!(sheet.relentless);
    assert!(sheet.show_screen);

    let mut task = Task::new("draw a flowchart of a login flow in excalidraw").allow(Irreversible::Post, Allowance::Never);
    assert!(needed(&task));
    apply(&sheet, &mut task);
    assert_eq!(task.start_url.as_deref(), Some("https://excalidraw.com"));
    assert_eq!(task.done_when, "the canvas shows a flowchart");
    // The requirements keep the request's own words, in order, without the blank one.
    assert_eq!(task.requirements, vec!["a flowchart", "of a login flow", "drawn in excalidraw"]);
    assert_eq!(task.requirements_or_goal(), task.requirements);
    assert_eq!(Task::new(" draw it ").requirements_or_goal(), vec!["draw it"], "with none written, the request is the one requirement");
    // The approach keeps its lines in order, without the blank one.
    assert_eq!(task.approach, vec!["If a shape tool is in view, pick the rectangle first.", "Join the boxes with the arrow tool."]);
    assert_eq!(task.watch_out, vec!["A library panel may cover the canvas; close it."]);
    // What the task was given stays.
    assert_eq!(task.allowance(Irreversible::Post), Allowance::Never);
    assert_eq!(task.allowance(Irreversible::Pay), Allowance::Never);
    assert_eq!(task.persistence.stop_for, Persistence::relentless().stop_for);
    assert!(task.show_screen);
    assert!(!needed(&task));
}

#[test]
fn the_stages_are_kept_only_as_a_run_can_take_them() {
    let stage = |title: &str, by: &str| RawMilestone { title: title.into(), done_when: format!("{title} shown"), by: by.into() };
    // A stage of the apps before one of the browser is left out; the one after them stays.
    let kept = milestones(vec![stage("Code from the mail", "apps"), stage("Find the flight", "browser"), stage("Book it", "browser"), stage("Receipt", "apps")]);
    assert_eq!(kept.iter().map(|m| (m.title.as_str(), m.by)).collect::<Vec<_>>(), vec![("Find the flight", By::Browser), ("Book it", By::Browser), ("Receipt", By::Apps)]);
    // One stage is the task itself; stages of the apps alone are none of the browser's; an empty one is dropped.
    assert!(milestones(vec![stage("Book it", "browser")]).is_empty());
    assert!(milestones(vec![stage("Receipt", "apps"), stage("Reply", "apps")]).is_empty());
    assert!(milestones(vec![stage("Book it", "browser"), stage(" ", "browser")]).is_empty());
    assert_eq!(milestones((0..8).map(|n| stage(&format!("Stage {n}"), "browser")).collect()).len(), MAX_MILESTONES);

    let model = Fixed(
        r#"{"start_url":null,"done_when":"a flowchart is drawn","approach":[],"watch_out":[],"allow":{},"relentless":false,"show_screen":false,"milestones":[{"title":"Open a canvas","done_when":"a canvas is open","by":"browser"},{"title":"Draw","done_when":"a flowchart is drawn","by":"browser"}],"summary":"draw a flowchart"}"#,
    );
    let sheet = understand(&model, "draw a flowchart", &Profile::new(""), &[], "", &BTreeMap::new()).unwrap();
    let mut task = Task::new("draw a flowchart");
    apply(&sheet, &mut task);
    assert_eq!(task.milestones.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(), vec!["Open a canvas", "Draw"]);
}

/// Answers with what cannot be read, then with a sheet.
struct Twice(std::sync::atomic::AtomicU32);

impl Model for Twice {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        if self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            return Ok(ModelResponse { content: r#"{"start_url": "#.to_string(), ..Default::default() });
        }
        assert_eq!(request.messages.len(), 3);
        assert!(request.messages[1].role == Role::Assistant && request.messages[2].text.contains("could not be read as the sheet"));
        Ok(ModelResponse { content: r#"{"done_when":"a flowchart is drawn","summary":"draw a flowchart"}"#.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "twice"
    }
}

#[test]
fn a_sheet_that_cannot_be_read_is_asked_for_once_more() {
    let model = Twice(std::sync::atomic::AtomicU32::new(0));
    let sheet = understand(&model, "draw a flowchart", &Profile::new(""), &[], "", &BTreeMap::new()).unwrap();
    assert_eq!(sheet.done_when, "a flowchart is drawn");
    assert_eq!(model.0.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn the_notes_are_listed_under_their_sites() {
    assert_eq!(notes_text(&["The table is at /prices.html".into(), "Prices differ by size".into()]), "- The table is at /prices.html\n- Prices differ by size");
    assert_eq!(
        notes_text(&["shop.example:".into(), "  The table is at /prices.html".into(), "library.example:".into(), "  The hours are at /visit".into()]),
        "shop.example:\n- The table is at /prices.html\nlibrary.example:\n- The hours are at /visit"
    );
    // A note that only ends with a colon is a note, not a site.
    assert_eq!(notes_text(&["Sort by the column headed Price:".into()]), "- Sort by the column headed Price:");
}

#[test]
fn an_address_that_is_not_one_is_dropped() {
    let model = Fixed(r#"{"start_url":"excalidraw","done_when":"","allow":{},"relentless":false,"summary":""}"#);
    let sheet = understand(&model, "draw a flowchart", &Profile::new(""), &[], "", &BTreeMap::new()).unwrap();
    assert_eq!(sheet.start_url, None);
    let bad = Fixed("not json");
    assert!(understand(&bad, "draw a flowchart", &Profile::new(""), &[], "", &BTreeMap::new()).is_err());
}

fn notion_tools() -> Vec<Tool> {
    vec![
        Tool {
            id: "notion-session-search".into(),
            title: "Notion · search".into(),
            description: "Find pages by title. An empty query lists recent pages. Input schema: {\"type\":\"object\"}".into(),
            kind: crate::resource::ResourceKind::App,
            reaches: vec!["notion.so".into(), "notion.com".into()],
        },
        Tool {
            id: "notion-session-page".into(),
            title: "Notion · read a page".into(),
            description: "Read a page as Markdown or its properties.".into(),
            kind: crate::resource::ResourceKind::App,
            reaches: vec!["notion.so".into(), "notion.com".into()],
        },
    ]
}

#[test]
fn a_run_with_tools_tells_the_sheet_to_start_nowhere_for_what_a_tool_gives() {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("request", "Read two of my Notion pages".to_string());
    let alone = render(INTAKE_TEMPLATE, &values);
    assert!(!alone.contains("Connected tools") && !alone.contains("gives what its pages give"), "no tools, no word of them");

    values.insert("tools", tools_text(&notion_tools()));
    let told = render(INTAKE_TEMPLATE, &values);
    // The list comes after the request, with what each tool does and never its schema.
    assert!(told.find("# The request").unwrap() < told.find("# Connected tools").unwrap());
    assert!(told.contains("- Notion · search: Find pages by title.\n- Notion · read a page: Read a page as Markdown or its properties."), "{told}");
    assert!(!told.contains("Input schema") && !told.contains("An empty query"));
    // The start is null when a tool covers the site, whatever way into the site the request lays out; the way is no requirement.
    assert!(told.contains("\"start_url\" is null, whatever way into the site the request lays out"));
    assert!(told.contains("never to open, expand or click through pages for it, even when the request lays that out"));
    assert!(told.contains("The way the request lays out is the person's way, not a rule of the task"));
}

#[test]
fn only_the_first_tools_are_told_to_the_sheet_and_the_rest_counted() {
    let many: Vec<Tool> = (0..15)
        .map(|n| Tool { id: format!("t{n}"), title: format!("Tool {n}"), description: "Does one thing. And more.".into(), kind: crate::resource::ResourceKind::Mcp, reaches: Vec::new() })
        .collect();
    let text = tools_text(&many);
    assert_eq!(text.lines().count(), MAX_TOOLS_TOLD + 1);
    assert!(text.ends_with("- and 3 more tools"));
    assert!(text.contains("- Tool 11: Does one thing.") && !text.contains("Tool 12"));
    assert_eq!(tools_text(&[]), "");
}

struct Recording(std::sync::Mutex<String>);

impl Model for Recording {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        *self.0.lock().unwrap() = request.messages[0].text.clone();
        Ok(ModelResponse { content: r#"{"start_url":null,"done_when":"the titles are named","requirements":["two pages"],"approach":["Use the Notion tool."],"summary":"Read two Notion pages"}"#.into(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "recording"
    }
}

#[test]
fn the_sheet_is_read_with_the_tools_the_run_has_and_may_start_nowhere() {
    let model = Recording(Default::default());
    let sheet = understand_with_tools(&model, "read two of my pages in notion", &Profile::new(""), &[], "", &BTreeMap::new(), Autonomy::Ask, "", &notion_tools()).unwrap();
    assert_eq!(sheet.start_url, None);
    let prompt = model.0.lock().unwrap().clone();
    assert!(prompt.contains("# Connected tools") && prompt.contains("Notion · read a page"));
    // The plain call is the same call with no tools.
    understand_in_language(&model, "read two of my pages in notion", &Profile::new(""), &[], "", &BTreeMap::new(), Autonomy::Ask, "").unwrap();
    assert!(!model.0.lock().unwrap().contains("Connected tools"));
}

#[test]
fn the_runs_own_tools_are_told_apart_from_the_persons_apps() {
    let mut tools = notion_tools();
    tools.push(crate::work::tool::tool(&crate::work::Nothing, false));
    tools.push(crate::work::code::tool("Python 3.0"));
    let model = Recording(Default::default());
    understand_with_tools(&model, "read two of my pages in notion", &Profile::new(""), &[], "", &BTreeMap::new(), Autonomy::Ask, "", &tools).unwrap();
    let prompt = model.0.lock().unwrap().clone();
    let (own, connected) = prompt.split_once("# Connected tools").expect("both are told");
    assert!(own.contains("# What the agent can do besides pages\n\n- It keeps the files of this chat") && !connected.contains("files of this chat"), "{prompt}");
    assert!(own.contains("\n- It writes programs and runs them on those files") && !connected.contains("programs"), "{prompt}");
    assert!(own.contains("a stage done on web pages or on the files of the chat, or \"apps\""));
    // A run with only its own tools has no app to work through.
    understand_with_tools(&model, "read it", &Profile::new(""), &[], "", &BTreeMap::new(), Autonomy::Ask, "", &tools[2..]).unwrap();
    assert!(!model.0.lock().unwrap().contains("Connected tools"));
}

#[test]
fn a_way_the_request_lays_out_is_no_requirement_whatever_tools_there_are() {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("request", "Open the site, go through the menu to Reports and read the table".to_string());
    let told = render(INTAKE_TEMPLATE, &values);
    // A means is a requirement only as a limit on how it is done, and what a step was for is what counts.
    assert!(!told.contains("the means the request names for doing it"), "the means a request names are no longer requirements as such");
    assert!(told.contains("the limits the request sets on how it is done"));
    assert!(told.contains("it is no requirement, and it goes to the approach as the default way, never to the requirements"));
    assert!(told.contains("the approach takes the fastest way to each end the request names"));
}

fn site_tool(id: &str, title: &str, reaches: &[&str]) -> Tool {
    Tool { id: id.into(), title: title.into(), description: "Does it.".into(), kind: crate::resource::ResourceKind::App, reaches: reaches.iter().map(|site| site.to_string()).collect() }
}

#[test]
fn a_run_does_not_begin_on_a_site_a_tool_reaches_and_the_approach_says_to_use_the_tool() {
    let sheet = Sheet {
        start_url: Some("https://www.notion.so/".into()),
        done_when: "the page is written".into(),
        approach: vec!["Open Notion and go through the sidebar to the page.".into(), "Write the result.".into()],
        ..Default::default()
    };
    let mut task = Task::new("Read my plan in Notion and write the result there");
    task.tools = vec![site_tool("t1", "Notion · read a page", &["notion.so", "notion.com"]), site_tool("t2", "Mail · read", &[])];
    apply(&sheet, &mut task);
    assert_eq!(task.start_url, None, "the tool is the way in: no page is opened to begin");
    // The line that says so comes first, names the tools that reach the site and not the others, and is written for no site in particular.
    assert!(task.approach[0].starts_with("Use the connected tools (Notion · read a page) for what notion.com and notion.so holds"), "{:?}", task.approach);
    assert!(!task.approach[0].contains("Mail"));
    assert_eq!(task.approach.len(), 3, "the sheet's own lines follow: {:?}", task.approach);

    // The same sheet with no tool that reaches the site starts there, as it always did.
    let mut plain = Task::new("Read my plan in Notion");
    plain.tools = vec![site_tool("t2", "Mail · read", &[])];
    apply(&sheet, &mut plain);
    assert_eq!(plain.start_url.as_deref(), Some("https://www.notion.so/"));
    assert_eq!(plain.approach.len(), 2);

    // A start the person gave stays, and so does an approach they wrote.
    let mut given = Task::new("Read my plan in Notion");
    given.tools = vec![site_tool("t1", "Notion · read a page", &["notion.so"])];
    given.start_url = Some("https://www.notion.so/mine".into());
    given.approach = vec!["Their own way.".into()];
    apply(&sheet, &mut given);
    assert_eq!(given.start_url.as_deref(), Some("https://www.notion.so/mine"));
    assert_eq!(given.approach, vec!["Their own way."]);
}

#[test]
fn a_request_that_names_a_site_by_its_name_gets_the_line_even_when_the_sheet_starts_nowhere() {
    let sheet = Sheet { start_url: None, approach: vec!["Read it.".into()], ..Default::default() };
    let mut task = Task::new("Summarize my Notion plan");
    task.tools = vec![site_tool("t1", "Notion · read a page", &["notion.so"])];
    apply(&sheet, &mut task);
    assert!(task.approach[0].starts_with("Use the connected tools (Notion · read a page)"), "{:?}", task.approach);
    // A request that names no site a tool reaches is told nothing of the tools in its approach.
    let mut other = Task::new("Summarize my plan");
    other.tools = vec![site_tool("t1", "Notion · read a page", &["notion.so"])];
    apply(&sheet, &mut other);
    assert_eq!(other.approach, vec!["Read it."]);
}

#[test]
fn a_run_by_tools_is_given_what_its_end_is_checked_against_and_nothing_of_how_to_go_about_it() {
    let sheet = Sheet {
        start_url: Some("https://www.notion.so/".into()),
        done_when: "the record page starts with the closing line".into(),
        approach: vec!["Open Notion and go through the sidebar to the page.".into()],
        requirements: vec!["The result page is under the record page".into(), "The closing line and its time are at the top of the record page".into()],
        watch_out: vec!["Another agent's page is not opened.".into()],
        ..Default::default()
    };
    let mut task = Task::new("Do the task and write it up");
    apply_checks(&sheet, &mut task);
    assert_eq!(task.done_when, "the record page starts with the closing line");
    assert_eq!(task.requirements.len(), 2);
    assert_eq!(task.watch_out, vec!["Another agent's page is not opened."]);
    // The steps of the page, and the place to start, are what a run by tools does not take from it.
    assert!(task.approach.is_empty() && task.start_url.is_none() && task.milestones.is_empty());

    // The tools that reach the site the request is about are told first, as a run on pages is told them; nothing else of the sheet's approach.
    let mut tooled = Task::new("Do the task and write it up in Notion");
    tooled.tools = vec![site_tool("t1", "Notion · read a page", &["notion.so", "notion.com"]), site_tool("t2", "Mail · read", &[])];
    apply_checks(&sheet, &mut tooled);
    assert_eq!(tooled.approach.len(), 1, "{:?}", tooled.approach);
    assert!(tooled.approach[0].starts_with("Use the connected tools (Notion · read a page) for what notion.com and notion.so holds"), "{:?}", tooled.approach);
    assert!(tooled.start_url.is_none());

    // What the task already has stays.
    let mut given = Task::new("Do the task");
    given.requirements = vec!["Their own line.".into()];
    given.done_when = "their own end".into();
    apply_checks(&sheet, &mut given);
    assert_eq!(given.requirements, vec!["Their own line."]);
    assert_eq!(given.done_when, "their own end");
}

/// A run was asked at its first write, with nothing left to read, and waited 15 minutes for a person at another task: what the request writes
/// with is known from the sheet as the run begins, so that the person is asked then (`Agent::offer_tool_grant`). A request that only reads
/// names no tool, and the tools named are those that reach the site the request is about.
#[test]
fn a_request_that_writes_names_the_tools_to_ask_about_once_and_one_that_only_reads_names_none() {
    let tools = vec![site_tool("t1", "Notion · add to a page", &["notion.so"]), site_tool("t2", "Mail · read", &[])];
    let writing = Sheet { start_url: Some("https://www.notion.so/".into()), writes: true, ..Default::default() };
    let reading = Sheet { writes: false, ..writing.clone() };
    for (name, apply_it) in [("apply", apply as fn(&Sheet, &mut Task)), ("apply_checks", apply_checks as fn(&Sheet, &mut Task))] {
        let mut task = Task::new("Write the result into my Notion record");
        task.tools = tools.clone();
        apply_it(&writing, &mut task);
        assert_eq!(task.writes_with, vec!["t1"], "{name}");
        let mut task = Task::new("Read my Notion record");
        task.tools = tools.clone();
        apply_it(&reading, &mut task);
        assert!(task.writes_with.is_empty(), "{name}");
    }
}

#[test]
fn the_sheet_says_whether_the_request_writes_with_the_tools() {
    let reply = |writes: &str| format!(r#"{{"start_url":null,"done_when":"x","approach":[],"watch_out":[],"allow":{{}},"relentless":false,"show_screen":false{writes},"summary":"s"}}"#);
    let sheet = |json: String| understand(&Fixed(Box::leak(json.into_boxed_str())), "draw a flowchart", &Profile::new(""), &[], "", &BTreeMap::new()).unwrap();
    assert!(sheet(reply(r#","writes_with_tools":true"#)).writes);
    assert!(!sheet(reply(r#","writes_with_tools":false"#)).writes);
    assert!(!sheet(reply("")).writes, "a sheet that says nothing of it does not write");
    assert!(schema(false, &[]).to_string().contains("writes_with_tools"));
}

/// Writes a sheet that starts at the address it holds, and keeps the prompt it was given.
struct Starting(&'static str, std::sync::Mutex<String>);

impl Model for Starting {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        *self.1.lock().unwrap() = request.messages[0].text.clone();
        Ok(ModelResponse { content: format!(r#"{{"start_url":"{}","done_when":"the notes are read","summary":"Read the notes"}}"#, self.0), ..Default::default() })
    }
    fn name(&self) -> &str {
        "starting"
    }
}

#[test]
fn the_sheet_is_told_the_page_in_view_without_its_query_and_stays_on_it_when_it_starts_there() {
    let page = Some(("https://app.example/p/Notes-12ab?token=secret#top", "Notes | Example"));
    let read = |start: &'static str| {
        let model = Starting(start, Default::default());
        let sheet = understand_in_view(&model, "read my notes page", &Profile::new(""), &[], "", &BTreeMap::new(), Autonomy::Ask, "", &[], &[], page).unwrap();
        let prompt = model.1.lock().unwrap().clone();
        (sheet, prompt)
    };
    let (sheet, prompt) = read("https://app.example/p/Notes-12ab");
    assert!(prompt.contains("# The page the browser shows\n\nTitle: Notes | Example\nAddress: https://app.example/p/Notes-12ab\n\n"), "{prompt}");
    assert!(!prompt.contains("secret") && !prompt.contains("#top"), "what follows a ? or a # is not told");
    assert!(sheet.stays && sheet.start_url.as_deref() == Some("https://app.example/p/Notes-12ab"));
    // The address given back with a closing slash or in capitals is the same page.
    assert!(read("https://APP.example/p/Notes-12ab/").0.stays);
    // Another page of the site, or another site, is opened as before.
    assert!(!read("https://app.example/p/Other-34cd").0.stays);
    assert!(!read("https://www.example.com").0.stays);
    // With no page in view, nothing of one is told and the sheet does not stay.
    let model = Starting("https://app.example/p/Notes-12ab", Default::default());
    let sheet = understand_with_tools(&model, "read my notes page", &Profile::new(""), &[], "", &BTreeMap::new(), Autonomy::Ask, "", &[]).unwrap();
    assert!(!sheet.stays && !model.1.lock().unwrap().contains("The page the browser shows"));
}
