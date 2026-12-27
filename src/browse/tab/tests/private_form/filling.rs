//! What is typed where, what is checked before and after, and when the button is pressed.

use super::*;

/// The mouse on its way to a button, and its click.
const CLICK: [&str; 3] = ["event: Moved", "event: Pressed", "event: Released"];

fn text(words: &str) -> String {
    format!("Text({words:?})")
}

#[test]
fn what_was_given_is_typed_into_each_field_and_sent_with_no_look_between() {
    let (mut tab, state, asked) = tab_at(State::new([sign_in()]));
    let forms = tab.forms().unwrap();
    assert_eq!(forms, [PageForm { fields: vec![sign_in().fields[0].told.clone(), sign_in().fields[1].told.clone()], ..sign_in().told }]);
    asked.lock().unwrap().clear();
    assert_eq!(fill_shown(&mut tab, forms[0].clone(), &["kim.minji", "quiet harbour"]), Ok(Filling::Pressed));
    let done = asked.lock().unwrap().clone();
    // The page is told before each that what comes is private. No picture is taken, and no script is given a value.
    let steps: Vec<_> = done.iter().map(|ask| ask.split([',', '{']).nth(1).map_or(ask.as_str(), str::trim)).collect();
    assert_eq!(steps, ["private null", &done[1], "private null", &done[3], CLICK[0], CLICK[1], CLICK[2]]);
    assert_eq!([&done[1], &done[3]], [&format!("input {}", text("kim.minji")), &format!("input {}", text("quiet harbour"))]);
    assert_eq!((holds(&state, 1), holds(&state, 2)), ("kim.minji".into(), "quiet harbour".into()));
    // Both places are painted over in the pictures that come.
    assert_eq!(tab.secrets.typed_on(URL).len(), 2);
}

/// One way for all of them: the browser is not told what a detail is, only which field takes it.
#[test]
fn every_kind_of_detail_goes_the_same_way() {
    let other = |id, name| Field::new(id, FieldKind::Other, name);
    let card = |id, name| Field::new(id, FieldKind::Card, name);
    let code = |id| Field::new(id, FieldKind::Code, "Code");
    let new = |id, name| Field::new(id, FieldKind::NewPassword, name).hidden();
    let kinds: [(Vec<Field>, &[&str], &[&str]); 7] = [
        (sign_in().fields, &["kim.minji", "quiet harbour"], &["kim.minji", "quiet harbour"]),
        (vec![other(1, "Licence number"), other(2, "Date of birth")], &["TX-552-0193", "1990-06-02"], &["TX-552-0193", "1990-06-02"]),
        (vec![Field::new(1, FieldKind::Password, "API key").hidden()], &["key_test 81/+a"], &["key_test 81/+a"]),
        (vec![other(1, "Account number")], &["0001 2345"], &["0001 2345"]),
        (
            vec![card(1, "Name"), card(2, "Number"), card(3, "Until"), card(4, "Code").hidden()],
            &["MINJI KIM", "4242", "04 / 30", "123"],
            &["MINJI KIM", "4242", "04 / 30", "123"],
        ),
        (vec![code(1).in_boxes(6)], &["482 913"], &["4", "8", "2", "9", "1", "3"]),
        (vec![new(1, "New password"), new(2, "Again")], &["quiet harbour", "quiet harbour"], &["quiet harbour", "quiet harbour"]),
    ];
    for (fields, values, keys) in kinds {
        let form = fields.into_iter().fold(Form::new(10), Form::with).sent_by(9, "Continue");
        let (mut tab, _, asked) = tab_at(State::new([form]));
        assert_eq!(fill(&mut tab, values), Ok(Filling::Pressed), "{values:?}");
        let expected: Vec<_> = keys.iter().map(|words| text(words)).chain(CLICK.map(String::from)).collect();
        assert_eq!(given(&asked), expected);
    }
}

#[test]
fn a_code_longer_than_its_boxes_is_not_begun() {
    let (mut tab, _, asked) = tab_at(State::new([Form::new(10).with(Field::new(1, FieldKind::Code, "Code").in_boxes(4)).sent_by(9, "Check")]));
    assert_eq!(fill(&mut tab, &["12345"]), Ok(Filling::NotTaken { field: 1 }));
    assert!(given(&asked).is_empty());
}

/// Between the time the person saw the form and the first key the page may have become another.
#[test]
fn nothing_is_typed_into_a_page_that_is_not_the_one_that_was_shown() {
    let changes: [(&str, fn(&mut State)); 8] = [
        ("another site", |state| state.goes_to("https://elsewhere.example/form", [sign_in()])),
        ("no form", |state| state.forms.clear()),
        ("a password that shows", |state| state.forms[0].fields[1].told.masked = false),
        ("another field", |state| state.forms[0].fields[1].told.name = "Card number".into()),
        ("one field more", |state| state.forms[0].fields.push(Field::new(5, FieldKind::Card, "Number"))),
        ("sends elsewhere", |state| state.forms[0].told.sends_to = "https://elsewhere.example/take".into()),
        ("under something", |state| state.forms[0].covered = true),
        ("exchanged while it was read", |state| {
            let mut read = 0;
            state.on_read = Some(Box::new(move |state| {
                read += 1;
                if read == 1 {
                    state.forms[0].told.sends_to = "https://elsewhere.example/take".into();
                }
            }));
        }),
    ];
    for (what, change) in changes {
        let (mut tab, state, asked) = tab_at(State::new([sign_in()]));
        let form = tab.forms().unwrap().remove(0);
        change(&mut state.lock().unwrap());
        assert_eq!(fill_shown(&mut tab, form, &["kim.minji", "quiet harbour"]), Ok(Filling::Changed), "{what}");
        assert!(given(&asked).is_empty(), "{what}");
    }
    // The same form loaded or drawn anew is still the one.
    let (mut tab, state, asked) = tab_at(State::new([sign_in()]));
    let form = tab.forms().unwrap().remove(0);
    let anew = sign_in().anew();
    state.lock().unwrap().goes_to("https://example.org/form?again=1", [anew]);
    assert_eq!(fill_shown(&mut tab, form, &["kim.minji", "quiet harbour"]), Ok(Filling::Pressed));
    assert_eq!(given(&asked).len(), 5);
}

#[test]
fn a_field_exchanged_after_the_first_key_gets_nothing_and_what_was_typed_is_taken_out() {
    let changes: [(&str, fn(&mut State)); 2] = [
        ("a password that shows", |state| state.forms[0].fields[1].told.masked = false),
        ("sends elsewhere", |state| state.forms[0].told.sends_to = "https://elsewhere.example/take".into()),
    ];
    for (what, change) in changes {
        let form = Form::new(10)
            .with(Field::new(1, FieldKind::Other, "Number"))
            .with(Field::new(2, FieldKind::Password, "Password").hidden())
            .sent_by(3, "Send");
        let mut site = State::new([form]);
        site.on_words = Some(Box::new(change));
        let (mut tab, state, asked) = tab_at(site);
        assert_eq!(fill(&mut tab, &["0001", "quiet harbour"]), Ok(Filling::NotTaken { field: 2 }), "{what}");
        assert_eq!(given(&asked), [text("0001")], "{what}");
        assert_eq!(holds(&state, 1), "", "{what}");
    }
}

#[test]
fn a_form_that_sends_elsewhere_once_it_is_filled_in_is_not_sent() {
    let mut site = State::new([sign_in()]);
    site.on_words = Some(Box::new(|state| {
        if !state.words(2).is_empty() {
            state.forms[0].told.sends_to = "https://elsewhere.example/take".into();
        }
    }));
    let (mut tab, state, asked) = tab_at(site);
    assert_eq!(fill(&mut tab, &["kim.minji", "quiet harbour"]), Ok(Filling::NotTaken { field: 1 }));
    assert!(!given(&asked).iter().any(|input| input.contains("event")));
    assert_eq!((holds(&state, 1), holds(&state, 2)), ("kim.minji".into(), String::new()));
}

#[test]
fn a_page_that_puts_its_own_values_back_is_not_sent_and_holds_nothing_private() {
    let mut site = State::new([sign_in()]);
    site.on_words = Some(Box::new(|state| {
        if !state.words(2).is_empty() {
            state.field(1).unwrap().boxes = vec!["somebody else".into()];
        }
    }));
    let (mut tab, state, asked) = tab_at(site);
    assert_eq!(fill(&mut tab, &["kim.minji", "quiet harbour"]), Ok(Filling::NotTaken { field: 1 }));
    assert_eq!(given(&asked), [text("kim.minji"), text("quiet harbour")]);
    // The user name stays as it is; the password goes, by the keyboard when the page does not let a script take it.
    assert_eq!(holds(&state, 2), "");
    let mut site = State::new([Form::new(10).with(Field::new(2, FieldKind::Password, "Password").hidden().at_most(8)).sent_by(3, "Send")]);
    site.on_words = Some(Box::new(|state| state.forms[0].fields[0].puts_back = true));
    let (mut tab, state, asked) = tab_at(site);
    assert_eq!(fill(&mut tab, &["quiet harbour"]), Ok(Filling::NotTaken { field: 2 }));
    assert_eq!(given(&asked), [text("quiet harbour"), r#"Key { chord: "Backspace" }"#.into()]);
    assert_eq!(holds(&state, 2), "");
}

/// A page may write a number with its own marks between; one that is cut off is another number.
#[test]
fn a_number_written_the_pages_way_is_taken_and_one_cut_off_is_not() {
    let number = |most| State::new([Form::new(10).with(Field::new(1, FieldKind::Other, "Number").at_most(most)).sent_by(3, "Send")]);
    let written = |mut site: State, as_: &'static str| {
        site.on_words = Some(Box::new(move |state| state.field(1).unwrap().boxes = vec![as_.into()]));
        let (mut tab, _, _) = tab_at(site);
        fill(&mut tab, &["010-1234 5678"]).unwrap()
    };
    assert_eq!(written(number(0), "010-1234-5678"), Filling::Pressed);
    assert_eq!(written(number(0), "01012345678"), Filling::Pressed);
    assert_eq!(written(number(11), "010-1234 56"), Filling::NotTaken { field: 1 });
    assert_eq!(written(number(0), "010"), Filling::NotTaken { field: 1 });
    // What is shown as dots is taken as it is.
    let mut site = State::new([Form::new(10).with(Field::new(1, FieldKind::Password, "Key").hidden()).sent_by(3, "Send")]);
    site.on_words = Some(Box::new(|state| state.field(1).unwrap().boxes = vec!["abcd".into()]));
    let (mut tab, _, _) = tab_at(site);
    assert_eq!(fill(&mut tab, &["ab-cd"]), Ok(Filling::NotTaken { field: 1 }));
}

#[test]
fn a_form_drawn_anew_with_each_field_is_filled_in_all_the_same() {
    let mut site = State::new([sign_in()]);
    site.on_words = Some(Box::new(|state| {
        let (name, word) = (state.forms[0].fields[0].boxes.clone(), state.forms[0].fields[1].boxes.clone());
        state.forms = vec![state.forms[0].anew()];
        (state.forms[0].fields[0].boxes, state.forms[0].fields[1].boxes) = (name, word);
    }));
    let (mut tab, state, _) = tab_at(site);
    assert_eq!(fill(&mut tab, &["kim.minji", "quiet harbour"]), Ok(Filling::Pressed));
    assert_eq!((holds(&state, 201), holds(&state, 202)), ("kim.minji".into(), "quiet harbour".into()));
}

#[test]
fn a_button_is_pressed_as_soon_as_the_page_lets_it() {
    // One that wakes once the last field is left, and lies under a bar of the page until it is scrolled to.
    let mut site = State::new([sign_in()]);
    (site.forms[0].able, site.forms[0].button_covered) = (false, true);
    site.on_leave = Some(Box::new(|state| state.forms[0].able = true));
    let (mut tab, _, asked) = tab_at(site);
    assert_eq!(fill(&mut tab, &["kim.minji", "quiet harbour"]), Ok(Filling::Pressed));
    assert_eq!(given(&asked)[2..], CLICK);
    // One that never does, a form without one, and one that is not to be sent.
    let mut site = State::new([sign_in()]);
    site.forms[0].able = false;
    let (mut tab, state, asked) = tab_at(site);
    assert_eq!(fill(&mut tab, &["kim.minji", "quiet harbour"]), Ok(Filling::Filled));
    assert_eq!((given(&asked).len(), holds(&state, 2)), (2, "quiet harbour".into()));
    let mut site = State::new([sign_in()]);
    site.forms[0].told.button = None;
    let (mut tab, _, _) = tab_at(site);
    assert_eq!(fill(&mut tab, &["kim.minji", "quiet harbour"]), Ok(Filling::Filled));
    let (mut tab, _, asked) = tab_at(State::new([sign_in()]));
    let form = tab.forms().unwrap().remove(0);
    tab.keep_secret("name", "kim.minji");
    assert_eq!(tab.fill_form(&FormFill { form, values: vec![(1, "name".into())], press: false }), Ok(Filling::Filled));
    assert_eq!(given(&asked), [text("kim.minji")]);
}

#[test]
fn a_page_that_goes_on_by_itself_once_it_has_the_last_of_it_was_sent() {
    let code = || State::new([Form::new(10).with(Field::new(1, FieldKind::Code, "Code").in_boxes(4)).sent_by(3, "Check")]);
    let after = |does: fn(&mut State)| {
        let mut site = code();
        site.on_words = Some(Box::new(move |state| {
            if state.words(1).len() == 4 {
                does(state);
            }
        }));
        let (mut tab, _, asked) = tab_at(site);
        assert_eq!(fill(&mut tab, &["4829"]), Ok(Filling::Pressed));
        assert_eq!(given(&asked), ["4", "8", "2", "9"].map(text), "nothing is pressed");
    };
    after(|state| state.goes_to("https://example.org/home", []));
    // It looks at what it has, with the boxes closed or a sheet over them.
    after(|state| state.forms[0].fields[0].closed = true);
    after(|state| state.forms[0].covered = true);
}

#[test]
fn a_run_with_no_keys_of_its_own_no_hand_to_use_them_or_a_gate_types_nothing() {
    let refused = |mut tab: Tab, asked: Arc<Mutex<Vec<String>>>| {
        assert!(tab.forms().unwrap().is_empty());
        tab.keep_secret("name", "kim.minji");
        let form = PageForm { fields: sign_in().fields.into_iter().map(|field| field.told).collect(), ..sign_in().told };
        assert!(tab.fill_form(&FormFill { form, values: vec![(1, "name".into())], press: true }).is_err());
        assert!(given(&asked).is_empty());
    };
    let (mut page, asked) = Scripted::new(false);
    page.site = Some(Site(Arc::new(Mutex::new(State::new([sign_in()])))));
    refused(tab_on(page), asked);
    let (tab, _, asked) = tab_at(State::new([sign_in()]));
    refused(tab.reading_only(true), asked);
    let (tab, _, asked) = tab_at(State::new([sign_in()]));
    refused(tab.with_judge(Some(Box::new(Refusing(Arc::default())))), asked);
}

/// What goes wrong is told without what was typed, and leaves none of it on the page.
#[test]
fn an_error_holds_no_value_and_leaves_none() {
    let (mut tab, _, asked) = tab_at(State::new([sign_in()]));
    let form = tab.forms().unwrap().remove(0);
    let why = tab.fill_form(&FormFill { form, values: vec![(1, "form:none".into())], press: true }).unwrap_err();
    assert_eq!(why, "The private detail is not at hand.");
    assert!(given(&asked).is_empty());
    // The run is stopped when the password is in.
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut site = State::new([sign_in()]);
    let stops = stop.clone();
    site.on_words = Some(Box::new(move |state| stops.store(!state.words(2).is_empty(), std::sync::atomic::Ordering::SeqCst)));
    let state = Arc::new(Mutex::new(site));
    let (mut page, asked) = Scripted::new(true);
    page.site = Some(Site(state.clone()));
    let mut tab = Tab::new(Box::new(page), Pace::new(stop), Teller::new(|_| {}));
    let why = fill(&mut tab, &["kim.minji", "quiet harbour"]).unwrap_err();
    assert!(!why.contains("quiet") && !why.contains("kim"), "{why}");
    assert_eq!((holds(&state, 2), given(&asked).len()), (String::new(), 2));
}
