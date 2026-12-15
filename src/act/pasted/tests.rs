use super::*;

fn block(id: u32, words: &str) -> PageNode {
    PageNode { id, role: "textbox".into(), name: words.into(), value: words.into(), depth: 3, w: 300.0, h: 30.0, ..Default::default() }
}

fn pasted(text: &str) -> HashMap<String, Action> {
    HashMap::from([("s10a3".to_string(), Action::new("s10a3", Kind::Paste { text: text.into(), table: Vec::new(), replace: false, find: String::new() }))])
}

fn failed() -> Vec<ActionResult> {
    vec![ActionResult { id: "s10a3".into(), ok: false, error: "The editor did not confirm the full insertion.".into(), ..Default::default() }]
}

const RECORD: &str = "## Record (2026-12-10)\n### 1. Summary\n- Result: in progress\n| Model | Price |\n| --- | --- |\n| Air 13 | $1,299 |\n### 2. Process\n1. Read the **prompt** from the [list](https://notes.example/list)";

/// The 2026-12-10 run: the paste went in whole, under an older record with the same headings, and the browser said it could not
/// confirm it. The page shows it whole: a success, and the note says where it begins, past the older record's own "1. Summary".
#[test]
fn a_paste_the_page_shows_whole_is_a_success_placed_after_the_older_text() {
    let page = PageMap {
        nodes: vec![
            block(84, "Record (2026-12-09)"),
            block(85, "1. Summary"),
            block(86, "Result: partly done"),
            block(90, "2. Process"),
            block(101, "Record (2026-12-10)"),
            block(102, "1. Summary"),
            block(103, "Result: in progress"),
            block(104, "Model"),
            block(105, "Price"),
            block(106, "Air 13"),
            block(107, "$1,299"),
            block(108, "2. Process"),
            block(109, "Read the prompt from the list"),
        ],
    };
    let mut results = failed();
    let notes = check(&mut results, &pasted(RECORD), Some(&page));
    assert!(results[0].ok && results[0].error.is_empty(), "{:?}", results[0]);
    assert_eq!(notes, ["Your paste s10a3 shows whole on the page, from textbox[101] \"Record (2026-12-10)\" to textbox[109] \"Read the prompt from the list\". The blocks outside that run were on the page before it."]);
}

/// The map lists only the start of the paste: the failure stands, and the note says how much shows, from where, and that the rest
/// may lie below what the map lists.
#[test]
fn a_paste_shown_in_part_says_how_much_and_where_it_begins() {
    let page = PageMap { nodes: vec![block(90, "2. Process"), block(101, "Record (2026-12-10)"), block(102, "1. Summary"), block(103, "Result: in progress")] };
    let mut results = failed();
    let notes = check(&mut results, &pasted(RECORD), Some(&page));
    assert!(!results[0].ok);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].starts_with("Of your paste s10a3, the map shows 3 of its 9 lines, from textbox[101] \"Record (2026-12-10)\" to textbox[103] \"Result: in progress\"; the rest is not in it"), "{}", notes[0]);
    // A page that shows none of it leaves the browser's word as it was, and says nothing.
    let mut results = failed();
    assert!(check(&mut results, &pasted(RECORD), Some(&PageMap { nodes: vec![block(1, "Something else")] })).is_empty());
    assert!(!results[0].ok);
}

#[test]
fn a_pastes_lines_are_its_words_without_markdown() {
    assert_eq!(pieces(RECORD, &[]), ["Record (2026-12-10)", "1. Summary", "Result: in progress", "Model", "Price", "Air 13", "$1,299", "2. Process", "Read the prompt from the list"].map(String::from));
}
