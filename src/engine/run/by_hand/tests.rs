use super::*;
use crate::page::{PageMap, PageNode};

const FORM: &str = "https://site.example/enter";
const INSIDE: &str = "https://site.example/start";

fn node(id: u32, role: &str, name: &str, kind: &str) -> PageNode {
    PageNode { id, role: role.into(), name: name.into(), kind: kind.into(), w: 40.0, h: 10.0, ..Default::default() }
}

/// A field the page marks as one for something private.
fn private(id: u32, name: &str) -> PageNode {
    PageNode { secret: true, ..node(id, "textbox", name, "password") }
}

fn at(url: &str, nodes: Vec<PageNode>) -> Observation {
    Observation { url: url.into(), page: Some(PageMap { nodes }), ..Default::default() }
}

fn typed(mut obs: Observation, value: &str) -> Observation {
    obs.focus = Some(Focus { tag: "input".into(), kind: "text".into(), value: value.into(), ..Default::default() });
    obs
}

/// The seconds, from the first of these looks, at which the person was found done; none when they never were.
fn done_at(mut typing: Typing, looks: &[(u64, &Observation)]) -> Option<u64> {
    let start = Instant::now();
    looks.iter().find(|(at, obs)| typing.done(obs, start + Duration::from_secs(*at), PATIENCE)).map(|(at, _)| *at)
}

fn sign_in() -> Observation {
    at(FORM, vec![node(1, "textbox", "Name", "text"), private(2, "Word"), node(3, "button", "Go on", "")])
}

fn inside() -> Observation {
    at(INSIDE, vec![node(1, "link", "Mail", ""), node(2, "link", "Files", ""), node(3, "link", "Leave", "")])
}

#[test]
fn a_form_that_stays_is_waited_on_however_long() {
    let form = sign_in();
    assert_eq!(done_at(Typing::from(&form), &[(0, &form), (10, &form), (600, &typed(form.clone(), "me")), (900, &form)]), None);
}

#[test]
fn a_page_that_left_the_form_is_the_runs_once_it_stayed_so_for_five_seconds() {
    let (form, home) = (sign_in(), inside());
    assert_eq!(done_at(Typing::from(&form), &[(0, &form), (2, &home), (4, &home), (6, &home), (8, &home)]), Some(8));
    // A page that is there for a moment only, on the way to another, is not.
    let passing = at("https://site.example/one-moment", vec![node(1, "link", "Not taken there?", "")]);
    assert_eq!(done_at(Typing::from(&form), &[(0, &passing), (4, &home), (6, &home), (9, &home)]), Some(9));
}

#[test]
fn another_step_that_asks_for_something_private_goes_on_with_the_wait() {
    let form = at(FORM, vec![node(1, "textbox", "Name", "text"), node(2, "button", "Next", "")]);
    let word = at("https://site.example/enter/word", vec![private(1, "Word"), node(2, "button", "Next", "")]);
    let code = at("https://site.example/enter/code", vec![PageNode { secret: true, ..node(1, "textbox", "Code", "text") }]);
    let home = inside();
    assert_eq!(done_at(Typing::from(&form), &[(0, &word), (20, &word), (40, &code), (60, &code), (62, &home), (68, &home)]), Some(68));
}

#[test]
fn a_form_that_goes_from_a_page_that_keeps_its_address_is_left_too() {
    // The private field went.
    let here = |nodes| at(FORM, nodes);
    let after = here(vec![node(9, "textbox", "Search", "text"), node(10, "link", "Mail", "")]);
    assert_eq!(done_at(Typing::from(&sign_in()), &[(0, &after), (5, &after)]), Some(5));
    // None was marked as one: the fields one typed into went, beside one that stays.
    let mailed = here(vec![node(1, "searchbox", "Search", "search"), node(2, "textbox", "Mail address", "email"), node(3, "button", "Send a code", "")]);
    let after = here(vec![node(1, "searchbox", "Search", "search"), node(8, "link", "Mail", "")]);
    assert_eq!(done_at(Typing::from(&mailed), &[(0, &mailed), (6, &mailed), (8, &after), (13, &after)]), Some(13));
    // Nothing is typed there at all: the person says yes on their phone.
    let phone = here(vec![node(1, "button", "Send it again", ""), node(2, "link", "Another way", ""), node(3, "link", "Help", "")]);
    let after = here(vec![node(7, "link", "Mail", ""), node(3, "link", "Help", "")]);
    assert_eq!(done_at(Typing::from(&phone), &[(0, &phone), (9, &phone), (10, &after), (15, &after)]), Some(15));
}

#[test]
fn a_field_that_says_more_of_itself_is_the_same_one() {
    let form = at(FORM, vec![node(1, "textbox", "Mail address", "email"), node(2, "button", "Next", "")]);
    let wrong = at(FORM, vec![node(1, "textbox", "Mail address That is no address", "email"), node(2, "button", "Next", "")]);
    assert_eq!(done_at(Typing::from(&form), &[(0, &form), (2, &wrong), (30, &wrong)]), None);
}

#[test]
fn nothing_is_taken_from_the_person_while_they_type() {
    let form = at(FORM, vec![node(1, "textbox", "Mail address", "email")]);
    let code = at("https://site.example/enter/code", vec![node(1, "textbox", "Six digits", "tel")]);
    // A field that no mark tells of, with the keyboard in it: a code may be on its way.
    let (empty, half) = (typed(code.clone(), ""), typed(code.clone(), "12"));
    assert_eq!(done_at(Typing::from(&form), &[(0, &empty), (6, &empty), (28, &empty), (30, &empty)]), Some(30));
    assert_eq!(done_at(Typing::from(&form), &[(0, &empty), (20, &empty), (22, &half), (90, &half), (91, &empty), (110, &empty)]), None);
    // An editor that has the keyboard is no such field: a page one writes on opens with it.
    let mut page = inside();
    page.focus = Some(Focus { tag: "div".into(), value: "What it says".into(), ..Default::default() });
    assert_eq!(done_at(Typing::from(&form), &[(0, &page), (5, &page)]), Some(5));
}

#[test]
fn a_page_whose_lists_move_is_the_same_page_and_one_with_a_new_field_is_not() {
    let form = sign_in();
    let list = |names: &[&str]| at(INSIDE, names.iter().zip(1..).map(|(name, id)| node(id, "link", name, "")).collect());
    let (first, second) = (list(&["Mail", "Files", "One", "Two"]), list(&["Mail", "Files", "Three", "Four"]));
    assert_eq!(done_at(Typing::from(&form), &[(0, &first), (2, &second), (4, &first), (6, &second)]), Some(6));
    let mut asks = first.clone();
    asks.page.as_mut().unwrap().nodes.push(node(9, "textbox", "What is this device called?", "text"));
    assert_eq!(done_at(Typing::from(&form), &[(0, &first), (4, &asks), (6, &asks), (9, &asks)]), Some(9));
    // One that fills itself is not still either.
    let full = list(&["Mail", "Files", "One", "Two", "Three", "Four", "Five", "Six", "Seven"]);
    assert_eq!(done_at(Typing::from(&form), &[(0, &first), (4, &full), (6, &full), (9, &full)]), Some(9));
}

#[test]
fn a_page_the_wait_opened_is_known_by_its_first_look_that_has_an_address() {
    let (blank, home) = (at("about:blank", Vec::new()), inside());
    let form = at(FORM, vec![node(1, "textbox", "Mail address", "email")]);
    assert_eq!(done_at(Typing::default(), &[(0, &blank), (2, &form), (20, &form), (22, &home), (27, &home)]), Some(27));
}
