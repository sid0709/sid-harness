//! Which document the keyboard is in, when the page has frames of other sites.

use super::*;

/// The page with its map read, and nothing written down yet of what it was asked.
fn seen(page: Embedding, asked: &Arc<Mutex<Vec<String>>>) -> (Framed, Value) {
    let framed = Framed::new(Box::new(page));
    let map = framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    asked.lock().unwrap().clear();
    (framed, map)
}

/// What a frame beside the form measures that has a control with the keyboard of its own.
fn another() -> Value {
    json!({"url": "https://ads.example/", "hasFocus": false, "editable": true, "secretField": true, "focusId": 1,
        "focusBox": {"x": 1, "y": 1, "w": 5, "h": 5}, "viewport": {"width": 90, "height": 60, "scrollX": 0, "scrollY": 0}})
}

#[test]
fn an_option_is_chosen_in_the_frame_whose_document_has_the_focus() {
    let chosen_in = |has_focus: bool| {
        let (mut page, asked) = Embedding::new();
        page.beside = vec![("A", Ok(json!({"focusBox": null, "hasFocus": false}))), ("B", Ok(another()))];
        page.has_focus = has_focus;
        let (framed, _) = seen(page, &asked);
        framed.script(PageId::Run, "choose", json!("January")).unwrap()
    };
    assert_eq!(chosen_in(true), "January", "the form's own frame");
    // The window is behind another program: no document has the focus, and the first with a focused control is it.
    assert_eq!(chosen_in(false), "B");
}

/// What is typed into a field is told where the field is; and every document on the map keeps its password boxes in mind.
#[test]
fn a_private_detail_is_told_to_the_document_that_has_the_keyboard() {
    let (page, asked) = Embedding::new();
    let (framed, _) = seen(page, &asked);
    assert_eq!(framed.script(PageId::Run, "private", Value::Null).unwrap(), true);
    assert_eq!(asked.lock().unwrap().last().unwrap(), "F1 private null");
    asked.lock().unwrap().clear();
    framed.script(PageId::Run, "mind_passwords", Value::Null).unwrap();
    assert_eq!(*asked.lock().unwrap(), ["F1 mind_passwords null", "page mind_passwords null"]);
    // The page's own field: no frame is asked.
    let (mut page, asked) = Embedding::new();
    page.own_field = true;
    let (framed, _) = seen(page, &asked);
    assert_eq!(framed.script(PageId::Run, "private", json!({"words": "none"})).unwrap(), true);
    assert_eq!(*asked.lock().unwrap(), [r#"page private {"words":"none"}"#]);
}

/// The page's own dropdown is chosen in without a look at any frame.
#[test]
fn an_option_of_the_pages_own_dropdown_is_chosen_there() {
    let (mut page, asked) = Embedding::new();
    page.chosen = json!("March");
    let (framed, _) = seen(page, &asked);
    assert_eq!(framed.script(PageId::Run, "choose", json!("March")).unwrap(), "March");
    assert_eq!(*asked.lock().unwrap(), [r#"page choose "March""#]);
    // The keyboard is in the page and in no frame: none is asked for it.
    let (mut page, asked) = Embedding::new();
    page.focus_in_frame = false;
    let (framed, _) = seen(page, &asked);
    assert_eq!(framed.script(PageId::Run, "choose", json!("March")).unwrap(), Value::Null);
    assert_eq!(framed.script(PageId::Run, "measure", Value::Null).unwrap()["editable"], true);
    assert!(asked.lock().unwrap().iter().all(|line| line.starts_with("page ")));
}

/// A number is a control's of the frame only as far as the frame's map goes.
#[test]
fn a_number_beyond_the_frames_map_is_none_of_its_controls() {
    let focus = |focus_id: u32| {
        let (mut page, asked) = Embedding::new();
        page.focus_id = focus_id;
        let (framed, _) = seen(page, &asked);
        framed.script(PageId::Run, "measure", Value::Null).unwrap()["focusId"].clone()
    };
    assert_eq!([focus(1), focus(4), focus(5), focus(0)], [10_001, 10_004, 0, 0]);
    let (page, asked) = Embedding::new();
    let (framed, _) = seen(page, &asked);
    for id in [3, 10_001, 10_004, 10_005] {
        framed.script(PageId::Run, "read", json!(id)).unwrap();
    }
    assert_eq!(*asked.lock().unwrap(), ["page read 3", "F1 read 1", "F1 read 4", "page read 10005"]);
}

#[test]
fn what_is_pasted_onto_a_control_of_the_frame_is_pasted_there() {
    let (page, asked) = Embedding::new();
    let (framed, _) = seen(page, &asked);
    framed.script(PageId::Run, "paste", json!({"target": {"id": 10_001}, "name": "plan.txt"})).unwrap();
    assert_eq!(*asked.lock().unwrap(), [r#"F1 paste {"target":{"id":1},"name":"plan.txt"}"#]);
}

/// A field of the frame is given the keyboard at its place in the frame, and one of the page's own at its place on the page.
#[test]
fn a_field_is_given_the_keyboard_in_the_document_that_holds_it() {
    let (page, asked) = Embedding::new();
    let (framed, _) = seen(page, &asked);
    let given = |kind: &str, id: u32| {
        asked.lock().unwrap().clear();
        framed.script(PageId::Run, "input", json!({"type": kind, "id": id, "x": 182, "y": 323})).unwrap();
        asked.lock().unwrap().last().unwrap().clone()
    };
    for kind in ["refocus", "focusField"] {
        assert_eq!(given(kind, 10_002), format!(r#"F1 input {{"type":"{kind}","id":2,"x":80.0,"y":120.0}}"#));
        assert_eq!(given(kind, 3), format!(r#"page input {{"type":"{kind}","id":3,"x":182,"y":323}}"#));
    }
    // What else is put in at a place goes to the page as it came.
    assert_eq!(given("move", 10_002), r#"page input {"type":"move","id":10002,"x":182,"y":323}"#);
    framed.looked();
    assert_eq!(asked.lock().unwrap().last().unwrap(), "looked", "the page is told that it was looked at");
}

#[test]
fn a_look_tells_why_a_frame_was_not_read_and_asks_none_of_a_page_without_any() {
    let (mut page, asked) = Embedding::new();
    page.beside = vec![("A", Err("It is gone.")), ("B", Err("It is gone too."))];
    let (_, map) = seen(page, &asked);
    assert_eq!(map["frame"]["otherFrames"], json!({"sealed": 1, "listed": 3, "measured": 1, "joined": 1, "error": "It is gone."}));
    let (mut page, asked) = Embedding::new();
    page.embeds = false;
    let (_, map) = seen(page, &asked);
    assert_eq!(map["frame"], json!({"visible": true}));
}
