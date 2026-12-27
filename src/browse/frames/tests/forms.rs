//! The forms of a page and of the frames of other sites on it, for the person's private details.

use super::*;

#[test]
fn the_forms_of_a_frame_come_after_the_pages_with_the_numbers_of_the_joined_map() {
    let (page, asked) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    // No frame is known before the page was read.
    assert_eq!(framed.script(PageId::Run, "forms", Value::Null).unwrap().as_array().unwrap().len(), 1);
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    let forms = framed.script(PageId::Run, "forms", Value::Null).unwrap();
    assert_eq!(forms[0], json!({"id": 5, "url": "https://account.example/create", "fields": [{"id": 4}], "button": null}));
    assert_eq!(
        forms[1],
        json!({"id": 10_009, "url": "https://signin.example/widget?app=1", "page": "https://account.example/create",
            "fields": [{"id": 10_001}, {"id": 10_007}], "button": {"id": 10_008}})
    );
    // A field that came since the page was read, which its map did not number, is worked in its frame all the same, and what is done there
    // is done in the frame.
    asked.lock().unwrap().clear();
    framed.script(PageId::Run, "form_field", json!({"id": 10_007, "act": "enter"})).unwrap();
    framed.script(PageId::Run, "target", json!([10_008, true])).unwrap();
    assert!(Page::asked(&framed, PageId::Run).is_none());
    framed.script(PageId::Run, "form_field", json!({"id": 4, "act": "enter"})).unwrap();
    assert!(Page::asked(&framed, PageId::Run).is_some());
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked[0], r#"F1 form_field {"id":7,"act":"enter"}"#);
    assert_eq!(asked[1], "F1 target [8,true]");
    assert_eq!(asked.last().unwrap(), r#"page form_field {"id":4,"act":"enter"}"#);
}

#[test]
fn a_frame_that_has_gone_has_no_form() {
    let (page, _) = Embedding::new();
    let gone = page.gone.clone();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    gone.store(true, Ordering::SeqCst);
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    assert_eq!(framed.script(PageId::Run, "forms", Value::Null).unwrap().as_array().unwrap().len(), 1);
}
