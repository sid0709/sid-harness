//! What the page shows once a form was sent, on pages that take their time to show it.

use super::*;

const LIMIT: Duration = Duration::from_secs(20);

/// Sends the page's first form, after which the page does `then`, and gives what the browser says comes after it.
fn sent(forms: impl IntoIterator<Item = Form>, values: &[&str], then: impl FnMut(&mut State) + Send + 'static) -> (After, State) {
    let mut site = State::new(forms);
    site.on_press = Some(Box::new(then));
    let (mut tab, state, _) = tab_at(site);
    let form = tab.forms().unwrap().remove(0);
    assert_eq!(fill_shown(&mut tab, form.clone(), values), Ok(Filling::Pressed));
    let after = tab.after_form(&form, LIMIT).unwrap();
    (after, std::mem::take(&mut state.lock().unwrap()))
}

fn code() -> Form {
    Form::new(20).with(Field::new(21, FieldKind::Code, "Code")).sent_by(22, "Check")
}

/// The page does `then` when it is read for the `at`th time from now on.
fn at_read(state: &mut State, at: usize, mut then: impl FnMut(&mut State) + Send + 'static) {
    let mut read = 0;
    state.on_read = Some(Box::new(move |state| {
        read += 1;
        if read == at {
            then(state);
        }
    }));
}

#[test]
fn a_page_without_the_form_took_it() {
    let (after, _) = sent([sign_in()], &["kim.minji", "quiet harbour"], |state| {
        state.goes_to("https://example.org/home", [Form::new(5).with(Field::new(6, FieldKind::Other, "Search"))]);
    });
    assert_eq!(after, After::Gone);
}

#[test]
fn the_same_form_again_is_empty_of_what_is_private_when_it_is_told() {
    // As it stands, with what was typed.
    let (after, mut state) = sent([sign_in()], &["kim.minji", "quiet harbour"], |_| {});
    let After::Again { form } = after else { panic!("{after:?}") };
    assert_eq!(form.fields.iter().map(|field| field.holds).collect::<Vec<_>>(), [9, 0]);
    assert_eq!((state.words(1), state.words(2)), ("kim.minji".into(), String::new()));
    // Loaded anew by a page that writes back what it got, in a form of details that HTML has no mark for.
    let details = Form::new(10)
        .with(Field::new(1, FieldKind::Other, "Licence number"))
        .with(Field::new(2, FieldKind::Other, "Date of birth"))
        .with(Field::new(4, FieldKind::Other, "Remarks"))
        .sent_by(3, "Look up");
    let (after, mut state) = sent([details], &["TX-552-0193", "1990-06-02"], |state| {
        let mut anew = state.forms[0].anew();
        anew.fields[0].boxes = vec!["TX-552-0193".into()];
        anew.fields[2].boxes = vec!["none".into()];
        state.goes_to("https://example.org/form?failed=1", [anew]);
    });
    let After::Again { form } = after else { panic!("{after:?}") };
    assert_eq!(form.fields.iter().map(|field| (field.id, field.holds)).collect::<Vec<_>>(), [(101, 0), (102, 0), (104, 4)]);
    assert_eq!((state.words(101), state.words(104)), (String::new(), "none".into()));
}

#[test]
fn the_next_step_is_told_and_a_form_that_stood_there_before_is_none() {
    let mut join = Form::new(30).with(Field::new(31, FieldKind::NewPassword, "New password").hidden()).sent_by(32, "Join");
    join.told.id = 30;
    let (after, _) = sent([sign_in(), join.clone()], &["kim.minji", "quiet harbour"], |state| {
        let join = state.forms[1].clone();
        state.forms = vec![join, code()];
    });
    assert_eq!(after, After::Next { form: PageForm { fields: vec![code().fields[0].told.clone()], ..code().told } });
    let (after, _) = sent([sign_in(), join], &["kim.minji", "quiet harbour"], |state| {
        state.forms.remove(0);
    });
    assert_eq!(after, After::Gone);
}

/// Between two documents, and while an answer is on its way, the page shows no form or the old one.
#[test]
fn a_page_on_its_way_through_several_addresses_is_waited_for() {
    let (after, state) = sent([sign_in()], &["kim.minji", "quiet harbour"], |state| {
        state.asked = vec![Asked { began: Duration::from_millis(50), ended: None, leaves: true, stays: false }];
        at_read(state, 5, |state| {
            state.goes_to("https://example.org/wait", []);
            at_read(state, 5, |state| {
                state.goes_to("https://example.org/code", [code()]);
                state.asked.clear();
            });
        });
    });
    assert!(matches!(after, After::Next { .. }), "{after:?}");
    assert_eq!(state.url, "https://example.org/code");
}

#[test]
fn a_form_under_a_sheet_is_not_gone() {
    let (after, _) = sent([sign_in()], &["kim.minji", "quiet harbour"], |state| {
        state.forms[0].covered = true;
        at_read(state, 5, |state| state.goes_to("https://example.org/home", []));
    });
    assert_eq!(after, After::Gone);
    // The sheet stays, with what it says of the form: that is the form again.
    let (after, mut state) = sent([sign_in()], &["kim.minji", "quiet harbour"], |state| state.forms[0].covered = true);
    assert!(matches!(after, After::Again { .. }), "{after:?}");
    assert_eq!(state.words(2), "");
}

#[test]
fn a_page_that_cannot_be_read_tells_nothing_of_the_form() {
    let mut site = State::new([sign_in()]);
    site.on_press = Some(Box::new(|state| state.failure = Some("The site took too long to answer.".into())));
    let (mut tab, state, _) = tab_at(site);
    let form = tab.forms().unwrap().remove(0);
    assert_eq!(fill_shown(&mut tab, form.clone(), &["kim.minji", "quiet harbour"]), Ok(Filling::Pressed));
    assert!(tab.after_form(&form, LIMIT).unwrap_err().contains("The site took too long to answer."));
    {
        let mut state = state.lock().unwrap();
        (state.failure, state.deaf) = (None, true);
    }
    assert!(tab.after_form(&form, Duration::from_millis(600)).is_err());
}
