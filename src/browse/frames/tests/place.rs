//! Where the nodes and points of a frame of another site are on the screen.

use super::*;

/// What a click on node 5, the frame's second, is told, with the frame's document at `y` on the screen, 800 high.
fn aimed(y: f64, reveal: bool) -> (Value, Vec<String>) {
    let (page, asked) = Embedding::new();
    page.place.lock().unwrap().1 = y;
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    asked.lock().unwrap().clear();
    let found = framed.script(PageId::Run, "target", json!([10_002, reveal])).unwrap();
    let scrolled = asked.lock().unwrap().iter().filter(|line| line.starts_with("page scroll")).cloned().collect();
    (found, scrolled)
}

/// The frame's own script sees all of a frame taller than the screen as shown: the page is scrolled until the node is in the middle.
#[test]
fn a_node_of_the_frame_below_or_above_the_screen_is_brought_to_its_middle() {
    for y in [700.0, -300.0] {
        let (found, scrolled) = aimed(y, true);
        assert_eq!((found["x"].as_f64(), found["y"].as_f64(), &found["covered"]), (Some(182.0), Some(400.0), &Value::Null), "{y}");
        assert_eq!(scrolled, [format!("page scroll [0.0,{:?},false,null]", y + 120.0 - 400.0)]);
        // Only looked at, it stays where it is, and has no point to be clicked at.
        let (found, scrolled) = aimed(y, false);
        assert_eq!((&found["x"], &found["y"], &found["covered"]), (&Value::Null, &Value::Null, &json!(true)), "{y}");
        assert!(scrolled.is_empty());
    }
    let (found, scrolled) = aimed(203.0, true);
    assert_eq!((found["y"].as_f64(), scrolled.len()), (Some(323.0), 0), "one on the screen is clicked where it is");
}

/// A point the frame's box does not show is no point to click at: what is there belongs to the page.
#[test]
fn a_node_beyond_the_box_of_its_frame_has_no_point() {
    let shown = |x: f64, y: f64| {
        let (page, _) = Embedding::new();
        *page.place.lock().unwrap() = (x, y);
        let framed = Framed::new(Box::new(page));
        framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
        framed.script(PageId::Run, "target", json!([10_002, false])).unwrap()["x"].is_number()
    };
    // The point is 80 to the right and 120 down in the frame, the screen 1200 by 800.
    assert!(shown(-79.0, 0.0) && shown(1_119.0, 0.0) && shown(0.0, -119.0) && shown(0.0, 679.0));
    assert!(!shown(-81.0, 0.0) && !shown(1_121.0, 0.0) && !shown(0.0, -121.0) && !shown(0.0, 681.0));
}

/// The page's own dropdown under the point is the one that was clicked, though a frame lies there too; beside the frame none is asked.
#[test]
fn a_dropdown_of_the_page_itself_is_not_looked_for_in_the_frame() {
    let asked_of_the_frame = |dropdown: &'static str, x: u32, y: u32| {
        let (mut page, asked) = Embedding::new();
        page.dropdown = dropdown;
        let framed = Framed::new(Box::new(page));
        framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
        let found = framed.script(PageId::Run, "input", json!({"type": "dropdown", "x": x, "y": y})).unwrap();
        (found["dropdown"] == true, asked.lock().unwrap().iter().any(|line| line.starts_with("F1 input")))
    };
    assert_eq!(asked_of_the_frame("page", 182, 323), (true, false));
    assert_eq!(asked_of_the_frame("F1", 182, 323), (true, true));
    // Left of it, right of it, above it and below it.
    for (x, y) in [(101, 323), (598, 323), (182, 202), (182, 597)] {
        assert_eq!(asked_of_the_frame("F1", x, y), (false, false), "{x},{y}");
    }
}
