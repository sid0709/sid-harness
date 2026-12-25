//! What the page is told of the words that are typed into it.

use super::*;

/// The page is told of a private detail before it is typed, since typing may move the keyboard on, and of words of the run's own
/// once a detail was typed anywhere. A run that typed none asks nothing more of the page than it did.
#[test]
fn the_page_is_told_what_kind_of_words_a_field_gets_before_it_gets_them() {
    let (mut page, asked) = Scripted::new(true);
    page.answers = vec![("measure", json!({"url": URL, "viewport": viewport(), "revision": 0, "editable": true, "focusBox": {"x": 10, "y": 20, "w": 90, "h": 24}}))];
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    let typed = |tab: &mut Tab, text: &str, vault: Option<&str>| {
        asked.lock().unwrap().clear();
        let results = act(tab, vec![Kind::Type { text: text.into(), secret: vault.is_some(), vault: vault.map(str::to_owned) }]);
        assert!(results[0].ok, "{}", results[0].error);
        asked.lock().unwrap().iter().filter(|ask| ask.starts_with("private") || ask.starts_with("input")).cloned().collect::<Vec<_>>()
    };
    assert_eq!(typed(&mut tab, "Busan", None), [r#"input Text("Busan")"#]);
    tab.keep_secret("flat", "7b");
    assert_eq!(typed(&mut tab, "", Some("flat")), ["private null", r#"input Text("7b")"#]);
    assert_eq!(typed(&mut tab, "none", None), [r#"private {"words":"none"}"#, r#"input Text("none")"#]);
    // Where no field has the keyboard nothing is typed, and no field is one for a private detail.
    let state = json!({"editable": false, "secretField": false});
    asked.lock().unwrap().clear();
    assert!(tab.type_detail("flat", &state).is_err());
    assert!(asked.lock().unwrap().is_empty());
}
