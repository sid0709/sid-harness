use super::*;
use crate::action::{Commit, Entry, Kind, Target};

fn typed(id: &str, text: &str) -> Action {
    Action::new(id, Kind::Type { text: text.into(), secret: false, vault: None })
}

/// An entry of the fill `of`, for the textbox `name`.
fn entry(of: &str, at: usize, name: &str) -> Action {
    let mut action = typed(&format!("{of}e{at}"), "River");
    action.entry = Some(Entry { of: of.into(), ..Default::default() });
    action.target = Some(Target { id: at as u32, role: "textbox".into(), name: name.into(), ..Default::default() });
    action
}

fn plan() -> Vec<Action> {
    vec![typed("s1a1", "x"), entry("s1a2", 1, "City"), entry("s1a2", 2, "Street"), entry("s1a3", 1, "Zip"), typed("s1a4", "y")]
}

#[test]
fn the_entries_of_a_fill_are_counted_and_cut_as_the_one_action_they_are() {
    let plan = plan();
    assert_eq!(count(&plan), 4);
    assert_eq!((0..plan.len()).filter(|at| ends_at(&plan, *at)).collect::<Vec<_>>(), [2, 3]);
    // Two actions of the model's are the first typing and the whole of the first fill.
    assert_eq!((end_of(&plan, 1), end_of(&plan, 2), end_of(&plan, 3), end_of(&plan, 9)), (1, 3, 4, 5));
    assert_eq!(phrases(&plan, |action| action.id.clone()), ["s1a1", "fill \"City\", \"Street\"", "fill \"Zip\"", "s1a4"]);
    let long: Vec<Action> = (1..=30).map(|at| entry("s1a1", at, &format!("Field {at}"))).collect();
    assert_eq!(phrases(&long, |action| action.id.clone()), ["fill \"Field 1\", \"Field 2\", \"Field 3\" and 27 more"]);
}

#[test]
fn an_entry_the_person_is_asked_about_leaves_the_others_of_its_fill() {
    let ids = |actions: &[Action]| actions.iter().map(|action| action.id.clone()).collect::<Vec<_>>();
    let mut planned = plan();
    let held = hold_back(&mut planned, 1);
    assert_eq!((ids(&planned), ids(&held)), (vec!["s1a1".to_string(), "s1a2e2".into()], vec!["s1a2e1".to_string(), "s1a3e1".into(), "s1a4".into()]));
    // An action of its own is held with all that follows it.
    let mut planned = plan();
    planned[0].commit = Commit::Send;
    assert_eq!(hold_back(&mut planned, 0).len(), 5);
    assert!(planned.is_empty());
}

#[test]
fn what_became_of_a_fill_is_one_line_that_names_only_what_the_model_must_know() {
    let mut plan = plan();
    plan[2].target.as_mut().unwrap().section = "Home".into();
    let by_id: HashMap<String, Action> = plan.iter().map(|action| (action.id.clone(), action.clone())).collect();
    let result = |id: &str, ok: bool, proved: bool, says: &str| ActionResult {
        id: id.into(),
        ok,
        proved,
        error: if ok { String::new() } else { says.into() },
        detail: if ok { says.into() } else { String::new() },
        ms: 5,
        ..Default::default()
    };
    let all = told(&[result("s1a1", true, false, "typed"), result("s1a2e1", true, true, ""), result("s1a2e2", true, true, "checked: false → true"), result("s1a4", true, false, "")], &by_id);
    assert_eq!(all.iter().map(|result| result.id.as_str()).collect::<Vec<_>>(), ["s1a1", "s1a2", "s1a4"]);
    assert_eq!((all[1].ok, all[1].proved, all[1].ms, all[1].detail.as_str()), (true, true, 10, "filled in: 2 controls hold what you gave"));
    // One that shows its value another way is no failure, and is told; so is one that does not hold it, with why.
    let mixed = told(&[result("s1a2e1", true, false, "it shows \"RIVER\""), result("s1a2e2", false, false, "it is disabled")], &by_id);
    assert_eq!(mixed[0].error, "1 of 2 controls hold what you gave, and these do not: textbox \"Street\" in \"Home\": it is disabled");
    assert_eq!((mixed[0].ok, mixed[0].proved, mixed[0].detail.as_str()), (false, false, "textbox \"City\": it shows \"RIVER\""));
    // The same reason is told once for all it is true of.
    let taken = told(&[result("s1a2e1", false, false, "the person took the page"), result("s1a2e2", false, false, "the person took the page")], &by_id);
    assert_eq!(taken[0].error, "0 of 2 controls hold what you gave, and these do not: textbox \"City\", textbox \"Street\" in \"Home\": the person took the page");
    // Told once, it stays the line it is, at a later look too.
    assert_eq!(told(&taken, &by_id), taken);
    // Another reason stands by itself, and one control is one.
    let apart = told(&[result("s1a2e1", false, false, "it is disabled"), result("s1a2e2", false, false, "the person took the page")], &by_id);
    assert_eq!(apart[0].error, "0 of 2 controls hold what you gave, and these do not: textbox \"City\": it is disabled; textbox \"Street\" in \"Home\": the person took the page");
    let one = told(&[result("s1a3e1", true, false, "it shows \"0\"")], &by_id);
    assert_eq!(one[0].detail, "filled in: 1 control holds what you gave; textbox \"Zip\": it shows \"0\"");
    // Skipped is a fill none of whose controls was reached.
    let skipped = |second: bool| {
        let mut results = [result("s1a2e1", false, false, "not reached"), result("s1a2e2", false, false, "not reached")];
        (results[0].skipped, results[1].skipped) = (true, second);
        told(&results, &by_id)[0].skipped
    };
    assert!(skipped(true) && !skipped(false));
}

/// A control is named as the map names it, else as the model did, with the part of the page it said.
#[test]
fn a_control_not_found_yet_is_named_in_the_models_words() {
    let mut action = entry("s1a1", 1, "City");
    assert_eq!(control_of(&action), "textbox \"City\"");
    action.target = None;
    action.label = "Town".into();
    assert_eq!(control_of(&action), "\"Town\"");
    action.within = "Home".into();
    assert_eq!(control_of(&action), "\"Town\" in \"Home\"");
}
