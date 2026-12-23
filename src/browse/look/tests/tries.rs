//! One try of a look: what it is given up for, to be made again, and what it leaves for the next one.

use std::time::{Duration, Instant};

use super::super::ObservationError;
use super::*;

/// One try at `page`, for a look that began `after` ago: how it ended, and in which part of it.
fn one_try(look: &mut Look, page: &Scripted, survey: bool, after: u64) -> (&'static str, String, &'static str) {
    let began = Instant::now().checked_sub(Duration::from_millis(after)).unwrap();
    let (how, words) = match look.observe_once(page, &Pace::default(), survey, began, &mut || {}) {
        Ok(seen) => ("seen", seen.url),
        Err(ObservationError::Retry(why)) => ("again", why),
        Err(ObservationError::Leaving(why)) => ("leaving", why),
        Err(ObservationError::LoadFailed(why)) => ("failed", why),
    };
    (how, words, look.phase)
}

/// A page that shows nothing to read yet, or another thing than a moment ago, is looked at again; what only takes long to be whole is
/// waited for a while, and then seen as it is.
#[test]
fn a_page_that_cannot_be_read_yet_is_looked_at_again() {
    let viewport = |width: u32, height: u32| json!({"width": width, "height": height, "scrollX": 0, "scrollY": 0, "pageWidth": 800, "pageHeight": 600});
    let loading = "The page is still loading.";
    let changed = "The page changed during observation.";
    for (shows, measures, first, later, why, phase) in [
        (json!({"load": {"drawn": false, "idle": true}}), json!({}), "again", "again", loading, "snapshot"),
        (json!({"url": BLANK}), json!({}), "again", "again", loading, "snapshot"),
        (json!({"load": {"drawn": true, "idle": false}}), json!({}), "again", "seen", loading, "snapshot"),
        (json!({"frame": {"timedOut": true}}), json!({}), "again", "seen", loading, "snapshot"),
        (json!({"frame": {"timedOut": false}}), json!({}), "seen", "seen", "", ""),
        (json!({"url": "chrome://settings"}), json!({}), "again", "again", "Sid needs a regular web page to continue.", "snapshot"),
        (json!({"viewport": viewport(0, 0)}), json!({}), "again", "again", "The browser reported an empty viewport.", "snapshot"),
        (json!({}), json!({"url": "https://example.org/b"}), "again", "again", changed, "measure"),
        (json!({}), json!({"viewport": viewport(799, 600)}), "again", "again", changed, "measure"),
        (json!({}), json!({"viewport": viewport(800, 599)}), "again", "again", changed, "measure"),
    ] {
        let page = Scripted::at_rest("d1");
        *page.shows.lock().unwrap() = shows.clone();
        *page.measures.lock().unwrap() = Some((0, measures.clone()));
        let tried = [0, 1500].map(|after| one_try(&mut Look::new(), &page, false, after));
        assert_eq!([tried[0].0, tried[1].0], [first, later], "{shows} {measures}: {tried:?}");
        if first == "again" {
            assert_eq!((tried[0].1.as_str(), tried[0].2), (why, phase), "{shows} {measures}");
        }
    }
}

/// While a navigation is on its way, the document before it is neither waited for nor pictured; whether the platform knows of the next
/// one tells how soon it is worth asking again. The one it brings is waited for as any new page.
#[test]
fn the_document_before_a_navigation_is_no_page_to_wait_for() {
    let page = Scripted::at_rest("d1");
    let mut look = Look::new();
    assert_eq!(one_try(&mut look, &page, false, 0).0, "seen");
    let next = |leaves: bool, ended: Option<u64>| Asked { leaves, began: Duration::from_millis(40), ended: ended.map(Duration::from_millis), ..Asked::default() };
    let waiting = "Waiting for the browser to commit the navigation.";
    for (requests, how, phase) in [(vec![next(true, None)], "leaving", "rest"), (vec![next(true, Some(5))], "again", "snapshot"), (vec![next(false, None)], "again", "snapshot"), (vec![], "again", "snapshot")] {
        look.navigated();
        *page.requests.lock().unwrap() = Some(requests);
        page.asked();
        assert_eq!(one_try(&mut look, &page, false, 0), (how, waiting.to_owned(), phase));
        assert!(!page.asked().iter().any(|ask| ask.starts_with("rest ") || ask == "picture"));
    }
    // Another address in the same document is where it went.
    *page.url.lock().unwrap() = "https://example.org/a#more".into();
    assert_eq!(one_try(&mut look, &page, false, 0).0, "seen");
    look.navigated();
    *page.frames.lock().unwrap() = vec![frame("d2")];
    page.asked();
    assert_eq!(one_try(&mut look, &page, false, 0).0, "seen");
    assert!(page.asked().iter().any(|ask| ask.starts_with("rest ")), "a new page is waited for");
    // It came: the same document is no longer one to go from.
    assert_eq!(one_try(&mut look, &page, false, 0).0, "seen");
}

/// A page that cannot be asked how it is, though it is the same one, is looked at as it is. A run that was stopped meanwhile looks no more.
#[test]
fn a_page_that_cannot_say_how_it_is_is_seen_as_it_is() {
    let page = Scripted::at_rest("d1");
    *page.rests.lock().unwrap() = vec![json!("no answer")];
    let mut look = Look::new();
    let seen = look.observe_once(&page, &Pace::default(), false, Instant::now(), &mut || {}).ok().expect("it is seen");
    assert!(!seen.load.unwrap().at_rest);
    let stopped = Pace::new(Arc::new(std::sync::atomic::AtomicBool::new(true)));
    let page = Scripted::at_rest("d1");
    assert!(Look::new().observe_once(&page, &stopped, false, Instant::now(), &mut || {}).is_err());
    assert!(!page.asked().iter().any(|ask| ask.starts_with("snapshot")));
}

/// What a look tells its diagnostics of the wait and of the picture, by which a run's time is read afterwards.
#[test]
fn a_look_tells_how_long_it_waited_and_whether_it_has_a_picture() {
    let told = Arc::new(Mutex::new(Vec::new()));
    let mut look = Look::new();
    let kept = told.clone();
    look.diagnostics = Some(Arc::new(move |line| kept.lock().unwrap().push(line)));
    let mut page = Scripted::at_rest("d1");
    *page.shows.lock().unwrap() = json!({"frame": {"timedOut": false}});
    let seen = look_at(&mut look, &page, false).0.unwrap();
    assert!(seen.frame.as_ref().unwrap()["captureMs"].is_u64() && seen.frame.unwrap()["captured"] == true);
    page.picture = None;
    look.touched(Instant::now(), false);
    assert_eq!(look_at(&mut look, &page, false).0.unwrap().frame.unwrap()["captured"], false);
    let lines = std::mem::take(&mut *told.lock().unwrap());
    let rests: Vec<_> = lines.iter().filter(|line| line["phase"] == "observe.rest").map(|line| [&line["known"], &line["touched"], &line["new"]]).collect();
    assert_eq!(rests, [[&json!(true), &json!(false), &json!(true)], [&json!(true), &json!(true), &json!(false)]]);
    assert!(lines.iter().filter(|line| line["phase"] == "observe.attempt").all(|line| line["at"] == "measure" && line["ok"] == true), "{lines:?}");
}

/// The picture of the viewport's own size is the page's own, and not made anew.
#[test]
fn a_picture_of_the_right_size_is_the_one_the_page_gave() {
    let page = Scripted::at_rest("d1");
    let mut own = jpeg(800, 600);
    own.extend_from_slice(b"its own end");
    *page.drawn.lock().unwrap() = Some(own.clone());
    let seen = look_at(&mut Look::new(), &page, false).0.unwrap();
    assert_eq!(seen.screenshot, format!("data:image/jpeg;base64,{}", STANDARD.encode(&own)));
}

/// The cursor stands where it was last moved to, and what a tab left is not taken for what another one has.
#[test]
fn another_tab_is_begun_with_nothing_of_the_one_before() {
    let page = Scripted::at_rest("d1");
    let mut look = Look::new();
    look.move_cursor(&page, 100., 200., true);
    assert!(page.asked().is_empty() && look.ready_to_act().is_err(), "nothing is asked of a page before a look");
    look_at(&mut look, &page, false).0.unwrap();
    assert!(look.ready_to_act().is_ok());
    look.move_cursor(&page, 100., 200., true);
    let left_at = |look: &mut Look, page: &Scripted| {
        page.asked();
        look_at(look, page, false).0.unwrap();
        page.asked().pop().unwrap()
    };
    assert_eq!(left_at(&mut look, &page), "cursor [100.0,200.0,false]");
    // What the page asks for by itself is told from the time between a look and what is done next.
    look.touched(Instant::now(), false);
    page.asked();
    look_at(&mut look, &page, false).0.unwrap();
    assert!(page.asked().iter().any(|ask| ask.starts_with("rest ") && ask.contains("alone")));
    look.navigated();
    look.reset_page();
    assert!(!look.ready() && look.document().is_none() && look.layout_revision() == 0);
    assert_eq!(left_at(&mut look, &page), "cursor [762.0,558.0,false]", "the same document, in a tab the run goes to and waits for nothing in");
    // So does the page a new tab shows, which has no script of its own.
    look.move_cursor(&page, 100., 200., false);
    look.navigated();
    *page.frames.lock().unwrap() = vec![Frame { start_page: true, ..Frame::default() }];
    look_at(&mut look, &page, false).0.unwrap();
    assert!(!look.ready() && look.document().is_none());
    *page.frames.lock().unwrap() = vec![frame("d1")];
    assert_eq!(left_at(&mut look, &page), "cursor [762.0,558.0,false]");
}

/// A survey goes down the page in order, with the picture it has where the page stands, and ends when the page goes elsewhere.
#[test]
fn a_survey_is_in_order_and_of_one_page() {
    let mut page = Scripted::at_rest("d1");
    page.page_height = 2000.;
    *page.scroll_y.lock().unwrap() = 480.;
    let mut look = Look::new();
    look.focus_survey(vec![f64::NAN, 1000.]);
    let seen = look_at(&mut look, &page, true).0.unwrap();
    assert_eq!(seen.survey.iter().map(|screen| screen.scroll_y).collect::<Vec<_>>(), [0., 480., 760., 960., 1400.]);
    let scrolls: Vec<_> = page.asked().into_iter().filter(|ask| ask.starts_with("scroll ")).collect();
    assert_eq!(scrolls, [0, 760, 960, 1400, 480].map(|y| format!("scroll [0.0,{y}.0,true,null]")));
    *page.measures.lock().unwrap() = Some((2, json!({"url": "https://example.org/b"})));
    assert_eq!(one_try(&mut look, &page, true, 0), ("again", "The page navigated during the survey.".to_owned(), "capture"));
    assert_eq!(*page.scroll_y.lock().unwrap(), 480., "it is left where it stood");
}

/// The browser's own buttons and the run's tabs are told with a look, and the cursor stands on what is to be seen.
#[test]
fn a_look_has_the_browsers_buttons_and_the_tabs_that_are_asked_for() {
    let mut page = Scripted::at_rest("d1");
    let mut look = Look::new();
    let seen = look_at(&mut look, &page, false).0.unwrap();
    let shell = seen.shell.unwrap();
    assert_eq!((shell.can_go_back, shell.can_go_forward, shell.loading, seen.tabs.len()), (true, false, false, 0));
    page.page_height = 900.;
    let seen = look.observe(&page, &Pace::default(), false, true, &|_| {}).unwrap();
    let shell = seen.shell.unwrap();
    assert_eq!((shell.can_go_back, shell.can_go_forward, seen.tabs.len()), (false, true, 1));
    for (x, y, stands) in [(900., 700., "[799.0,599.0,false]"), (-5., -1., "[0.0,0.0,false]")] {
        look.move_cursor(&page, x, y, false);
        page.asked();
        look_at(&mut look, &page, false).0.unwrap();
        assert_eq!(page.asked().pop().unwrap(), format!("cursor {stands}"));
    }
}

/// A page that is long in coming is told once, and seen as it is by then. Its buttons say that it still loads.
#[test]
fn a_page_that_takes_long_is_told_to_the_person_once() {
    let page = Scripted::at_rest("d1");
    *page.shows.lock().unwrap() = json!({"load": {"drawn": true, "idle": false}});
    let lines = Arc::new(Mutex::new(Vec::new()));
    let kept = lines.clone();
    let mut look = Look::new();
    look.diagnostics = Some(Arc::new(move |line: Value| kept.lock().unwrap().push(line)));
    let (seen, told) = look_at(&mut look, &page, false);
    assert!(seen.unwrap().shell.unwrap().loading);
    assert!(matches!(&told[..], [Told::Progress(words)] if words == "Waiting for the page to load"), "{told:?}");
    let tries: Vec<Value> = lines.lock().unwrap().iter().filter(|line| line["phase"] == "observe.attempt").map(|line| line["attempt"].clone()).collect();
    assert_eq!(tries, (1..=tries.len()).map(|at| json!(at)).collect::<Vec<_>>());
    assert!(tries.len() > 3);
}
