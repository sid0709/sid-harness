use super::*;

fn click(id: &str, check: &str) -> Action {
    let mut a = Action::new(id, Kind::Click { x: 1.0, y: 2.0, modifiers: String::new() });
    a.check = check.to_string();
    a
}

#[test]
fn a_plan_splits_at_checks_scrolls_and_the_limit() {
    let scroll = Action::new("s", Kind::Scroll { x: None, y: None, dx: 0.0, dy: 500.0, to: None, node: None });
    let plan = vec![click("a", ""), click("b", "the box is ticked"), click("c", ""), scroll, click("d", ""), click("e", ""), click("f", "")];
    let batches = split_plan(plan, 2, false);
    let ids: Vec<Vec<&str>> = batches.iter().map(|b| b.actions.iter().map(|a| a.id.as_str()).collect()).collect();
    assert_eq!(ids, vec![vec!["a", "b"], vec!["c"], vec!["s"], vec!["d", "e"], vec!["f"]]);
    assert_eq!(batches[0].expect, "the box is ticked");
    assert_eq!(batches[1].expect, "");
}

#[test]
fn several_fields_filled_on_one_screen_are_checked_once() {
    let typed = |id: &str, check: &str| {
        let mut a = Action::new(id, Kind::Type { text: "x".into(), secret: false, vault: None });
        a.check = check.to_string();
        a
    };
    let scroll = Action::new("s", Kind::Scroll { x: None, y: None, dx: 0.0, dy: 500.0, to: None, node: None });
    let plan = vec![click("c1", ""), typed("t1", "Name shows x"), click("c2", ""), typed("t2", "Email shows x"), scroll, click("c3", "the box is ticked")];
    let batches = split_plan_for_checks(plan, 2, true);
    let ids: Vec<Vec<&str>> = batches.iter().map(|b| b.actions.iter().map(|a| a.id.as_str()).collect()).collect();
    assert_eq!(ids, vec![vec!["c1", "t1", "c2", "t2"], vec!["s"], vec!["c3"]]);
    assert_eq!(batches[0].expect, format!("{COMBINED_CHECK_PREFIX}Name shows x; Email shows x"));
    // One field only: cut as usual, at the limit.
    assert_eq!(split_plan_for_checks(vec![click("c1", ""), typed("t1", ""), click("c2", "")], 2, true).len(), 2);
}

fn committing(id: &str, commit: Commit, check: &str) -> Action {
    let mut a = click(id, check);
    a.commit = commit;
    a
}

fn chose(id: &str, check: &str) -> Action {
    let mut a = Action::new(id, Kind::Choose { option: "No".into(), hint: String::new() });
    a.check = check.to_string();
    a
}

#[test]
fn the_dropdowns_of_a_screen_run_as_one_batch_with_one_check_and_the_list_that_opens_is_not_checked() {
    // Two dropdowns, each a click that opens its list and the choice in it, then the click that goes on.
    let plan = vec![
        click("o1", "the options open"),
        chose("c1", "[33] shows No"),
        click("o2", "the options open"),
        chose("c2", "[38] shows Yes"),
        committing("go", Commit::Next, "the next step opens"),
    ];
    let batches = split_plan_for_checks(plan, 6, true);
    assert_eq!(ids_of(&batches), vec![vec!["o1", "c1", "o2", "c2"], vec!["go"]]);
    assert_eq!(batches[0].expect, format!("{COMBINED_CHECK_PREFIX}[33] shows No; [38] shows Yes"));
    // One dropdown only: still one batch, checked by what it shows and not by the list that opened.
    let one = split_plan_for_checks(vec![click("o1", "the options open"), chose("c1", "[33] shows No"), committing("go", Commit::Next, "the next step opens")], 6, true);
    assert_eq!(ids_of(&one), vec![vec!["o1", "c1"], vec!["go"]]);
    assert_eq!(one[0].expect, "[33] shows No");
}

fn typing(id: &str, check: &str) -> Action {
    let mut a = Action::new(id, Kind::Type { text: "x".into(), secret: true, vault: None });
    a.check = check.to_string();
    a
}

fn ids_of(batches: &[Batch]) -> Vec<Vec<&str>> {
    batches.iter().map(|b| b.actions.iter().map(|a| a.id.as_str()).collect()).collect()
}

#[test]
fn a_click_that_commits_goes_out_in_a_batch_of_its_own_after_the_check_of_what_came_before() {
    // The recorded plan: six fields, each with its check, and the click that sends, all in one batch.
    let mut plan: Vec<Action> = (1..=6).flat_map(|n| [click(&format!("c{n}"), &format!("[box {n}] focused")), typing(&format!("t{n}"), &format!("[box {n}] value=\"x\""))]).collect();
    plan.push(committing("send", Commit::Send, "exists \"Thank you\""));
    let batches = split_plan_for_checks(plan, 6, true);
    let ids = ids_of(&batches);
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_eq!(ids[0].len(), 12);
    assert_eq!(ids[1], vec!["send"]);
    assert!(batches[0].expect.starts_with(COMBINED_CHECK_PREFIX) && !batches[0].expect.contains("Thank you"), "{}", batches[0].expect);
    assert_eq!(batches[1].expect, "exists \"Thank you\"");
}

#[test]
fn every_kind_of_commit_ends_the_batch_before_it_and_after_it() {
    for commit in [Commit::Send, Commit::Pay, Commit::Post, Commit::Delete, Commit::CreateAccount, Commit::Attest, Commit::Next] {
        // Actions with no check before it: the batch that holds them has no check, so the plan stops there
        // and the model looks, rather than the click going out with them.
        let plan = vec![click("a", ""), click("b", ""), committing("go", commit, "the next page"), click("after", "")];
        let batches = split_plan(plan.clone(), 0, false);
        assert_eq!(ids_of(&batches), vec![vec!["a", "b"], vec!["go"], vec!["after"]], "{commit:?}");
        assert_eq!(batches[0].expect, "", "{commit:?}");
        assert_eq!(batches[1].expect, "the next page");
        let checked = split_plan_for_checks(plan, 0, true);
        assert_eq!(ids_of(&checked), vec![vec!["a", "b"], vec!["go"], vec!["after"]], "{commit:?}");
    }
    // An ordinary click is no commit: the plan is cut as it was.
    let plain = vec![click("a", ""), committing("go", Commit::None, ""), click("b", "ticked")];
    assert_eq!(ids_of(&split_plan(plain, 0, false)), vec![vec!["a", "go", "b"]]);
}

#[test]
fn a_commit_first_in_the_plan_is_not_preceded_by_an_empty_batch_and_one_with_checked_fields_before_it_keeps_their_check() {
    let alone = vec![committing("go", Commit::Send, "sent"), click("x", "")];
    assert_eq!(ids_of(&split_plan_for_checks(alone, 6, true)), vec![vec!["go"], vec!["x"]]);
    // Two fields checked one by one, then the commit: each check ends its batch, and the commit has its own.
    let plan = vec![click("c1", ""), typing("t1", "name shows x"), typing("t2", "email shows x"), committing("go", Commit::Send, "sent")];
    let batches = split_plan(plan, 6, false);
    assert_eq!(ids_of(&batches), vec![vec!["c1", "t1"], vec!["t2"], vec!["go"]]);
    assert_eq!((batches[0].expect.as_str(), batches[1].expect.as_str(), batches[2].expect.as_str()), ("name shows x", "email shows x", "sent"));
}

#[test]
fn a_combined_check_leaves_out_that_a_box_was_focused_since_the_next_click_ends_it() {
    let mut plan = Vec::new();
    for n in 1..=3 {
        plan.push(click(&format!("c{n}"), &format!("[textbox \"\" #{n}] focused")));
        plan.push(typing(&format!("t{n}"), &format!("[textbox \"\" #{n}] value=\"x\"")));
    }
    let batches = split_plan_for_checks(plan, 6, true);
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].expect, format!("{COMBINED_CHECK_PREFIX}[textbox \"\" #1] value=\"x\"; [textbox \"\" #2] value=\"x\"; [textbox \"\" #3] value=\"x\""));
    // In the model's own words the harness does not read what a check is about: they are all kept, and the checker is told
    // not to count a claim about the keyboard when several things are expected together (`verify::look`).
    let words = vec![click("c1", "the Name box is focused"), typing("t1", "Name shows x"), click("c2", "Focus is in the Email box"), typing("t2", "Email shows x")];
    assert_eq!(split_plan_for_checks(words, 6, true)[0].expect, format!("{COMBINED_CHECK_PREFIX}the Name box is focused; Name shows x; Focus is in the Email box; Email shows x"));
    // Only focus checks: the typing after each click is its check, so nothing cuts the plan, and it goes out whole.
    let only = vec![click("c1", "[textbox \"A\"] focused"), typing("t1", ""), click("c2", "[textbox \"B\"] focused"), typing("t2", "")];
    assert_eq!(ids_of(&split_plan_for_checks(only, 6, true)), vec![vec!["c1", "t1", "c2", "t2"]]);
}

#[test]
fn a_click_that_only_gives_a_box_the_keyboard_goes_out_with_the_typing_after_it() {
    // The recorded plan: one required box clicked with a check that it is focused, then the number typed.
    let plan = vec![click("c1", "[textbox \"Cellular Number\"] focused"), typing("t1", "[textbox \"Cellular Number\"] value~=\"555-0100\"")];
    let batches = split_plan_for_checks(plan, 6, true);
    assert_eq!(ids_of(&batches), vec![vec!["c1", "t1"]]);
    assert_eq!(batches[0].expect, "[textbox \"Cellular Number\"] value~=\"555-0100\"");
    // Keys go to the box the same way: what it holds is selected, then typed over.
    let keys = vec![click("c1", "[textbox \"A\"] focused"), Action::new("k1", Kind::Key { keys: "Control+a".into() }), typing("t1", "[textbox \"A\"] value=\"x\"")];
    assert_eq!(ids_of(&split_plan_for_checks(keys, 6, true)), vec![vec!["c1", "k1", "t1"]]);
    // A click whose check says something else is to happen keeps it: the plan is cut there, and the screen looked at.
    let opens = vec![click("c1", "the search panel opens"), typing("t1", "")];
    assert_eq!(ids_of(&split_plan_for_checks(opens, 6, true)), vec![vec!["c1"], vec!["t1"]]);
}

#[test]
fn labels_agree_on_their_words() {
    assert!(labels_agree("First name *", "first name"));
    assert!(labels_agree("Email", "Email address"));
    assert!(!labels_agree("Email", "Emailing"));
    assert!(!labels_agree("A", "A"));
}

#[test]
fn labels_overlap_when_they_share_a_word_or_one_holds_the_other() {
    assert!(labels_overlap("the search box", "Search"));
    assert!(labels_overlap("Job Title", "Job Title *"));
    assert!(labels_overlap("Continue", "Save and Continue"));
    assert!(!labels_overlap("Role Description", "Add Another"));
    // A word is a word: "Add" is not in "Address".
    assert!(!labels_overlap("Add", "Address"));
    // Nothing to compare agrees; a script with no spaces is compared by its text.
    assert!(labels_overlap("", "Anything"));
    assert!(!labels_overlap("姓名", "电话"));
    assert!(labels_overlap("姓名", "姓名（必填）"));
}

#[test]
fn a_batch_the_browser_proves_needs_no_check_and_one_of_clicks_and_typing_does() {
    let click = |id: &str| Action::new(id, Kind::Click { x: 1.0, y: 2.0, modifiers: String::new() });
    let choose = |id: &str| Action::new(id, Kind::Choose { option: "Mobile".into(), hint: String::new() });
    let typed = |id: &str| Action::new(id, Kind::Type { text: "hi".into(), secret: false, vault: None });
    let scroll = Action::new("s", Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(400.0), node: None });
    assert!(batch_proves_itself(&[scroll.clone()]), "a scroll is measured");
    assert!(batch_proves_itself(&[click("a"), choose("b")]), "the click that opens the list is proved by the pick in it");
    assert!(batch_proves_itself(&[click("a"), choose("b"), scroll.clone()]));
    assert!(!batch_proves_itself(&[click("a")]), "a click on its own says nothing of the page");
    assert!(!batch_proves_itself(&[typed("a"), choose("b")]), "typing is checked by the map, not proved by itself");
    let mut commit = click("c");
    commit.commit = Commit::Next;
    assert!(!batch_proves_itself(&[commit, choose("b")]), "a click that commits is never taken as the opening of a list");
    assert!(!batch_proves_itself(&[Action::new("r", Kind::Read)]), "a read is for the model to read");
    assert!(!batch_proves_itself(&[]));
    assert!(choose("b").kind.needs_proof() && !scroll.kind.needs_proof());
}

#[test]
fn a_click_that_commits_is_told_to_the_browser_and_other_harness_fields_are_not() {
    let mut a = Action::new("1", Kind::Click { x: 3.0, y: 4.0, modifiers: String::new() });
    a.commits = true;
    a.commit = Commit::Next;
    assert_eq!(serde_json::to_string(&a).unwrap(), r#"{"id":"1","kind":"click","x":3.0,"y":4.0,"commits":true}"#);
}

#[test]
fn an_action_serializes_flat_without_harness_fields() {
    let mut a = Action::new("1", Kind::Type { text: "hi".into(), secret: false, vault: None });
    a.label = "First name".into();
    a.check = "shows hi".into();
    let json = serde_json::to_string(&a).unwrap();
    assert_eq!(json, r#"{"id":"1","kind":"type","text":"hi"}"#);
    let back: Action = serde_json::from_str(r#"{"id":"2","kind":"click","x":3,"y":4,"label":"Send","commit":"send"}"#).unwrap();
    assert_eq!(back.point(), Some(Point { x: 3.0, y: 4.0 }));
    assert_eq!(back.commit, Commit::Send);
    assert_eq!(back.label, "Send");
}

#[test]
fn each_screen_of_a_form_is_filled_as_one_batch_with_one_check_and_the_commit_comes_last() {
    let scroll = Action::new("s", Kind::Scroll { x: None, y: None, dx: 0.0, dy: 600.0, to: None, node: None });
    let typed = |id: &str, check: &str| {
        let mut a = Action::new(id, Kind::Type { text: "x".into(), secret: false, vault: None });
        a.check = check.to_string();
        a
    };
    // Apple's form, two screens of it: names on the first, the birthday's list and the e-mail on the second.
    let plan = vec![
        click("c1", ""),
        typed("t1", "[1] value~=\"x\""),
        click("c2", ""),
        typed("t2", "[2] value~=\"x\""),
        scroll,
        click("o3", "the options open"),
        chose("c3", "[3] value=\"No\""),
        click("c4", ""),
        typed("t4", "[4] value~=\"x\""),
        committing("go", Commit::Next, "the next step opens"),
    ];
    let batches = split_plan_for_checks(plan, 6, true);
    assert_eq!(ids_of(&batches), vec![vec!["c1", "t1", "c2", "t2"], vec!["s"], vec!["o3", "c3", "c4", "t4"], vec!["go"]]);
    assert_eq!(batches[2].expect, format!("{COMBINED_CHECK_PREFIX}[3] value=\"No\"; [4] value~=\"x\""));
    assert_eq!(batches[3].expect, "the next step opens");
}

#[test]
fn after_an_upload_the_fields_are_checked_one_by_one_as_before() {
    let upload = Action::new("u", Kind::Upload { x: 1.0, y: 2.0, resource: String::new(), file_name: String::new() });
    let plan = vec![
        click("c1", ""),
        chose("t1", "[1] value=\"No\""),
        click("c2", ""),
        chose("t2", "[2] value=\"No\""),
        upload,
        click("c3", ""),
        chose("t3", "[3] value=\"No\""),
        click("c4", ""),
        chose("t4", "[4] value=\"No\""),
    ];
    let batches = split_plan_for_checks(plan, 6, true);
    assert_eq!(ids_of(&batches), vec![vec!["c1", "t1", "c2", "t2"], vec!["u"], vec!["c3", "t3"], vec!["c4", "t4"]]);
}

/// What needs no page in view goes out with a tab action, in one batch: three tabs opened together, a tab closed to go on in another, a
/// read out of sight after either. A check on the tab action is a look of its own, as ever.
#[test]
fn a_tab_action_takes_along_what_needs_no_page() {
    let action = |id: &str, kind: Kind| Action::new(id, kind);
    let open = |id: &str| action(id, Kind::NewTab { url: format!("https://shop.example/{id}"), background: false });
    let read = action("r", Kind::ReadPages { urls: vec!["https://shop.example/terms".into()], extract: vec![] });
    let plan = vec![open("a"), open("b"), action("c", Kind::CloseTab { tab: Some(2) }), action("d", Kind::SwitchTab { tab: 1 }), read];
    for batches in [split_plan(plan.clone(), 0, true), split_plan_for_checks(plan.clone(), 6, true)] {
        assert_eq!(ids_of(&batches), [["a", "b", "c", "d", "r"]]);
        assert!(batches[0].expect.is_empty());
    }
    let mut checked = plan.clone();
    checked[1].check = "exists \"Terms\"".into();
    let batches = split_plan(checked, 0, true);
    assert_eq!(ids_of(&batches), [vec!["a", "b"], vec!["c", "d", "r"]]);
    assert_eq!(batches[0].expect, "exists \"Terms\"");
    // What acts on a page still waits for the page.
    let batches = split_plan(vec![action("s", Kind::SwitchTab { tab: 2 }), click("k", "")], 0, true);
    assert_eq!(ids_of(&batches), [["s"], ["k"]]);
}

#[test]
fn searches_that_go_together_are_one_batch_with_no_check() {
    let search = |id: &str, check: &str| Action { check: check.into(), ..Action::new(id, Kind::Search { query: id.into() }) };
    let batches = split_plan(vec![search("a", "url~=\"q=a\""), search("b", "url~=\"q=b\""), search("c", "")], 6, true);
    assert_eq!(ids_of(&batches), [["a", "b", "c"]]);
    assert!(batches[0].expect.is_empty(), "the tab shows the results of one of them");
    let batches = split_plan(vec![search("a", "url~=\"q=a\"")], 6, true);
    assert_eq!(batches[0].expect, "url~=\"q=a\"");
}
