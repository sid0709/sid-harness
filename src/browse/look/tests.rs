//! A look over a page made of scripts: what it asks of the page, in which order, and what it makes of the answers.

use std::{
    io::Cursor,
    sync::{Arc, Mutex},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::GenericImageView as _;
use serde_json::{Value, json};

use super::{Look, scroll};
use crate::{
    action::Kind,
    browse::{BLANK, FileAsk, Frame, Input, Navigation, Pace, Page, PageError, PageId, SessionFetch},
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
        }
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
        let url = self.url.lock().unwrap().clone();
        Ok(match operation {
            "snapshot" => json!({"screenshot": "", "url": url, "title": "A page", "viewport": self.viewport(), "revision": 3,
                "load": {"drawn": true, "idle": true}, "page": {"nodes": [{"id": 1, "role": "heading", "name": "A page", "depth": 0,
                "x": 10, "y": 10, "w": 100, "h": 20}]}}),
            "measure" => json!({"url": url, "viewport": self.viewport(), "revision": 3}),
            "scroll" => {
                *self.scroll_y.lock().unwrap() = args[1].as_f64().unwrap();
                json!(true)
            }
            _ => Value::Null,
        })
    }
    fn picture(&self, _page: PageId) -> Result<Vec<u8>, PageError> {
        self.note("picture".into());
        let (width, height) = self.picture.ok_or_else(|| PageError::no_answer("No picture came."))?;
        Ok(jpeg(width, height))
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
        Ok(json!({"canGoBack": true, "canGoForward": false}))
    }
    fn tabs(&self) -> Result<Value, PageError> {
        self.note("tabs".into());
        Ok(json!([]))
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
    assert_eq!(page.asked(), ["frame", "ready", "snapshot null", "picture", "measure null", "tab state", "cursor [762.0,558.0,false]"]);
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
    scroll(&page, 0., 100., true, Some(4)).unwrap();
    assert_eq!(page.asked(), ["scroll [0.0,100.0,true,4]"]);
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
