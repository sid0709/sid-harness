//! A click, a key and a choice on a page's own dropdown: no native list is ever opened.

use super::*;

/// A page whose click lands on a native dropdown, and whose dropdown has the keyboard.
fn on_a_dropdown() -> (Tab, Arc<Mutex<Vec<String>>>) {
    let (mut page, asked) = Scripted::new(true);
    page.dropdown = true;
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    (tab, asked)
}

#[test]
fn a_click_on_a_native_dropdown_gives_it_the_keyboard_and_opens_no_list() {
    let (mut tab, asked) = on_a_dropdown();
    let results = act(&mut tab, vec![Kind::Click { x: 10., y: 10., modifiers: String::new() }]);
    assert!(results[0].error.is_empty(), "{}", results[0].error);
    let asked = asked.lock().unwrap();
    assert!(asked.iter().any(|ask| ask.starts_with("script input") && ask.contains(r#""type":"dropdown""#)), "{asked:#?}");
    assert!(!asked.iter().any(|ask| ask.contains("Pressed")), "no press, so no native list: {asked:#?}");
}

#[test]
fn a_click_on_anything_else_is_a_click() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    act(&mut tab, vec![Kind::Click { x: 10., y: 10., modifiers: String::new() }]);
    let asked = asked.lock().unwrap();
    assert!(asked.iter().any(|ask| ask.contains("Pressed")), "{asked:#?}");
}

#[test]
fn a_key_that_opens_a_focused_dropdowns_list_is_not_sent_and_a_letter_is() {
    let (mut tab, asked) = on_a_dropdown();
    let results = act(&mut tab, vec![Kind::Key { keys: "ArrowDown".into() }]);
    assert_eq!(results[0].error, crate::browse::tab::dropdown::OPENS_LIST);
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("input Key")));
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![Kind::Key { keys: "j".into() }]);
    assert!(results[0].error.is_empty(), "{}", results[0].error);
    assert!(asked.lock().unwrap().iter().any(|ask| ask.starts_with("input Key")), "a letter picks by its first letter");
}

#[test]
fn a_choice_gives_its_dropdown_the_keyboard_before_it_chooses() {
    let (mut tab, asked) = on_a_dropdown();
    let mut choose = Action::new("a0", Kind::Choose { option: "January".into(), hint: String::new() });
    choose.target = Some(crate::action::Target { id: 7, role: "combobox".into(), name: "Month".into(), ..Default::default() });
    let results = tab.act(&[choose]).unwrap();
    assert!(results[0].error.is_empty(), "{}", results[0].error);
    let asked = asked.lock().unwrap();
    let focus = asked.iter().position(|ask| ask.starts_with("script input") && ask.contains(r#""id":7"#));
    let chose = asked.iter().position(|ask| ask.starts_with("script choose"));
    assert!(matches!((focus, chose), (Some(focus), Some(chose)) if focus < chose), "{asked:#?}");
    assert!(!asked.iter().any(|ask| ask.contains("Pressed")), "no press, so no native list: {asked:#?}");
}
