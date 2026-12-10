//! The scripts the Notion skill gives run in the script runner (`repl::run`) as they are written, against a site that answers in the
//! shape the site's own API does (each record a value inside a value). The read finds the page by the words of its title, reads it
//! in chunks, fetches the blocks the chunks left out and the rows of its database, and prints it line by line; the write sends one
//! transaction. The ids and words here are made up.

use serde_json::{Value, json};

use crate::repl::{FetchCall, FetchReply, run};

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

/// A record the way the site wraps it.
fn record(value: Value) -> Value {
    json!({ "value": { "value": value, "role": "reader" } })
}

/// A block with its words.
fn block(id: &str, kind: &str, words: &str) -> Value {
    record(json!({ "id": id, "type": kind, "properties": { "title": [[words]] }, "space_id": SPACE, "alive": true }))
}

/// The script of the skill's section `heading`, with its settings replaced as the model replaces them.
fn script(heading: &str, settings: &[(&str, &str)]) -> String {
    let body = crate::skill::built_in("notion").expect("the skill is within its limits").body;
    let section = &body[body.find(heading).expect(heading)..];
    let start = section.find("```js\n").expect("a script") + "```js\n".len();
    let mut source = section[start..start + section[start..].find("```").expect("its end")].to_string();
    for (from, to) in settings {
        assert!(source.contains(from), "{from}");
        source = source.replacen(from, to, 1);
    }
    source
}

/// What the site answers to each call: the page comes in two chunks, and the item inside its toggle is in neither.
fn site(call: &FetchCall) -> Value {
    let body: Value = serde_json::from_str(&call.body).expect("a JSON body");
    match call.url.strip_prefix(ORIGIN).expect("the eval's origin") {
        "/api/v3/getSpaces" => json!({ USER: { "space": { SPACE: { "spaceId": SPACE, "value": { "value": { "id": SPACE, "name": "Acme" }, "role": "editor" } } } } }),
        "/api/v3/search" => json!({
            "results": [{ "id": OLD, "score": 90.0 }, { "id": PAGE, "score": 40.0 }],
            "total": 2,
            "recordMap": { "block": { OLD: block(OLD, "page", "Handbook archive"), PAGE: block(PAGE, "page", "Team Handbook") } },
        }),
        "/api/v3/loadPageChunk" if body["chunkNumber"] == 0 => {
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

/// Runs `source` with leave to send POST, `answer` answering each call, and keeps the calls it made. The engine's debug build takes
/// several times the stack its release build does: the write script runs in 512 KB in release, and overflows a test thread's 2 MB
/// in debug.
fn run_with(source: String, answer: fn(&FetchCall) -> FetchReply) -> (Result<String, String>, Vec<FetchCall>) {
    let on_a_large_stack = std::thread::Builder::new().stack_size(16 << 20);
    let script = on_a_large_stack.spawn(move || {
        let mut calls = Vec::new();
        let outcome = run(ORIGIN, &source, true, &mut |call: &FetchCall| {
            calls.push(call.clone());
            Ok(answer(call))
        });
        (outcome, calls)
    });
    script.unwrap().join().unwrap()
}

/// Runs `source` against the site.
fn read(source: String) -> (Result<String, String>, Vec<FetchCall>) {
    run_with(source, |call| FetchReply { status: 200, text: site(call).to_string(), cut: false })
}

fn header<'a>(call: &'a FetchCall, name: &str) -> Option<&'a str> {
    call.headers.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

fn paths(calls: &[FetchCall]) -> Vec<&str> {
    calls.iter().map(|call| call.url.strip_prefix(ORIGIN).unwrap()).collect()
}

fn body(call: &FetchCall) -> Value {
    serde_json::from_str(&call.body).unwrap()
}

#[test]
fn the_read_script_finds_the_page_by_its_title_and_prints_it_line_by_line() {
    let (answer, calls) = read(script("Read a page", &[(r#"WORDS = "words of the title""#, r#"WORDS = "team handbook""#)]));
    let lines = [
        format!("Workspace: Acme (space {SPACE}, user {USER})"),
        // The page whose title holds both words comes before the one the site scored higher.
        format!("Found: Team Handbook ({PAGE}); Handbook archive ({OLD})"),
        format!("Page: Team Handbook ({PAGE})"),
        "# Welcome".into(),
        "Read this first.".into(),
        "[x] Set up your laptop".into(),
        format!("Sub-page: Onboarding ({CHILD})"),
        "Holidays".into(),
        "  - Ten days a year".into(),
        format!("Database (collection {COLLECTION}, view {VIEW})"),
        "  Name: Write the guide | Status: Done".into(),
    ];
    assert_eq!(answer.unwrap(), lines.join("\n"));
    assert_eq!(paths(&calls), ["/api/v3/getSpaces", "/api/v3/search", "/api/v3/loadPageChunk", "/api/v3/loadPageChunk", "/api/v3/syncRecordValues", "/api/v3/queryCollection"]);
    assert!(calls.iter().all(|call| call.method == "POST" && header(call, "cookie").is_none()), "the login is the browser's");
    // The user is named from the first answer on, and the search is made in the workspace.
    assert_eq!(header(&calls[0], "x-notion-active-user-header"), None);
    assert!(calls[1..].iter().all(|call| header(call, "x-notion-active-user-header") == Some(USER)));
    assert_eq!((body(&calls[1])["query"].as_str(), body(&calls[1])["spaceId"].as_str()), (Some("team handbook"), Some(SPACE)));
    // The second chunk is asked for where the first one stopped; only the block neither chunk held is fetched on its own.
    assert_eq!((body(&calls[2])["pageId"].as_str(), body(&calls[3])["chunkNumber"].as_i64()), (Some(PAGE), Some(1)));
    assert_eq!(body(&calls[3])["cursor"], json!({ "stack": [[{ "table": "block", "id": PAGE, "index": 3 }]] }));
    assert_eq!(body(&calls[4])["requests"], json!([{ "pointer": { "table": "block", "id": NESTED, "spaceId": SPACE }, "version": -1 }]));
    assert_eq!((body(&calls[5])["collection"]["id"].as_str(), body(&calls[5])["collectionView"]["id"].as_str()), (Some(COLLECTION), Some(VIEW)));
}

#[test]
fn a_page_id_from_an_address_is_read_with_no_search() {
    let (answer, calls) = read(script("Read a page", &[(r#"PAGE = """#, &format!(r#"PAGE = "{}""#, PAGE.replace('-', "")))]));
    assert!(answer.unwrap().contains(&format!("Page: Team Handbook ({PAGE})\n# Welcome")));
    assert_eq!(paths(&calls)[..3], ["/api/v3/getSpaces", "/api/v3/loadPageChunk", "/api/v3/loadPageChunk"]);
    assert_eq!(body(&calls[1])["pageId"].as_str(), Some(PAGE), "the id is written 8-4-4-4-12 for the API");
}

#[test]
fn a_call_the_site_refuses_names_itself_and_its_status_for_the_other_address() {
    let (refused, _) = run_with(script("Read a page", &[]), |_| FetchReply { status: 401, text: r#"{"name":"UnauthorizedError"}"#.into(), cut: false });
    let error = refused.unwrap_err();
    assert!(error.starts_with("The script failed") && error.contains("getSpaces: 401"), "{error}");
}

#[test]
fn the_write_script_adds_one_block_at_the_end_of_the_page() {
    let settings = [(r#"U = "USER""#, format!(r#"U = "{USER}""#)), (r#"S = "SPACE""#, format!(r#"S = "{SPACE}""#)), (r#"P = "PAGE""#, format!(r#"P = "{PAGE}""#)), (r#"TEXT = "the words""#, r#"TEXT = "Done today""#.to_string())];
    let settings: Vec<(&str, &str)> = settings.iter().map(|(from, to)| (*from, to.as_str())).collect();
    let (answer, calls) = run_with(script("Add to a page", &settings), |_| FetchReply { status: 200, text: "{}".into(), cut: false });
    assert_eq!(answer.unwrap(), "{}");
    assert_eq!(paths(&calls), ["/api/v3/saveTransactions"]);
    let sent = body(&calls[0]);
    let (transaction, operations) = (&sent["transactions"][0], &sent["transactions"][0]["operations"]);
    let new = operations[0]["id"].as_str().unwrap();
    let uuid = |id: &str| id.len() == 36 && id.char_indices().all(|(at, c)| if [8, 13, 18, 23].contains(&at) { c == '-' } else { c.is_ascii_hexdigit() });
    assert!(uuid(new) && uuid(sent["requestId"].as_str().unwrap()) && uuid(transaction["id"].as_str().unwrap()), "{sent}");
    assert_eq!((transaction["spaceId"].as_str(), operations[0]["args"]["parent_id"].as_str()), (Some(SPACE), Some(PAGE)));
    assert_eq!(operations[0]["args"]["properties"]["title"], json!([["Done today"]]));
    assert_eq!((operations[1]["pointer"]["id"].as_str(), operations[1]["args"]["id"].as_str()), (Some(PAGE), Some(new)));
}
