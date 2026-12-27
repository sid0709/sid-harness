mod fill;
mod focus;
mod forms;
mod join;
mod place;

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};

use super::*;

/// A page with the kind of form Apple's sign-up page has: a frame of another site, its document 496 by 394 at (102, 203)
/// of a page at its top. What was asked of it, of the page or of the frame, is written down.
struct Embedding {
    asked: Arc<Mutex<Vec<String>>>,
    /// Whether the platform reads the frame at all.
    reads_frames: bool,
    /// The size of the frame's document, as its own script measures it.
    frame_size: (u32, u32),
    /// Whether the page passed the keyboard on to the frame.
    focus_in_frame: bool,
    /// What the frame says of its rest; null is a frame that cannot say.
    frame_rest: Value,
    /// The same of the page, and how long it takes to say it.
    page_rest: (Value, Duration),
    /// Set once the frame is on the page no more.
    gone: Arc<AtomicBool>,
    /// Where the frame's document is on the screen; the page moves it when it is scrolled.
    place: Mutex<(f64, f64)>,
    /// The document ("page" or "F1") that has a dropdown under the point asked, the keyboard, or a field that takes more than one call.
    dropdown: &'static str,
    keyboard: &'static str,
    busy: &'static str,
    /// More frames of the page, listed before "F1", with what each says when it is measured.
    beside: Vec<(&'static str, Result<Value, &'static str>)>,
    /// Whether "F1" has the focus of the window, which it has not when the window is behind another; and the number of its focused control.
    has_focus: bool,
    focus_id: u32,
    /// What the page answers when an option is to be chosen in it; null when the keyboard is in none of its own dropdowns.
    chosen: Value,
    /// Whether the page's map holds the element of a frame of another site at all.
    embeds: bool,
    /// Whether a field of the page itself has the keyboard.
    own_field: bool,
}

impl Embedding {
    fn new() -> (Self, Arc<Mutex<Vec<String>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let page_rest = (json!({"still": true, "restless": false, "loading": false, "quiet": 400}), Duration::ZERO);
        let page = Self {
            asked: asked.clone(),
            reads_frames: true,
            frame_size: (496, 394),
            focus_in_frame: true,
            frame_rest: Value::Null,
            page_rest,
            gone: Arc::default(),
            place: Mutex::new((102.0, 203.0)),
            dropdown: "F1",
            keyboard: "F1",
            busy: "",
            beside: Vec::new(),
            has_focus: true,
            focus_id: 2,
            chosen: Value::Null,
            embeds: true,
            own_field: false,
        };
        (page, asked)
    }

    /// What `document` answers when it is to fill: whether it has the keyboard, or what became of each entry.
    fn filled(&self, document: &str, args: &Value) -> Value {
        if args["back"] == true {
            return json!(self.keyboard == document);
        }
        let done = |entry: &Value| if self.busy == document { json!({"more": true, "waited": 40}) } else { json!({"holds": true, "was": format!("{document} {}", entry["id"])}) };
        args["entries"].as_array().unwrap().iter().map(done).collect()
    }

    fn note(&self, what: String) {
        self.asked.lock().unwrap().push(what);
    }
}

fn page_map() -> Value {
    json!({
        "url": "https://account.example/create", "viewport": {"width": 1200, "height": 800, "scrollX": 0, "scrollY": 0},
        "page": {"nodes": [
            {"id": 1, "role": "heading", "name": "Create Your Account", "x": 100, "y": 120, "w": 400, "h": 40, "depth": 0, "frame": 0},
            {"id": 2, "role": "frame", "name": "", "x": 100, "y": 200, "w": 500, "h": 400, "depth": 0, "frame": 0,
             "sealed": {"dx": 2, "dy": 3, "w": 496, "h": 394, "src": "https://signin.example/widget?app=1"}},
            {"id": 3, "role": "link", "name": "Privacy", "x": 100, "y": 700, "w": 60, "h": 20, "depth": 0, "frame": 0}
        ]},
        "required": [],
        "focus": {"tag": "iframe", "label": ""},
        "frame": {"visible": true}
    })
}

impl Page for Embedding {
    fn frame(&self, _page: PageId) -> Result<Frame, PageError> {
        Ok(Frame { url: "https://account.example/create".into(), ..Frame::default() })
    }

    fn ready(&self, _page: PageId) -> Result<(), PageError> {
        Ok(())
    }

    fn script(&self, _page: PageId, operation: &str, args: Value) -> Result<Value, PageError> {
        self.note(format!("page {operation} {args}"));
        Ok(match operation {
            "snapshot" => {
                let mut map = page_map();
                if !self.embeds {
                    map["page"]["nodes"].as_array_mut().unwrap().remove(1);
                }
                map
            }
            "measure" => json!({"url": "https://account.example/create", "editable": true, "secretField": false,
                "focusBox": {"x": 100, "y": 200, "w": 500, "h": 400}, "sealedFocus": self.focus_in_frame}),
            "frame_box" => {
                let (x, y) = *self.place.lock().unwrap();
                json!({"x": x, "y": y, "w": 496, "h": 394, "vw": 1200, "vh": 800})
            }
            "scroll" => {
                self.place.lock().unwrap().1 -= args[1].as_f64().unwrap_or(0.0);
                json!(true)
            }
            "input" if args["type"] == "dropdown" => json!({"dropdown": self.dropdown == "page"}),
            "fill" => self.filled("page", &args),
            "choose" => self.chosen.clone(),
            "private" if !self.own_field => Value::Null,
            "forms" => json!([{"id": 5, "url": "https://account.example/create", "fields": [{"id": 4}], "button": null}]),
            "target" => json!({"role": "heading", "name": "Create Your Account", "x": 300, "y": 140}),
            "rest" => {
                std::thread::sleep(self.page_rest.1);
                self.page_rest.0.clone()
            }
            _ => json!(true),
        })
    }

    fn asked(&self, _page: PageId) -> Option<Vec<Asked>> {
        Some(Vec::new())
    }

    fn frames(&self, _page: PageId) -> Result<Vec<ChildFrame>, PageError> {
        let beside = self.beside.iter().map(|(id, _)| ChildFrame { id: (*id).into(), url: "https://ads.example/".into() });
        let form = (self.reads_frames && !self.gone.load(Ordering::SeqCst)).then(|| ChildFrame { id: "F1".into(), url: "https://signin.example/widget?app=1".into() });
        Ok(beside.chain(form).collect())
    }

    fn frame_script(&self, _page: PageId, frame: &str, operation: &str, args: Value) -> Result<Value, PageError> {
        self.note(format!("{frame} {operation} {args}"));
        if let Some((_, measured)) = self.beside.iter().find(|(id, _)| *id == frame) {
            return if operation == "measure" { measured.clone().map_err(PageError::new) } else { Ok(json!(frame)) };
        }
        let (width, height) = self.frame_size;
        Ok(match operation {
            "snapshot" => json!({
                "url": "https://signin.example/widget?app=1", "hasFocus": true,
                "viewport": {"width": width, "height": height, "scrollX": 0, "scrollY": 0},
                "page": {"nodes": [
                    {"id": 1, "role": "textbox", "name": "First Name", "x": 20, "y": 30, "w": 200, "h": 40, "depth": 0, "frame": 0},
                    {"id": 2, "role": "combobox", "name": "Month", "x": 20, "y": 100, "w": 120, "h": 40, "depth": 0, "frame": 0},
                    {"id": 3, "role": "option", "name": "January", "x": 20, "y": 100, "w": 0, "h": 0, "depth": 1, "frame": 0},
                    {"id": 4, "role": "text", "name": "Out of the frame's box", "x": 20, "y": 900, "w": 100, "h": 20, "depth": 0, "frame": 0}
                ]},
                "required": [{"label": "First Name", "answered": false, "y": 30}],
                "focus": {"tag": "select", "label": "Month", "options": ["January"], "x": 20, "y": 100, "w": 120, "h": 40}
            }),
            "measure" => json!({"url": "https://signin.example/widget?app=1", "hasFocus": self.has_focus, "editable": false,
                "secretField": false, "focusId": self.focus_id, "focusBox": {"x": 20, "y": 100, "w": 120, "h": 40},
                "viewport": {"width": width, "height": height, "scrollX": 0, "scrollY": 0}}),
            "target" => json!({"role": "combobox", "name": "Month", "x": 80, "y": 120}),
            "choose" => json!("January"),
            "read" => json!("Month"),
            "input" if args["type"] == "dropdown" => json!({"dropdown": self.dropdown == "F1"}),
            "fill" => self.filled("F1", &args),
            "forms" => json!([{"id": 9, "url": "https://signin.example/widget?app=1", "fields": [{"id": 1}, {"id": 7}], "button": {"id": 8}}]),
            "rest" => self.frame_rest.clone(),
            "box" => json!({"x": 20, "y": 100, "w": 120, "h": 40}),
            _ => json!(true),
        })
    }

    fn picture(&self, _page: PageId) -> Result<Vec<u8>, PageError> {
        Err(PageError::new("no picture"))
    }

    fn real_input(&self) -> bool {
        true
    }

    fn input(&self, _input: Input) -> Result<(), PageError> {
        Ok(())
    }

    fn navigate(&self, _to: Navigation) -> Result<Value, PageError> {
        Ok(Value::Null)
    }

    fn tab_state(&self) -> Result<Value, PageError> {
        Ok(Value::Null)
    }

    fn tabs(&self) -> Result<Value, PageError> {
        Ok(Value::Null)
    }

    fn tab(&self, _action: &Kind) -> Result<Value, PageError> {
        Ok(Value::Null)
    }

    fn open_research(&self, _urls: Vec<String>) -> Result<Value, PageError> {
        Ok(Value::Null)
    }

    fn close_research(&self) {}

    fn files(&self, _ask: FileAsk) -> Result<Value, PageError> {
        Ok(Value::Null)
    }

    fn session_fetch(&self, _request: SessionFetch) -> Result<Value, PageError> {
        Ok(Value::Null)
    }

    fn session_cookies(&self, _address: &str) -> Result<Value, PageError> {
        Ok(Value::Null)
    }

    fn looked(&self) {
        self.note("looked".into());
    }
}

fn ids(map: &Value) -> Vec<u64> {
    map["page"]["nodes"].as_array().unwrap().iter().map(|node| node["id"].as_u64().unwrap()).collect()
}

fn node(map: &Value, id: u64) -> Value {
    map["page"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).cloned().unwrap()
}

#[test]
fn a_form_in_another_sites_frame_is_on_the_map_under_its_frame_numbered_after_the_page() {
    let (page, _) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    let map = framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    // Under the frame element, in the page's order; the text below the frame's box is cut.
    assert_eq!(ids(&map), [1, 2, 10_001, 10_002, 10_003, 3]);
    let first = node(&map, 10_001);
    assert_eq!((first["name"].as_str(), first["x"].as_f64(), first["y"].as_f64()), (Some("First Name"), Some(122.0), Some(233.0)));
    assert_eq!((first["depth"].as_u64(), first["frame"].as_u64()), (Some(1), Some(1)));
    assert_eq!(node(&map, 10_003)["depth"].as_u64(), Some(2));
    assert_eq!(map["required"][0]["y"].as_f64(), Some(233.0));
    assert_eq!((map["focus"]["tag"].as_str(), map["focus"]["y"].as_f64()), (Some("select"), Some(303.0)));
}

#[test]
fn a_node_of_the_frame_is_found_by_its_own_script_and_pointed_at_where_the_frame_is() {
    let (page, asked) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    let point = framed.script(PageId::Run, "target", json!([10_002, true])).unwrap();
    assert_eq!((point["x"].as_f64(), point["y"].as_f64()), (Some(182.0), Some(323.0)));
    assert!(asked.lock().unwrap().contains(&"F1 target [2,true]".to_owned()));
    // The page's own nodes are still the page's.
    let heading = framed.script(PageId::Run, "target", json!([1, true])).unwrap();
    assert_eq!(heading["y"].as_f64(), Some(140.0));
}

#[test]
fn a_dropdown_asked_for_at_a_point_of_the_frame_is_asked_of_the_frame_at_the_point_inside_it() {
    let (page, asked) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    framed.script(PageId::Run, "input", json!({"type": "dropdown", "x": 182, "y": 323})).unwrap();
    assert!(asked.lock().unwrap().contains(&r#"F1 input {"type":"dropdown","x":80.0,"y":120.0}"#.to_owned()));
    // A point off the frame stays the page's.
    asked.lock().unwrap().clear();
    framed.script(PageId::Run, "input", json!({"type": "dropdown", "x": 50, "y": 50})).unwrap();
    assert!(!asked.lock().unwrap().iter().any(|line| line.starts_with("F1 ")));
}

#[test]
fn a_field_of_the_frame_typed_into_again_is_asked_in_the_frame_for_what_it_holds() {
    let (page, asked) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    asked.lock().unwrap().clear();
    let selected = framed.script(PageId::Run, "input", json!({"type": "retype", "id": 10_001, "select": true})).unwrap();
    assert_eq!(selected, json!(true));
    assert_eq!(*asked.lock().unwrap(), [r#"F1 input {"type":"retype","id":1,"select":true}"#]);
}

#[test]
fn choose_reaches_the_dropdown_that_has_the_keyboard_in_the_frame() {
    let (page, asked) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    assert_eq!(framed.script(PageId::Run, "choose", json!("January")).unwrap(), json!("January"));
    assert!(asked.lock().unwrap().contains(&"F1 choose \"January\"".to_owned()));
}

#[test]
fn what_the_page_measures_names_the_control_that_has_the_keyboard_in_the_frame() {
    let (page, _) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    let state = framed.script(PageId::Run, "measure", Value::Null).unwrap();
    assert_eq!(state["editable"], json!(false));
    assert_eq!(state["focusId"], 10_002);
    assert_eq!(state["focusBox"], json!({"x": 122.0, "y": 303.0, "w": 120, "h": 40}));
    assert_eq!(state["url"], json!("https://account.example/create"));
}

#[test]
fn read_and_scroll_go_to_the_frame_with_the_nodes_own_number() {
    let (page, asked) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    assert_eq!(framed.script(PageId::Run, "read", json!(10_002)).unwrap(), json!("Month"));
    framed.script(PageId::Run, "scroll", json!([0, 0, true, 10_001])).unwrap();
    let asked = asked.lock().unwrap();
    assert!(asked.contains(&"F1 read 2".to_owned()), "{asked:?}");
    assert!(asked.contains(&"F1 scroll [0,0,true,1]".to_owned()), "{asked:?}");
}

#[test]
fn the_box_of_a_node_of_the_frame_is_where_the_frame_is_on_the_screen() {
    let (page, asked) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    let found = framed.script(PageId::Run, "box", json!(10_002)).unwrap();
    assert_eq!(found, json!({"x": 122.0, "y": 303.0, "w": 120, "h": 40}));
    framed.script(PageId::Run, "box", json!(1)).unwrap();
    let asked = asked.lock().unwrap();
    assert!(asked.contains(&"F1 box 2".to_owned()) && asked.contains(&"page box 1".to_owned()), "{asked:#?}");
}

#[test]
fn a_page_with_no_frame_of_another_site_is_asked_as_it_came() {
    let (mut page, asked) = Embedding::new();
    page.reads_frames = false;
    page.focus_in_frame = false;
    let framed = Framed::new(Box::new(page));
    let map = framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    assert_eq!(map["page"], page_map()["page"]);
    assert_eq!(map["frame"]["otherFrames"], json!({"sealed": 1, "listed": 0, "measured": 0, "joined": 0}));
    framed.script(PageId::Run, "read", json!(10_002)).unwrap();
    assert_eq!(framed.script(PageId::Run, "choose", json!("January")).unwrap(), Value::Null);
    assert!(asked.lock().unwrap().iter().all(|asked| asked.starts_with("page ")));
}

#[test]
fn a_frame_that_fits_no_frame_element_of_the_page_is_left_out() {
    let (mut page, _) = Embedding::new();
    page.frame_size = (300, 150);
    let framed = Framed::new(Box::new(page));
    let map = framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    assert_eq!(ids(&map), [1, 2, 3]);
    assert!(framed.holder(PageId::Run, 10_002).is_none());
}

#[test]
fn a_file_control_in_the_frame_is_not_handed_to_the_page() {
    let (page, _) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    let ask = FileAsk::Control { node: 10_001, role: "button".into(), name: "Upload".into() };
    assert!(framed.files(ask).is_err());
    let own = FileAsk::Control { node: 1, role: "button".into(), name: "Upload".into() };
    assert_eq!(framed.files(own).unwrap(), Value::Null, "the page is asked for its own");
}

#[test]
fn a_look_tells_what_it_found_of_the_frames_of_other_sites() {
    let (page, _) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    let map = framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    assert_eq!(map["frame"]["otherFrames"], json!({"sealed": 1, "listed": 1, "measured": 1, "joined": 1}));
    assert_eq!(map["frame"]["visible"], json!(true));
}

#[test]
fn a_dropdown_in_a_frame_that_is_not_on_the_map_is_still_chosen_in() {
    // The frame fits no frame element, so its nodes are not on the map; the dropdown was clicked by its place on the
    // picture and has the keyboard there.
    let (mut page, asked) = Embedding::new();
    page.frame_size = (300, 150);
    let framed = Framed::new(Box::new(page));
    let map = framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    assert_eq!(map["frame"]["otherFrames"]["joined"], json!(0));
    assert_eq!(framed.script(PageId::Run, "choose", json!("January")).unwrap(), json!("January"));
    assert!(asked.lock().unwrap().contains(&"F1 choose \"January\"".to_owned()));
    // What is measured is the frame's control; with no part of the map, the frame's whole box stays the focused box.
    let state = framed.script(PageId::Run, "measure", Value::Null).unwrap();
    assert_eq!(state["editable"], json!(false));
    assert_eq!(state["focusBox"], json!({"x": 100, "y": 200, "w": 500, "h": 400}));
}

#[test]
fn a_page_is_at_rest_when_the_frames_joined_to_it_are() {
    let ask = json!({"still": 100, "least": 0, "most": 800, "load": 0});
    let rest = |frame: Value| {
        let (mut page, asked) = Embedding::new();
        page.frame_rest = frame;
        let framed = Framed::new(Box::new(page));
        // Before the frame is on the map, the page alone is asked.
        assert_eq!(framed.script(PageId::Run, "rest", ask.clone()).unwrap()["quiet"], 400);
        assert!(!asked.lock().unwrap().iter().any(|line| line.starts_with("F1 ")));
        framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
        let rest = framed.script(PageId::Run, "rest", ask.clone()).unwrap();
        assert!(asked.lock().unwrap().iter().any(|line| line.starts_with("F1 rest ")));
        rest
    };
    let still = json!({"still": true, "restless": false, "loading": false, "quiet": 150});
    assert_eq!(rest(still), json!({"still": true, "restless": false, "loading": false, "quiet": 150}));
    let moving = json!({"still": false, "restless": true, "loading": true, "quiet": 5});
    assert_eq!(rest(moving), json!({"still": false, "restless": true, "loading": true, "quiet": 5}));
    assert_eq!(rest(Value::Null)["still"], json!(true), "a frame that cannot say how it is keeps nobody waiting");
}

/// A frame has what is left of the time the page had. One that is gone is not waited for, nor is any where the page cannot say.
#[test]
fn the_frames_share_the_time_of_the_page() {
    let still = json!({"still": true, "restless": false, "loading": false, "quiet": 150});
    let rested = |of_the_page: &Value, gone: bool| {
        let (mut page, asked) = Embedding::new();
        page.page_rest = (of_the_page.clone(), Duration::from_millis(200));
        page.frame_rest = still.clone();
        let left = page.gone.clone();
        let framed = Framed::new(Box::new(page));
        framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
        left.store(gone, Ordering::SeqCst);
        let rest = framed.script(PageId::Run, "rest", json!({"still": 100, "least": 150, "most": 800, "load": 3000})).unwrap();
        let of_the_frame = asked.lock().unwrap().iter().find_map(|line| serde_json::from_str::<Value>(line.strip_prefix("F1 rest ")?).ok());
        (rest, of_the_frame)
    };
    let asked = rested(&still, false).1.expect("the frame is asked");
    assert_eq!((&asked["still"], &asked["least"], &asked["typed"]), (&json!(100), &json!(0), &Value::Null));
    assert!((1..=600).contains(&asked["most"].as_u64().unwrap()) && (1..=2_800).contains(&asked["load"].as_u64().unwrap()), "{asked}");
    assert_eq!(rested(&still, true), (still.clone(), None));
    assert_eq!(rested(&Value::Null, false), (Value::Null, None));
}

#[test]
fn the_platform_is_not_heard_of_the_requests_of_a_page_the_run_works_in_a_frame_of() {
    let (page, _) = Embedding::new();
    let framed = Framed::new(Box::new(page));
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    let told = || framed.asked(PageId::Run).is_some();
    assert!(told());
    framed.script(PageId::Run, "target", json!([10_002, true])).unwrap();
    assert!(!told(), "the click goes to the frame, whose requests the platform does not tell of");
    framed.script(PageId::Run, "snapshot", Value::Null).unwrap();
    framed.script(PageId::Run, "read", json!(1)).unwrap();
    assert!(!told(), "looking at the page and reading in it change nothing about that");
    framed.script(PageId::Run, "target", json!([1, true])).unwrap();
    assert!(told(), "now the run works in the page itself");
    for (operation, there, here) in [
        ("scroll", json!([0, 0, true, 10_001]), json!([0, 0, true, 1])),
        ("paste", json!({"target": {"id": 10_001}}), json!({"target": {"id": 1}})),
        ("input", json!({"type": "retype", "id": 10_001}), json!({"type": "retype", "id": 1})),
        ("fill", json!({"entries": [{"id": 1}, {"id": 10_001}, {"id": 3}]}), json!({"entries": [{"id": 1}, {"id": 3}]})),
    ] {
        framed.script(PageId::Run, operation, there).unwrap();
        assert!(!told(), "{operation}");
        framed.script(PageId::Run, operation, here).unwrap();
        assert!(told(), "{operation}");
    }
}
