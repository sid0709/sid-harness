//! A look over a page made of scripts: what it asks of the page, in which order, and what it makes of the answers.

use std::{
    io::Cursor,
    sync::{Arc, Mutex},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::GenericImageView as _;
use serde_json::{Value, json};

mod tries;

use super::{Look, scroll};
use crate::{
    action::Kind,
    browse::{Asked, BLANK, FileAsk, Frame, Input, Navigation, Pace, Page, PageError, PageId, SessionFetch},
    mission::Told,
    observe::Observation,
};

const URL: &str = "https://example.org/a";

/// How the scripted page answers, and what it was asked.
struct Scripted {
    asked: Mutex<Vec<String>>,
    /// The frames it shows, the next one at each ask while more than one is left.
    frames: Mutex<Vec<Frame>>,
    /// The address the page script reads.
    url: Mutex<String>,
    /// The page's whole height; its viewport is 800 by 600.
    page_height: f64,
    scroll_y: Mutex<f64>,
    /// The picture's size, or none for a page that gives no picture in time.
    picture: Option<(u32, u32)>,
    /// The bytes of the picture, when they matter.
    drawn: Mutex<Option<Vec<u8>>>,
    /// What it says of its rest, the next one at each ask while more than one is left. Null is a page that cannot say.
    rests: Mutex<Vec<Value>>,
    /// What the platform tells that it asked for.
    requests: Mutex<Option<Vec<Asked>>>,
    /// What the page script's snapshot says otherwise than below.
    shows: Mutex<Value>,
    /// What `measure` says otherwise, from its asking of this number on.
    measures: Mutex<Option<(usize, Value)>>,
}

impl Scripted {
    fn new(document: &str) -> Self {
        Self {
            asked: Mutex::default(),
            frames: Mutex::new(vec![frame(document)]),
            url: Mutex::new(URL.into()),
            page_height: 600.,
            scroll_y: Mutex::new(0.),
            picture: Some((800, 600)),
            drawn: Mutex::default(),
            rests: Mutex::new(vec![Value::Null]),
            requests: Mutex::default(),
            shows: Mutex::default(),
            measures: Mutex::default(),
        }
    }

    /// A page that is at rest, on a platform that knows of nothing it still asks for.
    fn at_rest(document: &str) -> Self {
        let page = Self::new(document);
        *page.rests.lock().unwrap() = vec![json!({"still": true, "loading": false, "quiet": 500})];
        *page.requests.lock().unwrap() = Some(Vec::new());
        page
    }

    fn note(&self, what: String) {
        self.asked.lock().unwrap().push(what);
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn viewport(&self) -> Value {
        json!({"width": 800, "height": 600, "scrollX": 0, "scrollY": *self.scroll_y.lock().unwrap(),
            "pageWidth": 800, "pageHeight": self.page_height})
    }
}

fn frame(document: &str) -> Frame {
    Frame { url: URL.into(), document: document.into(), ..Frame::default() }
}

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::new(width, height)).write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
    bytes.into_inner()
}

impl Page for Scripted {
    fn frame(&self, _page: PageId) -> Result<Frame, PageError> {
        self.note("frame".into());
        let mut frames = self.frames.lock().unwrap();
        Ok(if frames.len() > 1 { frames.remove(0) } else { frames[0].clone() })
    }
    fn ready(&self, _page: PageId) -> Result<(), PageError> {
        self.note("ready".into());
        Ok(())
    }
    fn script(&self, _page: PageId, operation: &str, args: Value) -> Result<Value, PageError> {
        self.note(format!("{operation} {args}"));
        if operation == "rest" {
            let mut rests = self.rests.lock().unwrap();
            let says = if rests.len() > 1 { rests.remove(0) } else { rests[0].clone() };
            // Words are a page that went away.
            return if says.is_string() { Err(PageError::new("Execution context was destroyed.")) } else { Ok(says) };
        }
        let url = self.url.lock().unwrap().clone();
        let otherwise = |mut said: Value, with: &Value| {
            for (name, value) in with.as_object().into_iter().flatten() {
                said[name] = value.clone();
            }
            said
        };
        Ok(match operation {
            "snapshot" => otherwise(json!({"screenshot": "", "url": url, "title": "A page", "viewport": self.viewport(), "revision": 3,
                "load": {"drawn": true, "idle": true}, "page": {"nodes": [{"id": 1, "role": "heading", "name": "A page", "depth": 0,
                "x": 10, "y": 10, "w": 100, "h": 20}]}}), &self.shows.lock().unwrap()),
            "measure" => {
                let said = json!({"url": url, "viewport": self.viewport(), "revision": 3});
                match &mut *self.measures.lock().unwrap() {
                    Some((0, with)) => otherwise(said, with),
                    Some((more, _)) => { *more -= 1; said }
                    None => said,
                }
            }
            "scroll" if args[3] == 404 => json!(false),
            "scroll" => {
                *self.scroll_y.lock().unwrap() = args[1].as_f64().unwrap();
                json!(true)
            }
            _ => Value::Null,
        })
    }
    fn asked(&self, _page: PageId) -> Option<Vec<Asked>> {
        self.requests.lock().unwrap().clone()
    }
    fn picture(&self, _page: PageId) -> Result<Vec<u8>, PageError> {
        self.note("picture".into());
        let (width, height) = self.picture.ok_or_else(|| PageError::no_answer("No picture came."))?;
        Ok(self.drawn.lock().unwrap().clone().unwrap_or_else(|| jpeg(width, height)))
    }
    fn real_input(&self) -> bool {
        true
    }
    fn input(&self, _input: Input) -> Result<(), PageError> {
        Err(PageError::new("No input here."))
    }
    fn navigate(&self, _to: Navigation) -> Result<Value, PageError> {
        Err(PageError::new("No navigation here."))
    }
    fn tab_state(&self) -> Result<Value, PageError> {
        self.note("tab state".into());
        let forward = self.page_height > 600.;
        Ok(json!({"canGoBack": !forward, "canGoForward": forward}))
    }
    fn tabs(&self) -> Result<Value, PageError> {
        self.note("tabs".into());
        Ok(json!([{"number": 2, "title": "Another", "url": "https://example.org/other", "state": "ready"}]))
    }
    fn tab(&self, _action: &Kind) -> Result<Value, PageError> {
        Err(PageError::new("No tabs here."))
    }
    fn open_research(&self, _urls: Vec<String>) -> Result<Value, PageError> {
        Err(PageError::new("No research here."))
    }
    fn close_research(&self) {}
    fn files(&self, _ask: FileAsk) -> Result<Value, PageError> {
        Err(PageError::new("No files here."))
    }
    fn session_fetch(&self, _request: SessionFetch) -> Result<Value, PageError> {
        Err(PageError::new("No session here."))
    }
    fn session_cookies(&self, _address: &str) -> Result<Value, PageError> {
        Err(PageError::new("No session here."))
    }
    fn looked(&self) {}
}

/// A look at `page`, and what the person was told while it waited.
fn look_at(look: &mut Look, page: &Scripted, survey: bool) -> (Result<Observation, crate::ports::Error>, Vec<Told>) {
    let told = Mutex::new(Vec::new());
    let result = look.observe(page, &Pace::default(), survey, false, &|said| told.lock().unwrap().push(said));
    (result, told.into_inner().unwrap())
}

fn size_of(data_url: &str) -> (u32, u32) {
    let bytes = STANDARD.decode(data_url.strip_prefix("data:image/jpeg;base64,").expect("a JPEG data URL")).unwrap();
    image::load_from_memory(&bytes).unwrap().dimensions()
}

#[test]
fn the_start_page_is_read_as_one_and_nothing_more_is_asked() {
    let page = Scripted::new("d1");
    *page.frames.lock().unwrap() = vec![Frame { start_page: true, ..Frame::default() }];
    let mut look = Look::new();
    let (seen, told) = look_at(&mut look, &page, false);
    let seen = seen.unwrap();
    assert_eq!((seen.url.as_str(), seen.title.as_str()), (BLANK, "Sid start page"));
    assert_eq!(seen.page.unwrap().nodes.len(), 2);
    assert!(seen.notes.iter().any(|note| note.starts_with("Run started at ")), "{:?}", seen.notes);
    assert_eq!(page.asked(), ["frame"]);
    assert!(!look.ready() && told.is_empty());
    assert_eq!(look.observation().map(|(url, _)| url.as_str()), Some(BLANK));
}

#[test]
fn a_page_that_did_not_load_is_said_to_and_not_waited_for() {
    let page = Scripted::new("d1");
    *page.frames.lock().unwrap() = vec![Frame { load_failure: Some("net::ERR_NAME_NOT_RESOLVED".into()), ..frame("d1") }];
    let (seen, _) = look_at(&mut Look::new(), &page, false);
    let error = seen.unwrap_err();
    assert!(error.message.contains("could not open the page (net::ERR_NAME_NOT_RESOLVED)"), "{}", error.message);
    assert_eq!(page.asked(), ["frame"]);
}

#[test]
fn a_look_reads_the_map_takes_the_picture_to_the_viewport_and_leaves_the_cursor() {
    let mut page = Scripted::new("d1");
    // A HiDPI surface: the picture has twice the viewport's pixels, and is brought to its size.
    page.picture = Some((1600, 1200));
    let mut look = Look::new();
    let (seen, told) = look_at(&mut look, &page, false);
    let seen = seen.unwrap();
    assert_eq!(size_of(&seen.screenshot), (800, 600));
    assert_eq!(seen.url, URL);
    assert!(seen.shell.as_ref().is_some_and(|shell| shell.can_go_back && !shell.can_go_forward));
    let asked: Vec<String> = page.asked().into_iter().map(|ask| if ask.starts_with("rest ") { "rest".into() } else { ask }).collect();
    assert_eq!(asked, ["frame", "ready", "rest", "snapshot null", "picture", "measure null", "tab state", "cursor [762.0,558.0,false]"]);
    assert!(look.ready() && told.is_empty());
    assert_eq!(look.layout_revision(), 3);
    assert_eq!(look.document(), Some(&("d1".to_owned(), URL.to_owned())));
    assert_eq!(look.observation().map(|(url, viewport)| (url.as_str(), viewport.width)), Some((URL, 800)));
    // The next look hides the cursor first, and puts it back where it was.
    look_at(&mut look, &page, false).0.unwrap();
    let asked = page.asked();
    assert_eq!((asked.first().map(String::as_str), asked.last().map(String::as_str)), (Some("cursor null"), Some("cursor [762.0,558.0,false]")));
}

#[test]
fn a_page_that_gives_no_picture_is_seen_by_its_map_and_not_asked_again_at_once() {
    let mut page = Scripted::new("d1");
    page.picture = None;
    let mut look = Look::new();
    let seen = look_at(&mut look, &page, false).0.unwrap();
    assert!(seen.screenshot.is_empty());
    assert!(seen.notes.iter().any(|note| note == "The browser could only provide the page map for this look."));
    assert!(page.asked().contains(&"picture".to_owned()));
    let seen = look_at(&mut look, &page, false).0.unwrap();
    assert!(seen.screenshot.is_empty());
    assert!(!page.asked().contains(&"picture".to_owned()), "the picture is paused after one did not come");
}

#[test]
fn a_look_after_a_navigation_waits_for_the_document_it_brings() {
    let page = Scripted::new("d1");
    let mut look = Look::new();
    look_at(&mut look, &page, false).0.unwrap();
    page.asked();
    // The engine still shows the old document at the first try of the next look, and the new one at the second.
    *page.frames.lock().unwrap() = vec![frame("d1"), frame("d2")];
    look.navigated();
    let (seen, told) = look_at(&mut look, &page, false);
    seen.unwrap();
    let asked = page.asked();
    assert_eq!(asked.iter().filter(|ask| *ask == "frame").count(), 2, "{asked:?}");
    assert_eq!(asked.iter().filter(|ask| *ask == "picture").count(), 1, "the old document is not pictured: {asked:?}");
    assert_eq!(look.document().map(|(document, _)| document.as_str()), Some("d2"));
    assert!(told.is_empty(), "a quarter of a second is no wait to tell");
}

/// What the page's rest was asked with (`since`: whether it is a wait after something done to the page), and whether the look says
/// that the page was at rest.
fn rested(look: &mut Look, page: &Scripted) -> (bool, bool) {
    page.asked();
    let seen = look_at(look, page, false).0.unwrap();
    let ask = page.asked().into_iter().find_map(|ask| ask.strip_prefix("rest ").map(str::to_owned)).expect("the page is asked how it is");
    let ask: Value = serde_json::from_str(&ask).unwrap();
    (ask["most"] != 0, seen.load.unwrap().at_rest)
}

#[test]
fn the_look_after_an_action_waits_for_the_page_and_says_that_it_was_at_rest() {
    let page = Scripted::at_rest("d1");
    let mut look = Look::new();
    assert_eq!(rested(&mut look, &page), (true, true), "a page that is new has its loading before it");
    assert_eq!(rested(&mut look, &page), (false, true), "nobody did anything to it since");
    look.touched(std::time::Instant::now(), false);
    assert_eq!(rested(&mut look, &page), (true, true));
    assert_eq!(rested(&mut look, &page), (false, true), "what was done to it is over");
    look.waited(std::time::Instant::now());
    assert_eq!(rested(&mut look, &page), (true, true), "what came during a wait is seen when it is there");
}

#[test]
fn what_was_done_to_a_page_is_over_only_when_it_was_seen_at_rest() {
    let page = Scripted::at_rest("d1");
    let mut look = Look::new();
    look_at(&mut look, &page, false).0.unwrap();
    // A click sends something that is not answered yet: nobody waits for it for ever, and the page is not known to be at rest.
    let began = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(2)).unwrap();
    look.touched(began, false);
    let open = |ms: u64| Asked { began: std::time::Duration::from_millis(ms), ..Asked::default() };
    *page.requests.lock().unwrap() = Some(vec![open(1900)]);
    assert_eq!(rested(&mut look, &page), (true, false));
    // The run waits. What the click sent is still what is waited for, and so the page is not at rest.
    look.waited(std::time::Instant::now());
    assert_eq!(rested(&mut look, &page), (true, false));
    *page.requests.lock().unwrap() = Some(Vec::new());
    assert_eq!(rested(&mut look, &page), (true, true), "it was answered");
    assert_eq!(rested(&mut look, &page), (false, true));
}

#[test]
fn what_is_done_next_is_told_apart_from_what_was_done_before_the_look() {
    let page = Scripted::at_rest("d1");
    let mut look = Look::new();
    let now = std::time::Instant::now;
    let first = now();
    look.touched(first, true);
    look.touched(now(), false);
    let touched = look.touched.unwrap();
    assert!(touched.first == first && touched.last > first && !touched.typed && !touched.seen, "one batch is one touch: {touched:?}");
    *page.requests.lock().unwrap() = None;
    look_at(&mut look, &page, false).0.unwrap();
    assert!(look.touched.unwrap().seen, "it was looked at, and nobody knows whether it was at rest");
    let second = now();
    look.touched(second, false);
    assert!(look.touched.unwrap().first == second && !look.touched.unwrap().seen);
    look.reset_page();
    assert!(look.touched.is_none() && look.looked.is_none(), "another tab is another page");
}

#[test]
fn a_page_that_goes_elsewhere_while_it_is_waited_for_is_looked_at_where_it_went() {
    let page = Scripted::at_rest("d1");
    let mut look = Look::new();
    look_at(&mut look, &page, false).0.unwrap();
    look.touched(std::time::Instant::now(), false);
    // It is asked how it is and goes away: the frame shows the next document from then on.
    *page.rests.lock().unwrap() = vec![json!("gone"), json!({"still": true, "loading": false, "quiet": 500})];
    *page.frames.lock().unwrap() = vec![frame("d1"), frame("d2")];
    let (seen, told) = look_at(&mut look, &page, false);
    assert!(seen.unwrap().load.unwrap().at_rest && told.is_empty());
    assert_eq!(look.document().map(|(document, _)| document.as_str()), Some("d2"));
    assert_eq!(page.asked().iter().filter(|ask| ask.starts_with("rest ")).count(), 2 + 1, "the first look's, and one of each document");
    // One that fails in place says so, as a load that failed.
    look.touched(std::time::Instant::now(), false);
    *page.rests.lock().unwrap() = vec![json!("gone")];
    *page.frames.lock().unwrap() = vec![frame("d2"), Frame { load_failure: Some("net::ERR_FAILED".into()), ..frame("d2") }];
    let error = look_at(&mut look, &page, false).0.unwrap_err();
    assert!(error.message.contains("net::ERR_FAILED"), "{}", error.message);
}

#[test]
fn a_survey_looks_down_a_long_page_and_scrolls_back() {
    let mut page = Scripted::new("d1");
    page.page_height = 2000.;
    let mut look = Look::new();
    let seen = look_at(&mut look, &page, true).0.unwrap();
    assert_eq!(seen.survey.iter().map(|screen| screen.scroll_y).collect::<Vec<_>>(), [0., 480., 960., 1400.]);
    assert!(seen.survey.iter().all(|screen| size_of(&screen.screenshot) == (800, 600)));
    let scrolls: Vec<_> = page.asked().into_iter().filter(|ask| ask.starts_with("scroll ")).collect();
    assert_eq!(scrolls, ["scroll [0.0,480.0,true,null]", "scroll [0.0,960.0,true,null]", "scroll [0.0,1400.0,true,null]", "scroll [0.0,0.0,true,null]"]);
    // A focus the run asked for is looked at first, centred.
    look.focus_survey(vec![1000.]);
    let seen = look_at(&mut look, &page, true).0.unwrap();
    assert!(seen.survey.iter().any(|screen| screen.scroll_y == 760.), "{:?}", seen.survey.iter().map(|screen| screen.scroll_y).collect::<Vec<_>>());
}

#[test]
fn the_page_measured_after_a_look_must_still_be_the_one_seen() {
    let page = Scripted::new("d1");
    let mut look = Look::new();
    look_at(&mut look, &page, false).0.unwrap();
    assert!(look.measured(&page).is_ok());
    let measured = |size: Value| {
        *page.measures.lock().unwrap() = Some((0, json!({"viewport": size})));
        let state = look.measured(&page);
        *page.measures.lock().unwrap() = None;
        state.is_ok()
    };
    assert_eq!([(800, 600), (801, 600), (800, 601)].map(|(width, height)| measured(json!({"width": width, "height": height}))), [true, false, false]);
    *page.url.lock().unwrap() = "https://example.org/b".into();
    assert_eq!(look.measured(&page).unwrap_err(), "The tab changed after Sid looked. A fresh observation is needed.");
    look.reset_page();
    assert!(look.measured(&page).is_ok() && !look.ready() && look.observation().is_none());
}

#[test]
fn a_scroll_is_refused_when_it_cannot_be_made() {
    let page = Scripted::new("d1");
    assert_eq!(scroll(&page, f64::NAN, 0., true, None).unwrap_err(), "The requested scroll position is invalid.");
    assert!(page.asked().is_empty());
    assert!(scroll(&page, 0., f64::INFINITY, true, None).is_err() && page.asked().is_empty());
    scroll(&page, 0., 100., true, Some(4)).unwrap();
    assert_eq!(page.asked(), ["scroll [0.0,100.0,true,4]"]);
    assert_eq!(scroll(&page, 0., 0., true, Some(404)).unwrap_err(), "The scroll target is no longer on the page.");
}

#[test]
fn a_stopped_run_ends_a_look_that_waits() {
    let page = Scripted::new("d1");
    *page.url.lock().unwrap() = BLANK.into();
    let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let started = std::time::Instant::now();
    let error = Look::new().observe(&page, &Pace::new(cancelled), false, false, &|_| {}).unwrap_err();
    assert_eq!(error.message, "Stopped.");
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}
