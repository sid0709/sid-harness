//! Several frames of other sites on one page.

use super::*;

/// A frame of the platform's list, with what its script measures of it.
fn frame(id: &str, url: &str, (width, height): (u32, u32)) -> (ChildFrame, Value) {
    (ChildFrame { id: id.into(), url: url.into() }, json!({"url": url, "viewport": {"width": width, "height": height}}))
}

/// A page's map of a heading and frame elements, one under the other, each at (10, 100 × its place) with its document's size and site.
fn page(hosts: &[((u32, u32), &str)]) -> Value {
    let hosts = hosts.iter().enumerate().map(|(at, ((w, h), src))| {
        json!({"id": at + 2, "role": "frame", "x": 10, "y": 100 * (at + 1), "w": w, "h": h, "depth": 3, "frame": 0, "sealed": {"dx": 0, "dy": 0, "w": w, "h": h, "src": src}})
    });
    let heading = json!({"id": 1, "role": "heading", "name": "Checkout", "x": 10, "y": 10, "w": 200, "h": 30, "depth": 0, "frame": 0});
    json!({"page": {"nodes": std::iter::once(heading).chain(hosts).collect::<Vec<_>>()}, "required": [], "focus": {"tag": "iframe"}})
}

/// The map of a frame's document with fields of these names, one under the other.
fn document(names: &[&str]) -> Value {
    let nodes: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(at, name)| json!({"id": at + 1, "role": "textbox", "name": name, "x": 0, "y": 20 * at, "w": 80, "h": 18, "depth": 1, "frame": at}))
        .collect();
    json!({"viewport": {"scrollX": 0, "scrollY": 0}, "page": {"nodes": nodes}})
}

fn names(map: &Value) -> Vec<String> {
    map["page"]["nodes"].as_array().unwrap().iter().map(|node| format!("{} {} {}", node["id"], node["frame"], node["name"].as_str().unwrap_or("frame"))).collect()
}

/// Two frames of one size are told apart by their sites, whatever the order they are listed in; the numbers of each go on after the last.
#[test]
fn each_frame_is_put_under_its_own_element() {
    let mut map = page(&[((300, 90), "https://card.example/number"), ((300, 90), "https://post.example/address"), ((400, 60), "https://card.example/name")]);
    let frames = [frame("post", "https://post.example/address?step=2", (300, 90)), frame("name", "https://card.example/name", (400, 61)), frame("card", "https://card.example/number", (301, 89))];
    let parts = join::join(&mut map, &frames, |frame| {
        Some(document(match frame.id.as_str() {
            "post" => &["Street", "Town"],
            "name" => &["Name on card"],
            _ => &["Card number"],
        }))
    });
    assert_eq!(
        names(&map),
        ["1 0 Checkout", "2 0 frame", "10001 1 Card number", "3 0 frame", "20001 2 Street", "20002 3 Town", "4 0 frame", "30001 4 Name on card"]
    );
    let part = |frame: &str, host, base, count| Part { frame: frame.into(), host, base, count };
    assert_eq!(parts, [part("card", 2, 10_000, 1), part("post", 3, 20_000, 2), part("name", 4, 30_000, 1)]);
    let town = &map["page"]["nodes"][5];
    assert_eq!((town["x"].as_f64(), town["y"].as_f64(), town["depth"].as_u64()), (Some(10.0), Some(220.0), Some(5)));
}

/// Two frames of one size and one site stand in the page's order: neither is put under an element that has its document already.
#[test]
fn no_element_shows_two_documents() {
    let mut map = page(&[((300, 90), "https://card.example/a"), ((300, 90), "https://card.example/b")]);
    let frames = [frame("a", "https://card.example/a", (300, 90)), frame("b", "https://card.example/b", (300, 90)), frame("c", "https://card.example/c", (300, 90))];
    let parts = join::join(&mut map, &frames, |frame| Some(document(&[&frame.id])));
    assert_eq!(names(&map), ["1 0 Checkout", "2 0 frame", "10001 1 a", "3 0 frame", "20001 2 b"]);
    assert_eq!(parts.len(), 2);
}

/// A page full of small frames costs the reading of its biggest alone; one of no size, or that cannot be read, is left out.
#[test]
fn the_biggest_frames_are_read_and_the_others_left() {
    let sizes: Vec<(u32, u32)> = (0..MOST_JOINED as u32 + 2).map(|at| (100 + 10 * at, 50)).collect();
    let hosts: Vec<((u32, u32), &str)> = sizes.iter().map(|size| (*size, "https://adverts.example/")).collect();
    let frames: Vec<(ChildFrame, Value)> = sizes.iter().map(|size| frame(&size.0.to_string(), "https://adverts.example/", *size)).collect();
    let mut map = page(&hosts);
    let read = Mutex::new(Vec::new());
    let parts = join::join(&mut map, &frames, |frame| {
        read.lock().unwrap().push(frame.id.clone());
        (frame.id != "130").then(|| document(&["Advert"]))
    });
    assert_eq!(*read.lock().unwrap(), ["120", "130", "140", "150"], "the two smallest are not read");
    assert_eq!(parts.iter().map(|part| part.frame.as_str()).collect::<Vec<_>>(), ["120", "140", "150"]);
    for size in [(0, 50), (300, 0)] {
        let mut map = page(&[(size, "https://hidden.example/")]);
        assert!(join::join(&mut map, &[frame("hidden", "https://hidden.example/", size)], |_| Some(document(&["Hidden"]))).is_empty());
    }
}

/// Of a document scrolled in its frame stands what the frame shows, where it shows it; what only reaches into the box is there too.
#[test]
fn a_document_scrolled_in_its_frame_stands_where_it_is_seen() {
    let mut map = page(&[((300, 90), "https://long.example/")]);
    let at = |id: u32, name: &str, x: i32, y: i32| json!({"id": id, "name": name, "x": x, "y": y, "w": 50, "h": 20});
    let nodes = [
        at(1, "above", 60, 470),
        at(2, "reaching in from above", 60, 485),
        at(3, "seen", 60, 520),
        at(4, "below", 60, 591),
        at(5, "left", -20, 520),
        at(6, "reaching in from the left", 0, 520),
        at(7, "right", 341, 520),
    ];
    let scrolled = json!({"viewport": {"scrollX": 40, "scrollY": 500}, "page": {"nodes": nodes}, "required": [{"label": "seen", "answered": false, "y": 520}]});
    join::join(&mut map, &[frame("long", "https://long.example/", (300, 90))], |_| Some(scrolled.clone()));
    let kept: Vec<Value> = map["page"]["nodes"].as_array().unwrap()[2..].iter().map(|node| json!([node["name"], node["x"], node["y"]])).collect();
    assert_eq!(kept, [json!(["reaching in from above", 30.0, 85.0]), json!(["seen", 30.0, 120.0]), json!(["reaching in from the left", -30.0, 120.0])]);
    assert_eq!(map["required"], json!([{"label": "seen", "answered": false, "y": 120.0}]));
}

/// The field with the keyboard is the one of the document that has it, else the first that names one; the page's own stays when no frame has it.
#[test]
fn the_keyboard_is_in_the_document_that_has_it() {
    let hosts = [((300, 90), "https://a.example/"), ((320, 90), "https://b.example/"), ((340, 90), "https://c.example/")];
    let frames = [frame("a", "https://a.example/", (300, 90)), frame("b", "https://b.example/", (320, 90)), frame("c", "https://c.example/", (340, 90))];
    let focus = |has: &str, without: &str, tag: &str| {
        let mut map = page(&hosts);
        map["focus"]["tag"] = json!(tag);
        join::join(&mut map, &frames, |frame| {
            let mut found = document(&["Field"]);
            found["hasFocus"] = json!(has.contains(&frame.id));
            if !without.contains(&frame.id) {
                found["focus"] = json!({"tag": "input", "label": frame.id, "x": 0, "y": 5});
            }
            Some(found)
        });
        (map["focus"]["label"].as_str().unwrap_or("none").to_owned(), map["focus"]["y"].as_f64())
    };
    assert_eq!(focus("b", "", "iframe"), ("b".to_owned(), Some(205.0)));
    assert_eq!(focus("bc", "", "iframe"), ("b".to_owned(), Some(205.0)), "the first that has it keeps it");
    assert_eq!(focus("", "", "iframe"), ("a".to_owned(), Some(105.0)), "a window behind another has it in none");
    assert_eq!(focus("a", "a", "iframe"), ("b".to_owned(), Some(205.0)), "one that names no field is passed over");
    assert_eq!(focus("b", "", "body"), ("none".to_owned(), None));
}
