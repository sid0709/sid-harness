//! Which form is which.

use super::*;
use crate::forms::{FieldKind, FormButton};

fn field(id: u64, kind: FieldKind, name: &str) -> FormField {
    FormField { id, kind, name: name.into(), masked: kind == FieldKind::Password, boxes: 1, ..FormField::default() }
}

fn form(id: u64, fields: &[FormField]) -> PageForm {
    let button = Some(FormButton { id: id + 1, name: "Go".into() });
    PageForm { id, url: "https://site.example/enter?step=1".into(), fields: fields.to_vec(), button, ..PageForm::default() }
}

#[test]
fn a_form_is_known_by_its_site_where_it_sends_and_its_fields() {
    let was = form(10, &[field(1, FieldKind::Username, "User name"), field(2, FieldKind::Password, "Password")]);
    let known = |now: PageForm| shown(&was, &[now]).map(|found| found.fields);
    let with = |change: fn(&mut PageForm)| {
        let mut now = was.clone();
        change(&mut now);
        now
    };
    assert_eq!(known(was.clone()), Some(vec![1, 2]));
    assert_eq!(known(with(|now| now.url = "https://site.example/again".into())), Some(vec![1, 2]));
    assert_eq!(known(with(|now| now.sends_to = "https://site.example/session".into())), Some(vec![1, 2]), "that is where it went before");
    // In another order, and with a field more that is not private.
    assert_eq!(known(form(50, &[field(8, FieldKind::Password, "Password"), field(9, FieldKind::Other, "Shop"), field(7, FieldKind::Username, "User name")])), Some(vec![7, 8]));
    for other in [
        with(|now| now.url = "https://site.example:8443/enter".into()),
        with(|now| now.url = "http://site.example/enter".into()),
        with(|now| now.url = String::new()),
        with(|now| now.page = "https://around.example/".into()),
        with(|now| now.sends_to = "https://elsewhere.example/".into()),
        with(|now| now.fields[1].masked = false),
        with(|now| now.fields[1].kind = FieldKind::NewPassword),
        with(|now| now.fields[0].name = "Mail".into()),
        with(|now| now.fields.push(field(5, FieldKind::Code, "Code"))),
        with(|now| now.fields.truncate(1)),
    ] {
        assert_eq!(known(other.clone()), None, "{other:?}");
    }
}

#[test]
fn of_two_forms_alike_the_one_shown_is_told_by_its_number_or_not_at_all() {
    let key = |id| form(id * 10, &[field(id, FieldKind::Password, "Key")]);
    assert_eq!(shown(&key(2), &[key(1), key(2)]).unwrap().form.id, 20);
    assert!(shown(&key(3), &[key(1), key(2)]).is_none());
    assert_eq!(shown(&key(3), &[key(1)]).unwrap().field(0).id, 1);
}

/// What a page writes beside a field while it is typed into is a part of its name then.
#[test]
fn a_form_goes_on_under_other_words_but_not_with_what_it_hid_in_sight() {
    let was = form(10, &[field(1, FieldKind::Password, "Password")]);
    let found = shown(&was, std::slice::from_ref(&was)).unwrap();
    let mut said = was.clone();
    said.fields[0].name = "Password: strong".into();
    assert_eq!(now(&was, &found, &[said.clone()]).unwrap().field(0).name, "Password: strong");
    said.fields[0].masked = false;
    assert!(now(&was, &found, &[said]).is_none());
}

#[test]
fn a_form_is_there_again_when_it_asks_for_the_same_private_details() {
    let was = form(10, &[field(1, FieldKind::Username, "User name"), field(2, FieldKind::Password, "Password")]);
    // The page keeps the user name now, or wrote what was wrong beside the field.
    assert!(again(&was, &form(50, &[field(8, FieldKind::Password, "Password")]), false));
    let said = form(10, &[field(1, FieldKind::Username, "User name"), field(2, FieldKind::Password, "Password is wrong")]);
    assert!(again(&was, &said, true));
    assert!(!again(&was, &said, false), "numbers tell nothing in another document");
    assert!(!again(&was, &form(10, &[field(2, FieldKind::Code, "Code")]), true));
    assert!(!again(&was, &form(10, &[]), true));
    // One without a mark is told by all of its fields.
    let was = form(10, &[field(1, FieldKind::Other, "Licence number"), field(2, FieldKind::Other, "Date of birth")]);
    assert!(again(&was, &form(50, &[field(8, FieldKind::Other, "Licence number"), field(9, FieldKind::Other, "Date of birth")]), false));
    assert!(!again(&was, &form(50, &[field(8, FieldKind::Other, "Search")]), false));
}
