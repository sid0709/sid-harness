//! What of a plan goes out once the page in view changed under it (`act/aside.rs`).

use super::*;
use crate::browse::Navigation;

fn search(query: &str) -> Kind {
    Kind::Search { query: query.into() }
}

fn eval(source: &str, write: bool) -> Kind {
    Kind::Eval { origin: String::new(), source: source.into(), write, skills: vec![], allowed: vec![] }
}

const RESULTS: &str = "https://www.google.com/search?q=";

/// The prompt asks for all the independent searches in one answer. The tab shows the results of the first, and the others come with it.
#[test]
fn of_searches_planned_together_the_first_opens_in_the_tab_and_the_rest_are_read_beside_it() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page).with_tabs(true);
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![search("one"), search("two"), search("three")]);
    assert!(results.iter().all(|result| result.ok), "{results:?}");
    assert_eq!(results.iter().map(|result| result.id.as_str()).collect::<Vec<_>>(), ["a0", "a1", "a2"]);
    assert_eq!(results[0].detail, "Opened the search results in this tab.");
    assert!(results[1..].iter().all(|result| result.detail.contains("out of sight")), "{results:?}");
    let asked = asked.lock().unwrap().clone();
    let opened = [format!("{RESULTS}two"), format!("{RESULTS}three")];
    assert!(asked.contains(&format!("navigate {:?}", Navigation::Load(format!("{RESULTS}one")))), "{asked:#?}");
    assert!(asked.contains(&format!("open research {opened:?}")), "both at once: {asked:#?}");
    // The next look has them.
    assert_eq!(tab.pages_read.iter().map(|page| page.asked.as_str()).collect::<Vec<_>>(), opened);
}

#[test]
fn a_run_with_no_tabs_of_its_own_makes_one_search_at_a_time() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![search("one"), search("two")]);
    assert!(results[0].ok && results[1].skipped && !results[1].ok, "{results:?}");
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("open research")));
}

/// Each search is one the gate of a scheduled task is asked about, beside the page too.
#[test]
fn a_search_beside_the_page_is_held_to_the_gate() {
    struct NotTwo;
    impl Judge for NotTwo {
        fn judge(&self, action: &Action, _: &str, _: Option<&(String, String)>) -> Result<Option<String>, String> {
            Ok((action.kind == search("two")).then(|| "refused by the gate".into()))
        }
    }
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page).with_tabs(true).with_judge(Some(Box::new(NotTwo)));
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![search("one"), search("two"), search("three")]);
    assert_eq!(results.iter().map(|result| result.ok).collect::<Vec<_>>(), [true, false, true]);
    assert_eq!(results[1].error, "refused by the gate");
    assert!(asked.lock().unwrap().contains(&format!("open research {:?}", [format!("{RESULTS}three")])));
}

#[test]
fn reads_out_of_sight_go_on_after_the_page_changed_and_after_one_that_failed() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page).with_tabs(true);
    tab.observe(false).unwrap();
    let read = Kind::ReadPages { urls: vec!["https://source.example/".into()], extract: vec![] };
    let results = act(&mut tab, vec![Kind::Navigate { url: "https://example.org/next".into() }, read, Kind::Key { keys: "Enter".into() }]);
    assert!(results[0].ok && results[1].ok, "{results:?}");
    assert!(results[2].skipped, "what acts on the page waits for the look: {results:?}");
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("input")));
    // Two scripts planned together both run, and the second though the first failed: each is a read of its own.
    let results = act(&mut tab, vec![eval("return 1;", false), eval("return missing.field;", false), eval("return 3;", false), eval("return 4;", true)]);
    assert_eq!(results.iter().map(|result| result.ok).collect::<Vec<_>>(), [true, false, true, false], "{results:?}");
    assert_eq!((results[0].detail.as_str(), results[2].detail.as_str()), ("1", "3"));
    assert!(results[3].skipped, "a script that may write waits for the look after a failure");
}

#[test]
fn tab_actions_go_on_together_and_stop_at_one_that_failed() {
    let moves = vec![Kind::CloseTab { tab: Some(3) }, Kind::SwitchTab { tab: 1 }, Kind::Key { keys: "Enter".into() }];
    let (mut page, asked) = Scripted::new(true);
    page.moves = true;
    let mut tab = tab_on(page).with_tabs(true);
    tab.observe(false).unwrap();
    let results = act(&mut tab, moves.clone());
    assert_eq!(results.iter().map(|result| result.ok).collect::<Vec<_>>(), [true, true, false], "{results:?}");
    let told: Vec<String> = asked.lock().unwrap().iter().filter(|ask| ask.starts_with("tab ")).cloned().collect();
    assert_eq!(told, [format!("tab {:?}", moves[0]), format!("tab {:?}", moves[1])]);
    // A tab that is gone: the run goes to no other before it has looked.
    let (page, _) = Scripted::new(true);
    let mut tab = tab_on(page).with_tabs(true);
    tab.observe(false).unwrap();
    let results = act(&mut tab, moves);
    assert!(!results[0].ok && results[1].skipped, "{results:?}");
}
