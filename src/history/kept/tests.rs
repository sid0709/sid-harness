use super::*;
use crate::memory::{Memory, Turn};
use crate::page::{PageMap, PageNode};

fn node(role: &str, name: &str, depth: u32) -> PageNode {
    PageNode { role: role.into(), name: name.into(), depth, w: 10.0, h: 10.0, ..Default::default() }
}

/// A store page as a read out of sight maps it: a header and a menu above what it sells, a footer below.
fn store_page() -> ReadPage {
    let nodes = vec![
        node("banner", "", 1),
        node("link", "Store", 2),
        node("navigation", "", 1),
        node("link", "Mac", 2),
        node("button", "Mac menu", 3),
        node("main", "", 1),
        node("heading", "Unified Memory", 2),
        node("text", "Choose from 16GB, 24GB, or 32GB", 3),
        node("heading", "SSD Storage", 2),
        node("text", "Choose from 512GB to 4TB", 3),
        node("contentinfo", "", 1),
        node("text", "Terms and Conditions", 2),
    ];
    ReadPage { asked: "https://shop.example/air".into(), url: "https://shop.example/air".into(), title: "Buy Air".into(), page: Some(PageMap { nodes }), ..Default::default() }
}

fn turn(number: u32, read: Vec<KeptPage>) -> Turn {
    Turn { number, text: format!("step {number}"), answer: "{}".into(), summary: format!("step {number}: read"), read, ..Default::default() }
}

/// A run read four store pages for a table, and the fold took them away two steps later, before the table was written: the table said
/// "not confirmed" of what the pages held (2026-12-10). Their words stay past the fold now, without the header, menu and footer.
#[test]
fn a_page_read_out_of_sight_stays_past_its_fold_without_its_frame() {
    let mut memory = Memory::default();
    memory.record(turn(1, of(&[store_page()])));
    memory.record(turn(2, Vec::new()));
    memory.fold();
    let folded = memory.history(0)[0].text.clone();
    assert!(folded.contains("PAGES READ OUT OF SIGHT EARLIER"), "{folded}");
    assert!(folded.contains("== https://shop.example/air\nBuy Air\n"), "{folded}");
    for line in ["Unified Memory", "Choose from 16GB, 24GB, or 32GB", "Choose from 512GB to 4TB"] {
        assert!(folded.contains(line), "{line}: {folded}");
    }
    for frame in ["Store", "Mac menu", "Terms and Conditions"] {
        assert!(!folded.contains(frame), "{frame}: {folded}");
    }
    // The fold into a summary keeps them too.
    let mut memory = Memory::default();
    memory.record(turn(1, of(&[store_page()])));
    memory.record(turn(2, Vec::new()));
    memory.fold_into_summary(1, "Read the store page.".into());
    assert!(memory.history(0)[0].text.contains("Choose from 512GB to 4TB"));
}

#[test]
fn a_page_read_again_replaces_the_one_kept_and_the_oldest_go_past_the_budget() {
    let page = |url: &str, size: usize| KeptPage { url: url.into(), text: "x".repeat(size) };
    let mut kept = Vec::new();
    keep(&mut kept, vec![page("https://a.example/", MAX_BYTES * 2 / 5), page("https://b.example/", MAX_BYTES * 2 / 5)]);
    keep(&mut kept, vec![page("https://a.example/", 100)]);
    assert_eq!(kept.iter().map(|p| p.url.as_str()).collect::<Vec<_>>(), ["https://b.example/", "https://a.example/"], "read again, it is the newest");
    keep(&mut kept, vec![page("https://c.example/", MAX_BYTES * 2 / 5), page("https://d.example/", MAX_BYTES * 2 / 5)]);
    assert!(bytes(&kept) <= MAX_BYTES, "{}", bytes(&kept));
    assert_eq!(kept.iter().map(|p| p.url.as_str()).collect::<Vec<_>>(), ["https://a.example/", "https://c.example/", "https://d.example/"]);
}

#[test]
fn a_long_document_is_kept_cut_at_the_end_of_a_character() {
    let document = ReadPage { url: "https://docs.example/a.pdf".into(), title: "Report".into(), text: "가".repeat(MAX_PAGE_BYTES / 3 + 2), ..Default::default() };
    let kept = of(&[document]);
    assert!(kept[0].text.len() <= MAX_PAGE_BYTES + 100, "{}", kept[0].text.len());
    assert!(kept[0].text.starts_with("Report\n가") && kept[0].text.ends_with("(the rest of the document did not fit)"));
    // A page that was not read is not kept.
    assert!(of(&[ReadPage { url: "https://x.example/".into(), note: "timed out".into(), ..Default::default() }]).is_empty());
}

/// Counted inside the budget, pages of 8,000 tokens left the steps of a 10,000-token budget so little room that every step folded.
#[test]
fn the_pages_kept_are_paid_for_on_top_of_the_budget() {
    let mut memory = Memory::default();
    memory.record(turn(1, vec![KeptPage { url: "https://a.example/".into(), text: "x".repeat(32_000) }]));
    memory.fold();
    assert!(memory.kept_tokens() >= 8_000);
    for number in 2..=4 {
        memory.record(Turn { text: "y".repeat(400), ..turn(number, Vec::new()) });
    }
    assert_eq!(memory.fold_count(1, 1_000, 0.5, 0), 0, "the steps are within the budget");
    for number in 5..=12 {
        memory.record(Turn { text: "y".repeat(400), ..turn(number, Vec::new()) });
    }
    // Past it, the steps are folded down to the three kept whole, which are within half of it; counted inside, the pages had every step
    // but the last folded.
    assert_eq!(memory.fold_count(3, 1_000, 0.5, 0), 8);
}

/// The same run read the Notion skill at its first look and had folded it away by its seventh, when it meant to write with the skill's
/// script and had none to write with (2026-12-10). A skill read stays past the fold of the step that showed it, once.
#[test]
fn a_skill_read_at_the_first_look_stays_past_its_fold() {
    use crate::profile::Profile;
    use crate::run::{Agent, Config};
    use crate::task::Task;
    let (model, calls) = crate::testing::Recording::new(r#"{"status":"working","message":"Working.","actions":[{"kind":"wait","ms":100}]}"#);
    let agent = Agent::new(Config { max_stale: 100, history_tokens: 1, keep_turns: 1, summary_fold: false, ..Config::default() }, model);
    let mut task = Task::new("add a line to the Notion page Team Notes");
    task.skills = vec![crate::skill::built_in("notion").unwrap()];
    let id = agent.start(task, Profile::default());
    for _ in 0..4 {
        agent.step(&id, crate::testing::look(false, &[])).unwrap();
    }
    let calls = calls.lock().unwrap();
    assert!(calls[0].last().unwrap().text.contains("Writing (only the page the task names"), "the first look shows the skill");
    let last = calls.last().unwrap();
    let folded = &last[1].text;
    assert!(folded.starts_with("Earlier in this run") && folded.contains("SKILLS YOU READ IN THIS RUN") && folded.contains("== notion\n"), "{folded}");
    assert_eq!(last.iter().filter(|message| message.text.contains("Writing (only the page the task names")).count(), 1, "once, in the folded part");
}

/// What a tool returned outlives the step that had it: a figure a program worked out is on no page, and was made up once it was gone.
#[test]
fn what_the_tools_returned_stays_past_the_fold_the_newest_of_it() {
    let mut memory = Memory::default();
    memory.record(Turn { returned: vec!["Python returned data: Birch 1629, Heron 1645".into()], ..turn(1, Vec::new()) });
    memory.record(Turn { returned: vec!["Python returned data: Birch 1629, Heron 1645".into(), "Files returned data: Written.".into()], ..turn(2, Vec::new()) });
    assert_eq!(memory.fold_to(1), 1);
    let told = |memory: &Memory| memory.history(0)[0].text.clone();
    assert!(told(&memory).contains("- Python returned data: Birch 1629, Heron 1645") && told(&memory).contains("never write it from memory"));
    assert_eq!(memory.fold_into_summary(1, "Six gardens were asked.".into()), 1);
    assert_eq!(told(&memory).matches("Heron 1645").count(), 1, "once, however often it was returned");
    // It is no part of what is folded for, and is taken up again with the run.
    assert_eq!(memory.fold_count(1, 60, 0.5, 0), 0);
    let taken_up: Memory = serde_json::from_str(&serde_json::to_string(&memory).unwrap()).unwrap();
    assert!(told(&taken_up).contains("Heron 1645"));
    // The oldest go when there is too much of it, and a long one is clipped.
    for n in 3..=20 {
        memory.record(Turn { returned: vec![format!("Files returned data: page {n} {}", "x".repeat(4_000))], ..turn(n, Vec::new()) });
    }
    memory.fold_to(0);
    let told = told(&memory);
    assert!(!told.contains("Heron") && !told.contains("page 3 ") && told.contains("page 20 "));
    assert!(told.len() < 12_000, "{}", told.len());
}
