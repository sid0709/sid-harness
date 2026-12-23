use super::*;
use crate::action::Kind;

fn node(id: u32, role: &str, name: &str, depth: u32, y: f64) -> PageNode {
    PageNode { id, role: role.into(), name: name.into(), depth, x: 100.0, y, w: 40.0, h: 20.0, ..Default::default() }
}

fn click(id: &str) -> Action {
    Action::new(id, Kind::Click { x: 0.0, y: 0.0, modifiers: String::new() })
}

/// Two jobs alike, then an add button; `shift` nodes come before them (the page numbered afresh).
fn jobs(shift: u32, entries: usize) -> PageMap {
    let mut nodes: Vec<PageNode> = (0..shift).map(|i| node(1 + i, "button", "Menu", 0, 10.0 * (1 + i) as f64)).collect();
    for job in 0..entries as u32 {
        let first = 100 + shift + 10 * job;
        nodes.push(node(first, "group", &format!("Work Experience {}", job + 1), 0, 200.0 + 100.0 * job as f64));
        nodes.push(node(first + 1, "checkbox", "I currently work here", 1, 220.0 + 100.0 * job as f64));
        nodes.push(node(first + 2, "button", "Delete", 1, 240.0 + 100.0 * job as f64));
    }
    nodes.push(node(900 + shift, "button", "Add Another", 0, 900.0));
    PageMap { nodes }
}

fn target_on(page: &PageMap, id: u32) -> Target {
    let (at, identity) = page.identity(id).unwrap();
    target_of(&page.nodes[at], &identity)
}

#[test]
fn a_batch_is_bound_to_the_controls_of_the_look_it_runs_on_by_what_they_are_not_by_number() {
    let before = jobs(0, 2);
    let viewport = Viewport { width: 800, height: 600, scroll_y: 100.0, page_width: 800.0, page_height: 1200.0, ..Default::default() };
    // The second job's checkbox, as the plan named it, and the add button.
    let mut actions = vec![click("a"), click("b")];
    actions[0].target = Some(target_on(&before, 111));
    actions[1].target = Some(target_on(&before, 900));
    assert_eq!(actions[0].target.as_ref().unwrap().section, "Work Experience 2");
    // On the map it was made from, nothing moves.
    let mut same = actions.clone();
    bind(&mut same, &before, &viewport).unwrap();
    assert_eq!(same, actions);
    // On a map numbered afresh, with three nodes before them, the numbers and the points follow the controls.
    let after = jobs(3, 2);
    bind(&mut actions, &after, &viewport).unwrap();
    assert_eq!(actions[0].target.as_ref().map(|t| t.id), Some(114));
    assert_eq!(actions[1].target.as_ref().map(|t| t.id), Some(903));
    assert_eq!(actions[1].kind, Kind::Click { x: 120.0, y: 810.0, modifiers: String::new() });
}

#[test]
fn a_control_that_is_gone_or_has_become_several_is_not_guessed() {
    let before = jobs(0, 2);
    let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
    let mut second_job = vec![click("a")];
    second_job[0].target = Some(target_on(&before, 111));
    // A page with only one job has no second job's checkbox, and the first's is not put in its place.
    let gone = bind(&mut second_job, &jobs(0, 1), &viewport).unwrap_err();
    assert_eq!(gone.at, 0);
    assert!(!gone.waits);
    assert_eq!(gone.why, "checkbox \"I currently work here\" in \"Work Experience 2\" is no longer on the page");
    // A control that had no twin and now has two, on a page numbered afresh, is not told from them.
    let one = jobs(0, 1);
    let mut delete = vec![click("a"), click("b")];
    delete[1].target = Some(target_on(&one, 102));
    delete[1].target.as_mut().unwrap().id = 5;
    let many = bind(&mut delete, &jobs(0, 2), &viewport).unwrap_err();
    assert_eq!(many.at, 1);
    assert!(many.why.contains("is now one of 2 controls alike"), "{}", many.why);
}

/// An address group of two unnamed boxes, then two unnamed boxes that stand in no part of the page; `shift` nodes before them.
fn boxes(shift: u32) -> PageMap {
    let mut nodes: Vec<PageNode> = (0..shift).map(|i| node(1 + i, "button", "Menu", 0, 10.0 * (1 + i) as f64)).collect();
    let first = 100 + shift;
    nodes.push(node(first, "group", "Address", 0, 200.0));
    nodes.push(node(first + 1, "textbox", "", 1, 210.0));
    nodes.push(node(first + 2, "textbox", "", 1, 220.0));
    nodes.push(node(first + 3, "textbox", "", 0, 300.0));
    nodes.push(node(first + 4, "textbox", "", 0, 310.0));
    PageMap { nodes }
}

#[test]
fn twins_that_stand_in_no_part_of_the_page_are_told_from_the_ones_that_do() {
    let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
    let before = boxes(0);
    // The last two boxes: the first and the second of those outside every part, not of all four.
    let (third, fourth) = (target_on(&before, 103), target_on(&before, 104));
    assert_eq!((third.section.as_str(), third.nth, fourth.section.as_str(), fourth.nth), ("", 1, "", 2));
    let mut actions = vec![click("a"), click("b")];
    actions[0].target = Some(third);
    actions[1].target = Some(fourth);
    // Numbered afresh, three higher, the numbers follow them and not the address group's boxes.
    bind(&mut actions, &boxes(3), &viewport).unwrap();
    assert_eq!((actions[0].target.as_ref().map(|t| t.id), actions[1].target.as_ref().map(|t| t.id)), (Some(106), Some(107)));
    // A box that had no twin, and a twin that has since taken its number, are not told apart: nothing says which.
    let alone = PageMap { nodes: vec![node(1, "textbox", "Phone", 0, 10.0)] };
    let mut phone = vec![click("a")];
    phone[0].target = Some(target_on(&alone, 1));
    assert_eq!(phone[0].target.as_ref().map(|t| (t.section.as_str(), t.nth)), Some(("", 0)));
    let crowded = PageMap { nodes: vec![node(1, "textbox", "Phone", 0, 10.0), node(2, "textbox", "Phone", 0, 20.0)] };
    let many = bind(&mut phone, &crowded, &viewport).unwrap_err();
    assert!(many.why.contains("is now one of 2 controls alike"), "{}", many.why);
    // On the map the plan was made from, the number is exact: the box it names is the box, twins or not.
    // (A target nothing placed among its twins, as a node of a role the page gives no place to is: a group.)
    let mut same = vec![click("a")];
    same[0].target = Some(Target { id: 2, role: "textbox".into(), name: "Phone".into(), ..Default::default() });
    bind_exact(&mut same, &crowded, &viewport).unwrap();
    assert_eq!(same[0].target.as_ref().map(|t| t.id), Some(2));
    assert!(bind(&mut same, &crowded, &viewport).is_err(), "on a map that may have been rebuilt it is still refused");
}

/// The rows of a list the page draws over itself are words read off the screen: a click names one by its words, or
/// by the beginning of them as a list's item is named, and is aimed at the middle of the words.
#[test]
fn a_row_read_off_the_screen_is_named_by_its_words_and_aimed_at_their_middle() {
    let viewport = Viewport { width: 800, height: 600, scroll_y: 100.0, page_width: 800.0, page_height: 1200.0, ..Default::default() };
    let page = PageMap {
        nodes: vec![
            node(1, "textbox", "How Did You Hear About Us?", 0, 425.0),
            node(2, crate::page::SEEN, "Current or Former Employee", 0, 470.0),
            node(3, crate::page::SEEN, "External Career Site Sources", 0, 505.0),
            node(4, crate::page::SEEN, "Referral", 0, 540.0),
        ],
    };
    assert_eq!(find_by_label(&page, "External Career Site Sources", false, ""), Ok(2));
    assert_eq!(find_by_label(&page, "external career site", false, ""), Ok(2), "the beginning of a row's words names it");
    assert!(find_by_label(&page, "Career Site", false, "").is_err(), "a part of the words from the middle does not");
    let mut named = click("a");
    named.label = "Referral".into();
    named.deferred = true;
    let mut front = vec![named];
    bind(&mut front, &page, &viewport).unwrap();
    assert_eq!(front[0].target.as_ref().map(|t| (t.id, t.role.as_str())), Some((4, "seen")));
    assert_eq!(front[0].kind, Kind::Click { x: 120.0, y: 450.0, modifiers: String::new() });
    // The page drew its things anew, with other numbers: the plan finds the words again.
    let later = PageMap { nodes: vec![node(1, "textbox", "How Did You Hear About Us?", 0, 425.0), node(2, crate::page::SEEN, "Referral", 0, 470.0)] };
    let mut again = vec![click("b")];
    again[0].target = front[0].target.clone();
    bind(&mut again, &later, &viewport).unwrap();
    assert_eq!(again[0].target.as_ref().map(|t| t.id), Some(2));
}

#[test]
fn a_click_named_by_words_is_bound_on_the_look_right_before_it_runs_and_by_its_whole_name() {
    let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
    // A header link of the same name is there already: the click before the named one may open a list, so it is not bound ahead.
    let page = PageMap { nodes: vec![node(1, "link", "Home", 0, 10.0), node(2, "button", "Phone Device Type", 0, 50.0)] };
    let mut opener = click("a");
    opener.target = Some(target_on(&page, 2));
    let mut named = click("b");
    named.label = "Home".into();
    named.deferred = true;
    let mut actions = vec![opener, named.clone()];
    let waits = bind(&mut actions, &page, &viewport).unwrap_err();
    assert_eq!((waits.at, waits.waits), (1, true));
    assert!(actions[1].deferred && actions[1].target.is_none(), "nothing was bound to the link");
    // At the front of a batch, on the look it runs on, it is bound.
    let mut front = vec![named];
    bind(&mut front, &page, &viewport).unwrap();
    assert_eq!(front[0].target.as_ref().map(|t| t.id), Some(1));
    // A control that only begins with the words is another control, but an item of a list is named by a beginning of its words,
    // and a click that commits is named whole.
    let page = PageMap { nodes: vec![node(1, "textbox", "Mobile Phone Number", 0, 10.0), node(2, "button", "Delete account", 0, 20.0), node(3, "option", "Mobile phone", 0, 30.0)] };
    assert_eq!(find_by_label(&page, "Delete", false, ""), Err("no control on the page is named \"Delete\"".to_string()));
    assert_eq!(find_by_label(&page, "Mobile", false, ""), Ok(2));
    assert!(find_by_label(&page, "Mobile", true, "").is_err());
    assert_eq!(find_by_label(&page, "Delete account", true, ""), Ok(1));
}

#[test]
fn a_click_named_by_the_models_words_is_bound_to_the_one_control_of_that_name() {
    let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
    let page = PageMap { nodes: vec![node(1, "listbox", "", 0, 100.0), node(2, "option", "Mobile", 1, 120.0), node(3, "option", "Home", 1, 140.0), node(4, "option", "Work phone", 1, 160.0), node(5, "option", "Work", 1, 180.0)] };
    let mut mobile = click("a");
    mobile.label = "Mobile".into();
    mobile.deferred = true;
    let mut actions = vec![mobile];
    bind(&mut actions, &page, &viewport).unwrap();
    assert_eq!(actions[0].target.as_ref().map(|t| (t.id, t.role.as_str())), Some((2, "option")));
    assert!(!actions[0].deferred);
    assert_eq!(actions[0].kind, Kind::Click { x: 120.0, y: 130.0, modifiers: String::new() });
    // "Work" is the name of one option and begins another's: the exact reading settles it.
    assert_eq!(find_by_label(&page, "Work", false, ""), Ok(4));
    // A name no control has, and a name that fits several with nothing to choose by, are told.
    assert_eq!(find_by_label(&page, "Fax", false, ""), Err("no control on the page is named \"Fax\"".to_string()));
    let twins = PageMap { nodes: vec![node(1, "group", "A", 0, 10.0), node(2, "button", "Delete", 1, 20.0), node(3, "group", "B", 0, 30.0), node(4, "button", "Delete", 1, 40.0)] };
    let why = find_by_label(&twins, "Delete", false, "").unwrap_err();
    assert!(why.contains("is the name of 2 controls: [2] button \"Delete\" in \"A\", [4] button \"Delete\" in \"B\""), "{why}");
    let mut lost = vec![click("a"), click("b")];
    lost[1].label = "Fax".into();
    lost[1].deferred = true;
    let waiting = bind(&mut lost, &page, &viewport).unwrap_err();
    assert_eq!((waiting.at, waiting.waits), (1, true));
}

fn flip_click(page: &PageMap, id: u32, check: &str) -> Action {
    let mut action = click(&format!("a{id}"));
    action.target = Some(target_on(page, id));
    action.check = check.to_string();
    action
}

#[test]
fn a_click_that_would_flip_a_box_away_from_what_the_plan_expects_is_not_sent() {
    let mut page = jobs(0, 2);
    // The first job's box is ticked, the second's is clear.
    page.nodes[1].states = vec!["checked".into()];
    let one = "I currently work here\" in \"Work Experience 1\"";
    let two = "I currently work here\" in \"Work Experience 2\"";
    let mut actions = vec![
        // Ticked, and expected ticked: the click would clear it.
        flip_click(&page, 101, &format!("[checkbox \"{one}] checked")),
        // Clear, and expected clear: the click would tick it.
        flip_click(&page, 111, &format!("[checkbox \"{two}] unchecked")),
        // Clear, and expected ticked: the click does what was meant.
        flip_click(&page, 111, &format!("[checkbox \"{two}] checked")),
        // Ticked, and expected clear: the same.
        flip_click(&page, 101, &format!("[checkbox \"{one}] unchecked")),
        // No expectation, one that names the other job's box, and one of another kind of check.
        flip_click(&page, 111, ""),
        flip_click(&page, 111, &format!("[checkbox \"{one}] unchecked")),
        flip_click(&page, 111, "[checkbox \"I currently work here\" in \"Work Experience 2\"] focused"),
    ];
    // A button is not flipped by a click, whatever it is said to be after it.
    let mut add = click("add");
    add.target = Some(target_on(&page, 900));
    add.check = "[button \"Add Another\"] unchecked".to_string();
    actions.push(add);
    let told = drop_flips(&mut actions, &page);
    assert_eq!(actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["a111", "a101", "a111", "a111", "a111", "add"]);
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].starts_with("a101") && told[0].contains("already checked") && told[0].contains("clear it"), "{}", told[0]);
    assert!(told[1].starts_with("a111") && told[1].contains("already clear") && told[1].contains("tick it"), "{}", told[1]);
}

#[test]
fn a_control_said_to_be_in_a_part_of_the_page_is_found_there_and_waited_for_where_it_is_not_yet() {
    let before = jobs(0, 1);
    let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 1200.0, ..Default::default() };
    let mut later = click("later");
    later.deferred = true;
    later.label = "I currently work here".to_string();
    later.within = "Work Experience 2".to_string();
    let mut add = click("add");
    add.target = Some(target_on(&before, 900));
    // The second job is not on the page yet: the batch is cut before the click that names it.
    let mut batch = vec![add.clone(), later.clone()];
    let failed = bind(&mut batch, &before, &viewport).unwrap_err();
    assert_eq!((failed.at, failed.waits), (1, true));
    assert!(failed.why.contains("Work Experience 2"), "{}", failed.why);
    // Once it is, the same click is bound to the box of that part, though the first job has one alike.
    let after = jobs(0, 2);
    let mut batch = vec![later.clone()];
    bind(&mut batch, &after, &viewport).unwrap();
    assert_eq!(batch[0].target.as_ref().map(|t| t.id), Some(111));
    // A later action in the batch is bound too, when its part is there now.
    let mut now = later.clone();
    now.within = "work experience 1".to_string();
    let mut batch = vec![add, now];
    bind(&mut batch, &after, &viewport).unwrap();
    assert_eq!(batch[1].target.as_ref().map(|t| t.id), Some(101));
    // "Work Experience 2" is not "Work Experience 20".
    assert!(find_by_label(&after, "I currently work here", false, "Work Experience 20").is_err());
    assert_eq!(find_by_label(&after, "I currently work here", false, "Work Experience 2"), Ok(4));
}
