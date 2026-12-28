//! The Notion skill's client, run in the script runner as the model's evals run it, against a site that answers in the shape
//! Notion's own API does (each record a value inside a value). Moved from the tests of the skill's scripts: a read finds the page
//! by the words of its title, reads it in chunks, fetches the blocks the chunks left out and the rows of its database; a write
//! turns Markdown into blocks, sends them in one transaction and reads them back. Reads go out with no leave; a write waits for
//! it. The ids and words are made up.

use serde_json::{Value, json};

use crate::repl::{FetchCall, FetchReply, Script, run_script, skill_held};
use crate::skillset::testing::FakeSite;

mod changes;
mod kept;

const ORIGIN: &str = "https://app.notion.com";
const USER: &str = "11111111-1111-4111-8111-111111111111";
const SPACE: &str = "22222222-2222-4222-8222-222222222222";
const PAGE: &str = "33333333-3333-4333-8333-333333333333";
const OLD: &str = "44444444-4444-4444-8444-444444444444";
const HEADING: &str = "55555555-5555-4555-8555-555555555501";
const TEXT: &str = "55555555-5555-4555-8555-555555555502";
const TODO: &str = "55555555-5555-4555-8555-555555555503";
const CHILD: &str = "55555555-5555-4555-8555-555555555504";
const TOGGLE: &str = "55555555-5555-4555-8555-555555555505";
const NESTED: &str = "55555555-5555-4555-8555-555555555506";
const DATABASE: &str = "55555555-5555-4555-8555-555555555507";
const DIVIDER: &str = "55555555-5555-4555-8555-555555555508";
const GONE: &str = "55555555-5555-4555-8555-555555555509";
const COLLECTION: &str = "66666666-6666-4666-8666-666666666666";
const VIEW: &str = "77777777-7777-4777-8777-777777777777";
const ROW: &str = "88888888-8888-4888-8888-888888888888";

fn record(value: Value) -> Value {
    json!({ "value": { "value": value, "role": "reader" } })
}

fn block(id: &str, kind: &str, words: &str) -> Value {
    record(json!({ "id": id, "type": kind, "properties": { "title": [[words]] }, "space_id": SPACE, "alive": true }))
}

fn body(call: &FetchCall) -> Value {
    serde_json::from_str(&call.body).unwrap()
}

/// What the site answers each read: the page comes in two chunks, and the item inside its toggle is in neither.
fn site(path: &str, call: &FetchCall) -> Value {
    match path {
        "/api/v3/getSpaces" => json!({ USER: {
            "notion_user": { USER: record(json!({ "id": USER, "email": "ana@example.com", "name": "Ana" })) },
            "space": { SPACE: { "spaceId": SPACE, "value": { "value": { "id": SPACE, "name": "Acme", "plan_type": "team" }, "role": "editor" } } },
        } }),
        "/api/v3/search" => json!({
            "results": [{ "id": OLD, "score": 90.0 }, { "id": PAGE, "score": 40.0 }],
            "recordMap": { "block": { OLD: block(OLD, "page", "Handbook archive"), PAGE: block(PAGE, "page", "Team Handbook") } },
        }),
        "/api/v3/loadPageChunk" if body(call)["chunkNumber"] == 0 => {
            let mut page = block(PAGE, "page", "Team Handbook");
            page["value"]["value"]["content"] = json!([HEADING, TEXT, TODO, CHILD, TOGGLE, DATABASE, DIVIDER, GONE]);
            let mut todo = block(TODO, "to_do", "Set up your laptop");
            todo["value"]["value"]["properties"]["checked"] = json!([["Yes"]]);
            json!({
                "cursor": { "stack": [[{ "table": "block", "id": PAGE, "index": 3 }]] },
                "recordMap": { "block": { PAGE: page, HEADING: block(HEADING, "header", "Welcome"), TEXT: block(TEXT, "text", "Read this first."), TODO: todo } },
            })
        }
        "/api/v3/loadPageChunk" => {
            let mut toggle = block(TOGGLE, "toggle", "Holidays");
            toggle["value"]["value"]["content"] = json!([NESTED]);
            let mut gone = block(GONE, "text", "Deleted words");
            gone["value"]["value"]["alive"] = json!(false);
            let database = record(json!({ "id": DATABASE, "type": "collection_view", "collection_id": COLLECTION, "view_ids": [VIEW], "space_id": SPACE, "alive": true }));
            let divider = record(json!({ "id": DIVIDER, "type": "divider", "space_id": SPACE, "alive": true }));
            json!({
                "cursor": { "stack": [] },
                "recordMap": { "block": { CHILD: block(CHILD, "page", "Onboarding"), TOGGLE: toggle, DATABASE: database, DIVIDER: divider, GONE: gone } },
            })
        }
        "/api/v3/syncRecordValues" => json!({ "recordMap": { "block": { NESTED: block(NESTED, "bulleted_list", "Ten days a year") } } }),
        "/api/v3/queryCollection" => json!({
            "result": { "type": "reducer", "reducerResults": { "collection_group_results": { "type": "results", "blockIds": [ROW], "hasMore": false } } },
            "recordMap": {
                "collection": { COLLECTION: record(json!({ "id": COLLECTION, "name": [["Tasks"]], "schema": { "title": { "name": "Name", "type": "title" }, "x;Ab": { "name": "Status", "type": "select" } } })) },
                "block": { ROW: record(json!({ "id": ROW, "type": "page", "properties": { "title": [["Write the guide"]], "x;Ab": [["Done"]] } })) },
            },
        }),
        other => panic!("no such call: {other}"),
    }
}

/// A site that answers the reads above and keeps the blocks a write sends, giving them back when asked.
fn notion_site() -> FakeSite {
    let kept = std::sync::Arc::new(std::sync::Mutex::new(serde_json::Map::new()));
    FakeSite::new().with(move |call| {
        let path = call.url.strip_prefix(ORIGIN)?.to_string();
        let answer = match path.as_str() {
            "/api/v3/saveTransactions" => {
                for operation in body(call)["transactions"][0]["operations"].as_array().unwrap() {
                    if operation["command"] == "set" && operation["path"] == json!([]) {
                        kept.lock().unwrap().insert(operation["pointer"]["id"].as_str().unwrap().to_string(), record(operation["args"].clone()));
                    }
                }
                json!({})
            }
            "/api/v3/syncRecordValues" if !kept.lock().unwrap().is_empty() => json!({ "recordMap": { "block": kept.lock().unwrap().clone() } }),
            path => site(path, call),
        };
        Some(FetchReply { status: 200, text: answer.to_string(), cut: false })
    })
}

/// Runs `source` with the Notion skill, its changes `allowed` or not, on a stack as large as a run's: the engine's debug build
/// needs several times the stack its release build does.
fn run(source: &str, allowed: bool, site: FakeSite) -> (Result<String, String>, Vec<FetchCall>) {
    let source = source.to_string();
    let on_a_large_stack = std::thread::Builder::new().stack_size(16 << 20);
    let thread = on_a_large_stack.spawn(move || {
        let mut site = site;
        let script = Script {
            source,
            skills: vec!["notion".into()],
            allowed: if allowed { vec!["notion".into()] } else { Vec::new() },
            ..Script::default()
        };
        let outcome = run_script(&script, &mut site);
        (outcome, site.sent().to_vec())
    });
    thread.unwrap().join().unwrap()
}

fn paths(calls: &[FetchCall]) -> Vec<&str> {
    calls.iter().map(|call| call.url.strip_prefix(ORIGIN).unwrap_or(&call.url)).collect()
}

fn header<'a>(call: &'a FetchCall, name: &str) -> Option<&'a str> {
    call.headers.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

#[test]
fn a_page_found_by_the_words_of_its_title_is_read_as_markdown_with_no_leave() {
    let source = r#"const n = await notion.getClient({ workspaceName: "acme" });
const found = await n.search("team handbook");
console.log(n.currentUser.email, n.currentSpace.name, found.map((f) => f.title).join("; "));
const page = await n.getPage(found[0].url);
return page.title + "\n" + page.markdown;"#;
    let (answer, calls) = run(source, false, notion_site());
    let lines = [
        "ana@example.com Acme Team Handbook; Handbook archive".to_string(),
        "Team Handbook".into(),
        "# Welcome".into(),
        "Read this first.".into(),
        "- [x] Set up your laptop".into(),
        format!("Sub-page: Onboarding ({CHILD})"),
        "Holidays".into(),
        "  - Ten days a year".into(),
        format!("Database: Tasks ({DATABASE})"),
        format!("  Row {ROW}: Name: Write the guide | Status: Done"),
        "---".into(),
    ];
    assert_eq!(answer.unwrap(), lines.join("\n"));
    assert_eq!(paths(&calls), ["/api/v3/getSpaces", "/api/v3/search", "/api/v3/loadPageChunk", "/api/v3/loadPageChunk", "/api/v3/syncRecordValues", "/api/v3/queryCollection"]);
    assert!(calls.iter().all(|call| call.method == "POST" && header(call, "cookie").is_none()), "the login is the browser's");
    assert_eq!(header(&calls[0], "x-notion-active-user-header"), None);
    assert!(calls[1..].iter().all(|call| header(call, "x-notion-active-user-header") == Some(USER)));
    assert_eq!((body(&calls[1])["query"].as_str(), body(&calls[1])["spaceId"].as_str()), (Some("team handbook"), Some(SPACE)));
    assert_eq!(body(&calls[3])["cursor"], json!({ "stack": [[{ "table": "block", "id": PAGE, "index": 3 }]] }));
    assert_eq!(body(&calls[4])["requests"], json!([{ "pointer": { "table": "block", "id": NESTED, "spaceId": SPACE }, "version": -1 }]));
}

#[test]
fn the_accounts_a_database_and_the_other_address_of_the_login() {
    let (answer, _) = run("return await notion.listAccounts();", false, notion_site());
    assert_eq!(serde_json::from_str::<Value>(&answer.unwrap()).unwrap(), json!([{ "userId": USER, "email": "ana@example.com", "name": "Ana", "spaces": [{ "spaceId": SPACE, "name": "Acme", "plan": "team" }] }]));
    // app.notion.com holds no login: the same calls go to www.notion.so.
    let moved = FakeSite::new().with(|call| {
        if call.url.starts_with(ORIGIN) {
            return Some(FetchReply { status: 401, text: r#"{"name":"UnauthorizedError"}"#.into(), cut: false });
        }
        let path = call.url.strip_prefix("https://www.notion.so")?;
        Some(FetchReply { status: 200, text: site(path, call).to_string(), cut: false })
    });
    let (answer, calls) = run(&format!("const n = await notion.getClient(); return (await n.getPage('{}')).title;", PAGE.replace('-', "")), false, moved);
    assert_eq!(answer.unwrap(), "Team Handbook");
    assert!(calls[1..].iter().all(|call| call.url.starts_with("https://www.notion.so/api/v3/")), "{:?}", paths(&calls));
    let (answer, _) = run(&format!("const n = await notion.getClient(); return await n.queryDatabase('{DATABASE}');"), false, notion_site());
    let error = answer.unwrap_err();
    assert!(error.contains("is not a database"), "the test site gives no database record for the block: {error}");
}

#[test]
fn a_write_without_leave_is_held_before_it_goes_out_and_nothing_is_written() {
    let source = format!("const n = await notion.getClient(); try {{ await n.appendMarkdown('{PAGE}', '- one'); }} catch (e) {{ return 'caught'; }}");
    let (answer, calls) = run(&source, false, notion_site());
    assert_eq!(answer.unwrap_err(), skill_held("notion"));
    assert!(!paths(&calls).contains(&"/api/v3/saveTransactions"), "{:?}", paths(&calls));
}

#[test]
fn a_write_in_read_only_says_that_nothing_was_done() {
    let mut site = notion_site();
    let script = Script { source: format!("const n = await notion.getClient(); return await n.appendMarkdown('{PAGE}', 'x');"), skills: vec!["notion".into()], read_only: true, ..Script::default() };
    let error = std::thread::Builder::new().stack_size(16 << 20).spawn(move || run_script(&script, &mut site).unwrap_err()).unwrap().join().unwrap();
    assert!(error.contains("Read only") && !error.contains("not sure"), "{error}");
}

#[test]
fn markdown_is_written_as_blocks_at_the_end_of_the_page_in_one_transaction() {
    let markdown = "## Heading\nWords with **bold** and a [link](https://example.com)\n- An item\n  - An item inside it\n| Name | Price |\n| --- | --- |\n| One | $1 |";
    let source = format!("const n = await notion.getClient(); return await n.appendMarkdown('https://app.notion.com/p/Team-Handbook-{}', {markdown:?});", PAGE.replace('-', ""));
    let (answer, calls) = run(&source, true, notion_site());
    let answer: Value = serde_json::from_str(&answer.unwrap()).unwrap();
    assert_eq!((answer["verified"].as_bool(), answer["wrote"].as_str()), (Some(true), Some("7 of 7 blocks")));
    let saved = calls.iter().find(|call| call.url.ends_with("/saveTransactions")).unwrap();
    let operations = body(saved)["transactions"][0]["operations"].as_array().unwrap().clone();
    let blocks: Vec<Value> = operations.iter().filter(|op| op["command"] == "set").map(|op| op["args"].clone()).collect();
    let parents: Vec<&str> = blocks.iter().map(|b| b["parent_id"].as_str().unwrap()).collect();
    let ids: Vec<&str> = blocks.iter().map(|b| b["id"].as_str().unwrap()).collect();
    assert_eq!(parents, [PAGE, PAGE, PAGE, ids[2], PAGE, ids[4], ids[4]]);
    assert_eq!(blocks[1]["properties"]["title"], json!([["Words with "], ["bold", [["b"]]], [" and a "], ["link", [["a", "https://example.com"]]]]));
    assert!(blocks.iter().all(|b| b["alive"] == true && b["space_id"] == SPACE && b["created_by_id"] == USER));
    let first = operations.iter().find(|op| op["path"] == json!(["content"])).unwrap();
    assert_eq!((first["command"].as_str(), first["args"].get("after")), (Some("listAfter"), None), "the first block goes at the end");
}

#[test]
fn a_new_page_goes_first_when_asked() {
    let source = format!("const n = await notion.getClient(); const made = await n.createPage('{PAGE}', 'Results', '- [ ] Check\\n> Quoted', {{ at: 'top' }}); return [made.wrote, made.title];");
    let (answer, calls) = run(&source, true, notion_site());
    assert_eq!(serde_json::from_str::<Value>(&answer.unwrap()).unwrap(), json!(["3 of 3 blocks", "Results"]));
    let saves: Vec<&FetchCall> = calls.iter().filter(|call| call.url.ends_with("/saveTransactions")).collect();
    assert_eq!(saves.len(), 1);
    let place = body(saves[0])["transactions"][0]["operations"][1].clone();
    assert_eq!((place["command"].as_str(), place["pointer"]["id"].as_str()), (Some("listBefore"), Some(PAGE)));
}

#[test]
fn a_write_the_site_refuses_names_the_call_and_its_status() {
    let refusing = FakeSite::new().with(|call| {
        let path = call.url.strip_prefix(ORIGIN)?;
        if path == "/api/v3/saveTransactions" {
            return Some(FetchReply { status: 400, text: r#"{"name":"ValidationError"}"#.into(), cut: false });
        }
        Some(FetchReply { status: 200, text: site(path, call).to_string(), cut: false })
    });
    let (answer, _) = run(&format!("const n = await notion.getClient(); return await n.appendMarkdown('{PAGE}', 'Words');"), true, refusing);
    let error = answer.unwrap_err();
    assert!(error.contains("saveTransactions: 400"), "{error}");
}

#[test]
fn notions_reads_are_told_from_its_writes_by_the_call() {
    assert!(super::reads("loadPageChunk") && super::reads("queryCollection") && super::reads("getSpaces"));
    assert!(!super::reads("saveTransactions") && !super::reads("submitTransaction") && !super::reads("deleteBlocks"));
}
