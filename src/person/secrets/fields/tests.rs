//! The words of a private field are in nothing a look says, however short they are, and its box is painted over.

use std::collections::BTreeMap;

use super::*;
use crate::observe::Focus;
use crate::page::{PageMap, SEEN};

const URL: &str = "https://forms.example/renew";

fn holding(values: &[&str]) -> Secrets {
    let secrets = Secrets::default();
    secrets.set(values.iter().enumerate().map(|(n, value)| (format!("detail-{n}"), (*value).to_owned())).collect::<BTreeMap<_, _>>());
    secrets
}

/// A field in the row `row` of the page.
fn field(row: u32, name: &str, value: &str) -> PageNode {
    PageNode { id: row, role: "textbox".into(), kind: "text".into(), name: name.into(), value: value.into(), x: 20.0, y: f64::from(row) * 40.0, w: 200.0, h: 24.0, ..Default::default() }
}

fn look(nodes: Vec<PageNode>) -> Observation {
    Observation { url: format!("{URL}#top"), page: Some(PageMap { nodes }), ..Observation::default() }
}

/// What the look says each node holds once it is scrubbed, and the rows that are painted over.
fn scrubbed(secrets: &Secrets, observation: &mut Observation) -> (Vec<String>, Vec<u32>) {
    let boxes = secrets.scrub(observation);
    let mut rows: Vec<u32> = boxes.iter().map(|place| (place.y / 40.0).round() as u32).collect();
    rows.sort_unstable();
    rows.dedup();
    (observation.page.as_ref().unwrap().nodes.iter().map(|node| node.value.clone()).collect(), rows)
}

#[test]
fn a_field_that_shows_something_private_says_nothing_of_it_however_short_it_is() {
    let secrets = holding(&["7b"]);
    let veiled = |row, name: &str, value: &str| PageNode { veiled: Some(true), ..field(row, name, value) };
    let mut seen = look(vec![veiled(1, "Flat", "7b"), field(2, "City", "7b"), veiled(3, "Password", ""), veiled(4, "Notes", "ring at 7B, twice"), veiled(5, "Cut", "7"), veiled(6, "drawn field", "drawn field")]);
    // Words read off the picture of the page, one line of them in the third field.
    seen.page.as_mut().unwrap().nodes.push(PageNode { id: 7, role: SEEN.into(), name: "quiet harbour".into(), x: 30.0, y: 124.0, w: 90.0, h: 14.0, ..Default::default() });
    seen.page.as_mut().unwrap().nodes.push(PageNode { id: 8, role: SEEN.into(), name: "Opening hours".into(), x: 30.0, y: 400.0, w: 90.0, h: 14.0, ..Default::default() });
    seen.focus = Some(Focus { tag: "input".into(), label: "Flat".into(), value: "7b".into(), veiled: true, x: Some(20.0), y: Some(40.0), w: Some(200.0), h: Some(24.0), ..Default::default() });
    let (values, rows) = scrubbed(&secrets, &mut seen);
    assert_eq!(values, [PRIVATE, "7b", "", "ring at [private], twice", PRIVATE, PRIVATE, "", ""]);
    assert_eq!(rows, [1, 3, 4, 5, 6]);
    let nodes = &seen.page.as_ref().unwrap().nodes;
    assert_eq!([&nodes[0].name, &nodes[5].name, &nodes[6].name, &nodes[7].name], ["Flat", PRIVATE, PRIVATE, "Opening hours"]);
    assert_eq!(seen.focus.unwrap().value, PRIVATE);
}

#[test]
fn a_field_that_has_the_keyboard_and_is_on_no_map_is_one_too() {
    let mut seen = look(Vec::new());
    seen.focus = Some(Focus { tag: "input".into(), value: "7b".into(), veiled: true, x: Some(20.0), y: Some(80.0), w: Some(200.0), h: Some(24.0), ..Default::default() });
    let (_, rows) = scrubbed(&holding(&["7b"]), &mut seen);
    assert_eq!((seen.focus.unwrap().value.as_str(), rows), (PRIVATE, vec![2]));
}

/// The page is loaded again and its script knows nothing of what was typed: the field stands where it stood.
#[test]
fn a_field_a_value_was_typed_into_is_known_by_its_place_on_a_page_loaded_again() {
    let secrets = holding(&["7b", "900101-1234567"]);
    secrets.typed_into(URL, PageBox { x: 20.4, y: 40.0, w: 200.0, h: 24.0 });
    let mut again = look(vec![field(1, "Flat", "7b"), field(2, "Floor", "7b")]);
    assert_eq!(scrubbed(&secrets, &mut again), (vec![PRIVATE.to_owned(), "7b".into()], vec![1]));
    // The page took only a part of it.
    let mut cut = look(vec![field(1, "Number", "900101-12")]);
    assert_eq!(scrubbed(&secrets, &mut cut).0, [PRIVATE]);
    // The next question of a form that keeps its address stands at the same place.
    let mut next = look(vec![field(1, "City", "Busan")]);
    assert_eq!(scrubbed(&secrets, &mut next).0, ["Busan"]);
    // A button there is no field.
    let mut button = look(vec![PageNode { role: "button".into(), kind: String::new(), ..field(1, "7b", "") }]);
    scrubbed(&secrets, &mut button);
    assert_eq!(button.page.unwrap().nodes[0].name, "7b");
}

/// The run typed words of its own there since, or the page emptied it for its next question.
#[test]
fn a_field_that_held_a_value_and_does_not_any_more_is_an_ordinary_one() {
    let secrets = holding(&["7b"]);
    secrets.typed_into(URL, PageBox { x: 20.0, y: 40.0, w: 200.0, h: 24.0 });
    assert!(secrets.any_typed());
    let mut before = look(vec![field(1, "Flat", "")]);
    assert_eq!(scrubbed(&secrets, &mut before), (vec![String::new()], vec![1]), "what was typed is on its way");
    let mut after = look(vec![PageNode { veiled: Some(false), ..field(1, "Flat", "none") }]);
    assert_eq!(scrubbed(&secrets, &mut after), (vec!["none".to_owned()], vec![]));
    assert!(!secrets.any_typed());
}

#[test]
fn fields_that_hold_a_value_between_them_are_private_together() {
    let secrets = holding(&["4242 4242 4242 4242", "KXJQWZ", "John Doe"]);
    let row = |values: &[&str]| look(values.iter().zip(1..).map(|(value, row)| field(row, "Part", value)).collect());
    let hidden = |values: &[&str]| scrubbed(&secrets, &mut row(values)).1;
    assert_eq!(hidden(&["John", "4242", "4242", "4242", "4242", "12"]), [2, 3, 4, 5]);
    assert_eq!(hidden(&["K", "X", "J", "Q", "w", "z"]), [1, 2, 3, 4, 5, 6]);
    assert_eq!(hidden(&["John", "Doe"]), [] as [u32; 0], "a name, which may stand in what the run was told");
    assert_eq!(hidden(&["4242", "4242", "", "4242", "4242"]), [] as [u32; 0], "another number");
}

#[test]
fn a_look_with_nothing_private_on_it_stays_as_it_is() {
    let seen = look(vec![field(1, "City", "Busan"), PageNode { veiled: Some(false), ..field(2, "Flat", "none") }]);
    for secrets in [Secrets::default(), holding(&["7b"])] {
        let mut scrubbed = seen.clone();
        assert!(secrets.scrub(&mut scrubbed).is_empty());
        assert_eq!(serde_json::to_value(&scrubbed).unwrap(), serde_json::to_value(&seen).unwrap());
    }
}
