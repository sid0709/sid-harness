//! A form that goes on in a frame of another site, filled in one go.

use super::*;

/// The page with its frame on the map, and what was asked of either to fill since.
fn on_the_map(page: Embedding, asked: &Arc<Mutex<Vec<String>>>) -> Framed {
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    asked.lock().unwrap().clear();
    framed
}

fn fill(framed: &Framed, ids: &[u32]) -> Value {
    let entries: Vec<Value> = ids.iter().map(|id| json!({"id": id, "text": "x"})).collect();
    framed.script(PageId::Run, "fill", json!({"entries": entries, "most": 1500})).unwrap()
}

/// The page fills its own fields first, then the frame those it holds by its own numbers; each answer stands where its entry stood.
#[test]
fn each_document_fills_the_fields_it_holds() {
    let (page, asked) = Embedding::new();
    let framed = on_the_map(page, &asked);
    let told = fill(&framed, &[10_002, 1, 10_001, 3]);
    let was: Vec<&str> = told.as_array().unwrap().iter().map(|answer| answer["was"].as_str().unwrap()).collect();
    assert_eq!(was, ["F1 2", "page 1", "F1 1", "page 3"]);
    assert_eq!(
        *asked.lock().unwrap(),
        [
            r#"page fill {"entries":[{"id":1,"text":"x"},{"id":3,"text":"x"}],"most":1500}"#,
            r#"F1 fill {"entries":[{"id":2,"text":"x"},{"id":1,"text":"x"}],"most":1500}"#,
        ]
    );
    // A document none of the fields is in is left alone.
    asked.lock().unwrap().clear();
    fill(&framed, &[10_001]);
    assert_eq!(*asked.lock().unwrap(), [r#"F1 fill {"entries":[{"id":1,"text":"x"}],"most":1500}"#]);
}

/// While a field of the page still takes more, the frame's turn has not come: its fields are told as still to be filled.
#[test]
fn the_frame_waits_until_the_page_is_done() {
    let (mut page, asked) = Embedding::new();
    page.busy = "page";
    let framed = on_the_map(page, &asked);
    assert_eq!(fill(&framed, &[1, 10_001]), json!([{"more": true, "waited": 40}, {"more": true}]));
    assert_eq!(asked.lock().unwrap().len(), 1);
}

/// The keyboard is given back in the document that has the field, and with nothing to fill every document leaves the field it is in.
#[test]
fn the_keyboard_is_given_back_and_taken_in_whichever_document_has_it() {
    let back = |keyboard: &'static str| {
        let (mut page, asked) = Embedding::new();
        page.keyboard = keyboard;
        let framed = on_the_map(page, &asked);
        let back = framed.script(PageId::Run, "fill", json!({"back": true})).unwrap();
        (back, asked.lock().unwrap().len())
    };
    assert_eq!((back("page"), back("F1"), back("")), ((json!(true), 1), (json!(true), 2), (json!(false), 2)));
    let (page, asked) = Embedding::new();
    let framed = on_the_map(page, &asked);
    assert_eq!(fill(&framed, &[]), json!([]));
    assert_eq!(*asked.lock().unwrap(), [r#"page fill {"entries":[],"most":1500}"#, r#"F1 fill {"entries":[],"most":1500}"#]);
}
