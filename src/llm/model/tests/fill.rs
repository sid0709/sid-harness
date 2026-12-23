//! A `fill`: the ways a model writes its entries, and what each comes to on the control it names.

use super::*;
use crate::action::Entry;

/// A form of a control of each kind, in the order of a page.
fn form() -> PageMap {
    let node = |id: u32, role: &str, name: &str, kind: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), kind: kind.into(), depth, x: 10.0, y: 40.0 * id as f64, w: 100.0, h: 20.0, ..Default::default() };
    PageMap {
        nodes: vec![
            node(1, "heading", "Booking", "", 0),
            node(2, "text", "Tell us about the trip", "", 0),
            node(3, "textbox", "First name *", "text", 0),
            node(4, "textbox", "Password", "password", 0),
            node(5, "spinbutton", "Guests", "number", 0),
            node(6, "combobox", "Month", "", 0),
            node(7, "option", "March", "", 1),
            node(8, "option", "April", "", 1),
            node(9, "checkbox", "Late arrival", "checkbox", 0),
            node(10, "radiogroup", "Parking", "", 0),
            node(11, "radio", "Yes", "radio", 1),
            node(12, "radio", "No", "radio", 1),
            node(13, "button", "Room type", "", 0),
            node(14, "button", "Ticket", "file", 0),
            node(15, "listbox", "Meals", "", 0),
            node(16, "link", "Terms", "", 0),
            node(17, "button", "First name", "", 0),
        ],
    }
}

fn checked(json: &str) -> (Vec<Action>, Vec<String>) {
    let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() };
    let written = parse_reply(&format!(r#"{{"status":"working","message":"","actions":{json}}}"#)).unwrap().actions;
    check_actions(3, written, &vp, 30, &[], Some(&form()), &NoResolver)
}

/// What each action does to which control, as short words to compare.
fn told(actions: &[Action]) -> Vec<String> {
    actions
        .iter()
        .map(|action| {
            let what = match &action.kind {
                Kind::Type { vault: Some(key), .. } => format!("vault {key}"),
                Kind::Type { text, secret, .. } => format!("type {text:?}{}", if *secret { " secret" } else { "" }),
                Kind::Choose { option, .. } => format!("choose {option:?}"),
                Kind::Click { .. } => format!("set {}", action.entry.as_ref().and_then(|entry| entry.on).unwrap()),
                Kind::Upload { resource, .. } => format!("attach {resource:?}"),
                other => format!("{other:?}"),
            };
            format!("{} [{}] {what}", action.id, action.target.as_ref().map_or(0, |target| target.id))
        })
        .collect()
}

#[test]
fn an_entry_is_the_single_action_its_control_takes() {
    let (actions, dropped) = checked(
        r#"[{"kind":"fill","entries":[
            {"target":3,"value":"River"},{"target":4,"value":"hush"},{"target":5,"value":3},{"target":6,"value":"March"},
            {"target":9,"value":true},{"target":11,"value":true},{"target":13,"value":"Garden"},{"target":14,"value":"ticket.pdf"},
            {"target":15,"value":["Bread","Soup"]},{"target":3,"value":""}],"check":null}]"#,
    );
    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(
        told(&actions),
        [
            "s3a1e1 [3] type \"River\"",
            // What goes into a password box is a secret, said or not.
            "s3a1e2 [4] type \"hush\" secret",
            "s3a1e3 [5] type \"3\"",
            "s3a1e4 [6] choose \"March\"",
            "s3a1e5 [9] set true",
            "s3a1e6 [11] set true",
            "s3a1e7 [13] choose \"Garden\"",
            "s3a1e8 [14] attach \"ticket.pdf\"",
            "s3a1e9.1 [15] choose \"Bread\"",
            "s3a1e9.2 [15] choose \"Soup\"",
            // Nothing to type is an empty field, not the keys that empty whichever box has the keyboard.
            "s3a1e10 [3] type \"\"",
        ]
    );
    assert!(actions.iter().all(|action| action.entry.as_ref().is_some_and(|entry| entry.of == "s3a1") && action.check.is_empty()));
    assert_eq!(actions[4].label, "Late arrival", "an entry is called what its control is");
}

#[test]
fn a_list_of_entries_is_read_however_it_was_written() {
    let wanted = ["s3a1e1 [3] type \"River\"", "s3a1e2 [5] type \"3\""];
    for entries in [
        r#""entries":[{"target":"3","value":"River"},{"target":"[5]","value":3}]"#,
        r#""fields":[{"id":3,"text":"River"},{"node":"spinbutton[5]","value":"3"}]"#,
        r#""entries":[{"control":3.0,"value":"River"},{"label":"Guests","value":3}]"#,
        r#""entries":[{"target":"First name","value":"River"},{"name":"Guests","value":3}]"#,
        r#""entries":[[3,"River"],["Guests",3]]"#,
        r#""entries":{"3":"River","Guests":3}"#,
        r#""values":[{"3":"River"},{"[5]":3}]"#,
        r#""entries":"[{\"target\":3,\"value\":\"River\"},{\"target\":5,\"value\":3}]""#,
        r#""entries":[{"target":3,"label":"First name","in":null,"value":"River","vault":null,"secret":null,"commit":null},{"target":5,"value":["3"]}]"#,
    ] {
        let (actions, dropped) = checked(&format!(r#"[{{"kind":"fill",{entries}}}]"#));
        assert!(dropped.is_empty(), "{entries}: {dropped:?}");
        assert_eq!(told(&actions), wanted, "{entries}");
    }
    // One control needs no list, whatever its value is written under.
    for one in [r#""target":"6","value":"March""#, r#""target":6,"option":"March""#, r#""label":"Month","text":"March""#, r#""entries":{"target":6,"value":"March"}"#, r#""target":7,"value":true"#] {
        let (actions, dropped) = checked(&format!(r#"[{{"kind":"fill",{one}}}]"#));
        assert!(dropped.is_empty(), "{one}: {dropped:?}");
        assert_eq!(told(&actions), ["s3a1e1 [6] choose \"March\""], "{one}");
    }
}

#[test]
fn a_state_is_a_yes_or_a_no_and_any_other_word_on_one_of_several_is_an_option() {
    let one = |target: u32, value: &str| {
        let (actions, dropped) = checked(&format!(r#"[{{"kind":"fill","entries":[{{"target":{target},"value":{value}}}]}}]"#));
        told(&actions).pop().or(dropped.first().cloned()).unwrap()
    };
    for (value, state) in [("true", "true"), ("\"yes\"", "true"), ("\"on\"", "true"), ("1", "true"), ("\"Late arrival\"", "true"), ("false", "false"), ("\"No\"", "false"), ("0", "false")] {
        assert_eq!(one(9, value), format!("s3a1e1 [9] set {state}"), "{value}");
    }
    assert!(one(9, "\"perhaps\"").contains("its value is true or false"), "{}", one(9, "\"perhaps\""));
    // The radio named, by its state or by its own name; and another of its group, by that one's name.
    assert_eq!(one(12, "\"no\""), "s3a1e1 [12] set true");
    assert_eq!(one(11, "\"No\""), "s3a1e1 [11] choose \"No\"");
    assert_eq!(one(10, "\"Yes\""), "s3a1e1 [10] choose \"Yes\"");
    assert_eq!(one(13, "true"), "s3a1e1 [13] set true");
    assert_eq!(one(13, "1"), "s3a1e1 [13] choose \"1\"");
    assert_eq!([one(11, "\"true\""), one(11, "\"false\"")], ["s3a1e1 [11] set true", "s3a1e1 [11] set false"]);
}

#[test]
fn an_entry_that_cannot_be_read_is_told_and_holds_nothing_else_up() {
    let (actions, dropped) = checked(
        r#"[{"kind":"fill","entries":[
            {"target":99,"value":"x"},{"value":"x"},7,{"target":3},{"target":3,"value":true},{"target":6,"value":true},{"target":2,"value":"x"},
            {"target":16,"value":true},{"target":17,"value":true,"commit":"send"},{"target":14,"value":false},{"target":5,"value":"2"}]}]"#,
    );
    assert_eq!(told(&actions), ["s3a1e11 [5] type \"2\""]);
    assert_eq!(dropped.len(), 10, "one word for each: {dropped:#?}");
    for (said, why) in dropped.iter().zip(["no node [99]", "names no control", "cannot be read", "no value", "takes text", "one of its options", "text", "click on it", "of its own", "takes a file"]) {
        assert!(said.starts_with("action 1 (fill), entry ") && said.contains(why), "{said} should say {why}");
    }
    // An action that cannot go out where it stands is told of once, however many controls it names.
    let (actions, dropped) = checked(r#"[{"kind":"close_tab"},{"kind":"fill","entries":[{"target":3,"value":"a"},{"target":5,"value":"b"}]}]"#);
    assert_eq!((actions.len(), dropped.len()), (1, 1), "{dropped:?}");
}

/// What an entry is written with that says nothing (a null, an empty name) is passed over, and what cannot be meant is not guessed at.
#[test]
fn what_an_entry_leaves_empty_is_passed_over() {
    let one = |entry: &str| {
        let (actions, dropped) = checked(&format!(r#"[{{"kind":"fill","entries":[{entry}]}}]"#));
        actions.first().map(|action| format!("{} as {:?}", told(&actions)[0], action.label)).or(dropped.first().cloned()).unwrap()
    };
    assert_eq!(one(r#"{"id":null,"target":5,"value":null,"text":"3"}"#), "s3a1e1 [5] type \"3\" as \"Guests\"");
    assert_eq!(one(r#"{"target":3,"label":"","value":"River"}"#), "s3a1e1 [3] type \"River\" as \"First name *\"");
    assert_eq!(one(r#"{"3":"River"}"#), "s3a1e1 [3] type \"River\" as \"First name *\"", "the number is no label");
    assert_eq!(one(r#"{"target":3,"vault":" ","value":"River"}"#), "s3a1e1 [3] type \"River\" as \"First name *\"");
    assert_eq!(one(r#"{"label":"Guests","value":3,"why":"two adults and a child"}"#), "s3a1e1 [5] type \"3\" as \"Guests\"");
    assert_eq!(one(r#"{"target":"Guest 1 [5]","value":"x"}"#), "s3a1e1 [0] type \"x\" as \"Guest 1 [5]\"", "a label with a number of its own names no node");
    for (entry, why) in [
        (r#"{"target":" ","value":"x"}"#, "entry 1: it names no control"),
        (r#"{"target":3.5,"value":"x"}"#, "names no control"),
        (r#"{"4":"River","5":"3"}"#, "cannot be read"),
        (r#"[3,"River","Lake"]"#, "cannot be read"),
        (r#"[{"target":3},"River"]"#, "cannot be read"),
        (r#"{"target":2,"value":"x"}"#, "not a control that holds a value"),
        (r#"{"target":7,"value":false}"#, "[7] is an option: name the one to choose instead"),
        (r#"{"target":14,"value":" "}"#, "it takes a file"),
    ] {
        assert!(one(entry).starts_with("action 1 (fill), entry 1") && one(entry).contains(why), "{entry}: {}", one(entry));
    }
    let written = parse_reply(r#"{"status":"working","message":"","actions":[{"kind":"click","target":"the button"}]}"#).unwrap_err().to_string();
    assert!(written.contains("is not the number of a node"), "{written}");
}

/// A file goes to the control that takes one, to a button that opens the chooser, and to a control that is still to come.
#[test]
fn a_file_is_attached_wherever_the_page_takes_it() {
    let (actions, dropped) = checked(r#"[{"kind":"fill","entries":[{"target":14,"file":"ticket.pdf"},{"target":13,"resource":"plan.pdf"},{"label":"Cover letter","file":"letter.pdf"}]}]"#);
    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(told(&actions), ["s3a1e1 [14] attach \"ticket.pdf\"", "s3a1e2 [13] attach \"plan.pdf\"", "s3a1e3 [0] attach \"letter.pdf\""]);
}

/// An option named itself is chosen on the list it belongs to, however deep it stands there; one of no list is pressed.
#[test]
fn an_option_is_chosen_on_its_own_list() {
    let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, w: 90.0, h: 9.0, y: 10.0 * f64::from(id), ..Default::default() };
    let page = PageMap {
        nodes: vec![
            node(1, "listbox", "Drinks", 0),
            node(2, "option", "Tea", 1),
            node(3, "listbox", "Meals", 0),
            node(4, "group", "Meat", 1),
            node(5, "option", "Beef", 2),
            node(6, "group", "Fish", 1),
            node(7, "option", "Cod", 2),
            node(8, "region", "Offers", 0),
            node(9, "option", "Today's", 1),
        ],
    };
    let vp = Viewport { width: 800, height: 600, ..Default::default() };
    let chosen = |target: u32| {
        let written = vec![raw(&format!(r#"{{"kind":"fill","entries":[{{"target":{target},"value":true}}]}}"#))];
        told(&check_actions(1, written, &vp, 9, &[], Some(&page), &NoResolver).0)
    };
    assert_eq!([chosen(2), chosen(7), chosen(9)], [["s1a1e1 [1] choose \"Tea\""], ["s1a1e1 [3] choose \"Cod\""], ["s1a1e1 [9] set true"]]);
}

#[test]
fn a_fill_counts_as_one_action_however_long_it_is() {
    let vp = Viewport { width: 800, height: 600, ..Default::default() };
    let entries = vec![r#"{"target":3,"value":"x"}"#; 40].join(",");
    let written = vec![raw(&format!(r#"{{"kind":"fill","entries":[{entries}]}}"#)), raw(r#"{"kind":"click","target":16}"#), raw(r#"{"kind":"click","target":16}"#)];
    let (actions, dropped) = check_actions(1, written, &vp, 2, &[], Some(&form()), &NoResolver);
    assert_eq!(actions.len(), 41);
    assert_eq!(dropped, ["action 3 (click): only 2 actions run per step"]);
}

#[test]
fn a_control_named_by_its_label_is_a_field_first_and_waited_for_when_it_is_not_there() {
    let (actions, _) = checked(r#"[{"kind":"fill","entries":[{"label":"First name","value":"River"},{"label":"State","value":"Texas"},{"label":"Newsletter","value":true}]}]"#);
    assert_eq!(told(&actions), ["s3a1e1 [3] type \"River\"", "s3a1e2 [0] type \"Texas\"", "s3a1e3 [0] set true"], "the field, not the button beside it that has its name");
    assert_eq!(actions.iter().map(|action| action.deferred).collect::<Vec<_>>(), [false, true, true]);
    // Behind an action that may bring another control of that name, none is taken for it ahead of time.
    let (actions, _) = checked(r#"[{"kind":"click","target":13},{"kind":"fill","entries":[{"label":"First name","value":"River"}]}]"#);
    assert!(actions[1].deferred && actions[1].target.is_none());
}

/// What an answer types as secret: what it calls one, and all that goes into a password box, however the box is named.
#[test]
fn a_secret_is_what_is_called_one_and_what_a_password_box_takes() {
    let secrets = |json: &str| {
        let mut actions = parse_reply(&format!(r#"{{"status":"working","message":"","actions":{json}}}"#)).unwrap().actions;
        super::super::secrets(&mut actions, Some(&form()))
    };
    for (json, found) in [
        (r#"[{"kind":"fill","entries":[{"target":3,"value":"River"},{"target":4,"value":"hush"},{"target":5,"value":3}]}]"#, vec!["hush"]),
        (r#"[{"kind":"fill","entries":[{"label":"Password","value":"hush"},{"label":"First name","value":"River"}]}]"#, vec!["hush"]),
        (r#"[{"kind":"fill","entries":[{"target":3,"value":"River","secret":true},{"target":5,"value":3,"secret":true},{"target":4,"value":""}]}]"#, vec!["River", "3"]),
        (r#"[{"kind":"fill","target":4,"text":"hush"},{"kind":"fill","entries":[{"target":4,"value":"[private]"}]}]"#, vec!["hush"]),
        (r#"[{"kind":"type","target":4,"text":"hush"},{"kind":"type","text":"1234","secret":true},{"kind":"type","text":"River"},{"kind":"type","target":3,"text":"River"}]"#, vec!["hush", "1234"]),
        (r#"[{"kind":"click","target":4},{"kind":"fill","entries":[{"target":99,"value":"x"},{"value":"x"}]}]"#, vec![]),
    ] {
        assert_eq!(secrets(json), found, "{json}");
    }
    let mut unmapped = parse_reply(r#"{"status":"working","message":"","actions":[{"kind":"fill","entries":[{"target":4,"value":"hush"},{"target":5,"value":"3","secret":true}]}]}"#).unwrap().actions;
    assert_eq!(super::super::secrets(&mut unmapped, None), ["3"]);
}

/// The history shows `[private]` for a secret: written back as a value, it is not typed as one.
#[test]
fn what_stands_for_a_secret_is_not_typed_in_its_place() {
    for written in [r#"{"kind":"fill","entries":[{"target":4,"value":"[private]"}]}"#, r#"{"kind":"type","text":"[private]","secret":true}"#] {
        let (actions, dropped) = checked(&format!("[{written}]"));
        assert!(actions.is_empty() && dropped[0].contains("give the value itself"), "{written}: {dropped:?}");
    }
}

#[test]
fn a_box_that_agrees_in_the_persons_name_says_so_and_a_secret_is_in_no_check() {
    let (actions, dropped) = checked(r#"[{"kind":"fill","entries":[{"target":9,"value":true,"commit":"attest"},{"target":3,"vault":"national_id","value":null}],"check":"[3] value=\"12-34\""}]"#);
    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(told(&actions), ["s3a1e1 [9] set true", "s3a1e2 [3] vault national_id"]);
    assert_eq!(actions[0].commit, Commit::Attest);
    assert!(actions[1].check.is_empty(), "no claim on what a private detail reads");
    // What the model expects of the whole is judged once all of it is in.
    let (actions, _) = checked(r#"[{"kind":"fill","entries":[{"target":3,"value":"River"},{"target":5,"value":"2"}],"check":"the price shows"}]"#);
    assert_eq!(actions.iter().map(|action| action.check.as_str()).collect::<Vec<_>>(), ["", "the price shows"]);
    // That one of its controls holds what it is given is what the browser reads back anyway: nobody is asked.
    let (actions, _) = checked(r#"[{"kind":"fill","entries":[{"target":3,"value":"River"},{"target":5,"value":"2"}],"check":"[3] value=\"River\""}]"#);
    assert_eq!(actions.iter().map(|action| action.check.as_str()).collect::<Vec<_>>(), ["", ""]);
    assert_eq!(actions[1].entry, Some(Entry { of: "s3a1".into(), ..Default::default() }));
    // One that says something of another control than its own is asked, and so is one of a control that another fill fills; one that
    // would tell what a password box is to hold is not.
    let check = |fills: &str| checked(&format!("[{fills}]")).0.pop().unwrap().check;
    assert_eq!(check(r#"{"kind":"fill","entries":[{"target":3,"value":"River"}],"check":"[5] value=\"2\""}"#), "[spinbutton \"Guests\"] value=\"2\"");
    assert_eq!(check(r#"{"kind":"fill","entries":[{"target":3,"value":"River"}]},{"kind":"fill","entries":[{"target":5,"value":"2"}],"check":"[3] value=\"River\""}"#), "[textbox \"First name *\"] value=\"River\"");
    assert_eq!(check(r#"{"kind":"fill","entries":[{"target":4,"value":"hush"}],"check":"the page greets hush"}"#), "");
    assert_eq!(check(r#"{"kind":"fill","entries":[{"target":4,"value":"hush"}],"check":"the page greets them"}"#), "the page greets them");
}
