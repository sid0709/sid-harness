//! The page's rest from what a scripted page and a scripted platform say. What a real page does is in `tests/page_rest`.

use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;
use crate::browse::{FileAsk, Frame, Input, Navigation, PageError, SessionFetch};

fn ago(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Asked for `began` milliseconds ago, and come `ended` ago.
fn asked(began: u64, ended: Option<u64>) -> Asked {
    Asked { began: ago(began), ended: ended.map(ago), ..Asked::default() }
}

#[test]
fn only_what_was_asked_for_since_the_page_was_touched_is_waited_for() {
    let since = |list: &[Asked]| net(Some(list), Some(ago(300)), None);
    assert_eq!(since(&[]), Net::Quiet);
    assert_eq!(since(&[asked(200, None)]), Net::Awaited);
    assert_eq!(since(&[asked(200, Some(100))]), Net::Quiet, "it came, and the page has taken it in");
    assert_eq!(since(&[asked(200, Some(40))]), Net::Awaited, "it came only now");
    assert_eq!(since(&[asked(400, None)]), Net::Open, "it was on its way before: not waited for, and it may bring more");
    assert_eq!(net(Some(&[asked(400, None)]), None, None), Net::Awaited, "to a page nobody touched, everything counts");
    assert_eq!(net(Some(&[asked(2000, None)]), Some(ago(3000)), None), Net::Open, "nobody answers it");
    assert_eq!(net(None, Some(ago(300)), None), Net::Untold);
}

#[test]
fn a_channel_that_stays_open_is_not_waited_for_and_may_bring_more() {
    let channel = Asked { stays: true, ..asked(100, None) };
    assert_eq!(net(Some(&[channel]), Some(ago(300)), None), Net::Open);
    assert_eq!(net(Some(&[channel, asked(50, None)]), Some(ago(300)), None), Net::Awaited, "what is asked for beside it is");
    assert_eq!(net(Some(&[Asked { ended: Some(ago(500)), ..channel }]), Some(ago(300)), None), Net::Quiet, "it was closed");
}

#[test]
fn a_page_on_its_way_to_another_document_is_known_as_one() {
    let next = Asked { leaves: true, ..asked(500, None) };
    assert_eq!(net(Some(&[next]), Some(ago(300)), None), Net::Leaving, "whoever sent it there");
    assert_eq!(net(Some(&[Asked { ended: Some(ago(200)), ..next }]), Some(ago(600)), None), Net::Quiet, "it was answered");
    assert_eq!(net(Some(&[Asked { began: ago(5000), ..next }]), Some(ago(6000)), None), Net::Open, "a site that does not answer is not waited for here");
}

#[test]
fn what_a_page_asks_for_by_itself_says_nothing_of_the_touch() {
    // Looked at three seconds ago, touched 200 ms ago: in between it asked every 500 ms.
    let polls: Vec<Asked> = (1..=6).map(|n| asked(n * 500 - 100, Some(n * 500 - 150))).collect();
    let alone = Some((ago(3000), ago(200)));
    assert_eq!(net(Some(&polls), Some(ago(200)), alone), Net::Untold);
    assert_eq!(net(Some(&polls[..1]), Some(ago(200)), alone), Net::Quiet, "once is no habit");
    assert_eq!(net(Some(&polls[..2]), Some(ago(200)), alone), Net::Quiet, "nor is twice in three seconds");
    let channels: Vec<Asked> = polls.iter().map(|one| Asked { stays: true, ..*one }).collect();
    assert_eq!(net(Some(&channels), Some(ago(200)), alone), Net::Quiet, "a channel is opened again and again by many");
    // Only what it asked for between the look and the touch is its own doing: not what the look or the touch brought.
    let brought = [asked(150, Some(110)), asked(140, Some(100)), asked(3400, Some(3300)), asked(3300, Some(3200)), asked(1000, Some(900))];
    assert_eq!(net(Some(&brought), Some(ago(200)), Some((ago(1500), ago(200)))), Net::Quiet);
}

/// A page that answers from a list, the last of it for good, and writes down what it was asked.
struct Scripted {
    asks: Mutex<Vec<Value>>,
    /// What it says of its rest. An error is a page that went away.
    says: Mutex<Vec<Result<Value, &'static str>>>,
    /// What it asked for, as the platform tells it.
    asked: Mutex<Vec<Option<Vec<Asked>>>>,
    /// Which document it shows.
    shows: Mutex<Vec<&'static str>>,
}

impl Scripted {
    fn new(says: Vec<Result<Value, &'static str>>, asked: Vec<Option<Vec<Asked>>>) -> Self {
        Self { asks: Mutex::default(), says: Mutex::new(says), asked: Mutex::new(asked), shows: Mutex::new(vec!["first"]) }
    }
}

fn next<T: Clone>(list: &Mutex<Vec<T>>) -> T {
    let mut list = list.lock().unwrap();
    if list.len() > 1 { list.remove(0) } else { list[0].clone() }
}

impl Page for Scripted {
    fn frame(&self, _: PageId) -> Result<Frame, PageError> {
        Ok(Frame { document: next(&self.shows).into(), ..Frame::default() })
    }
    fn ready(&self, _: PageId) -> Result<(), PageError> {
        Ok(())
    }
    fn script(&self, _: PageId, operation: &str, args: Value) -> Result<Value, PageError> {
        assert_eq!(operation, "rest");
        self.asks.lock().unwrap().push(args);
        next(&self.says).map_err(PageError::new)
    }
    fn asked(&self, _: PageId) -> Option<Vec<Asked>> {
        next(&self.asked)
    }
    fn picture(&self, _: PageId) -> Result<Vec<u8>, PageError> {
        Err(PageError::new("no picture"))
    }
    fn real_input(&self) -> bool {
        true
    }
    fn input(&self, _: Input) -> Result<(), PageError> {
        Ok(())
    }
    fn navigate(&self, _: Navigation) -> Result<Value, PageError> {
        Ok(Value::Null)
    }
    fn tab_state(&self) -> Result<Value, PageError> {
        Ok(Value::Null)
    }
    fn tabs(&self) -> Result<Value, PageError> {
        Ok(Value::Null)
    }
    fn tab(&self, _: &crate::action::Kind) -> Result<Value, PageError> {
        Ok(Value::Null)
    }
    fn open_research(&self, _: Vec<String>) -> Result<Value, PageError> {
        Ok(Value::Null)
    }
    fn close_research(&self) {}
    fn files(&self, _: FileAsk) -> Result<Value, PageError> {
        Ok(Value::Null)
    }
    fn session_fetch(&self, _: SessionFetch) -> Result<Value, PageError> {
        Ok(Value::Null)
    }
    fn session_cookies(&self, _: &str) -> Result<Value, PageError> {
        Ok(Value::Null)
    }
    fn looked(&self) {}
}

fn still() -> Result<Value, &'static str> {
    Ok(json!({"still": true, "restless": false, "loading": false, "quiet": 120}))
}

fn touched(ms: u64) -> Before {
    let at = Instant::now().checked_sub(ago(ms)).unwrap();
    Before { touched: Some(Touched { first: at, last: at, typed: false, seen: false }), looked: at.checked_sub(ago(3000)), new: false }
}

#[test]
fn the_time_nobody_did_anything_in_ends_with_the_first_look_after_a_touch() {
    let mut before = touched(50);
    assert!(before.alone().is_some());
    before.touched.as_mut().unwrap().seen = true;
    assert!(before.alone().is_none(), "what was seen since is what the touch brought");
}

/// What a wait came to, what the page was asked, and whether the person was told that it takes a while.
fn waited(page: &Scripted, before: &Before) -> (Result<Rest, String>, Vec<Value>, bool) {
    let mut told = false;
    let rest = come_to_rest(page, &Pace::default(), before, &mut || told = true);
    (rest, std::mem::take(&mut *page.asks.lock().unwrap()), told)
}

#[test]
fn a_page_at_rest_with_nothing_to_come_is_known_to_be() {
    let page = Scripted::new(vec![still()], vec![Some(Vec::new())]);
    let (rest, asks, told) = waited(&page, &touched(50));
    assert!(rest.unwrap().known && !told);
    let [ask] = &asks[..] else { panic!("{asks:?}") };
    assert_eq!(ask["still"], 100);
    // The time since the touch counts, and the longest wait is the one for a page that was touched.
    assert!((60..=100).contains(&ask["least"].as_u64().unwrap()), "{ask}");
    assert!((700..=800).contains(&ask["most"].as_u64().unwrap()), "{ask}");
    assert_eq!(ask.get("typed"), None);
    // The last two seconds before the touch tell enough of what the page does by itself.
    let alone: Vec<u64> = serde_json::from_value(ask["alone"].clone()).unwrap();
    assert!(alone[0] - alone[1] == 2000 && (50..90).contains(&alone[1]), "{alone:?}");
}

#[test]
fn a_page_nobody_touched_is_only_asked_how_it_is() {
    let page = Scripted::new(vec![Ok(json!({"still": false, "loading": false, "quiet": 10}))], vec![Some(Vec::new())]);
    let (rest, asks, _) = waited(&page, &Before { looked: Some(Instant::now()), ..Before::default() });
    assert!(!rest.unwrap().known);
    assert_eq!((asks.len(), &asks[0]["most"], &asks[0]["least"]), (1, &json!(0), &json!(0)), "{asks:?}");
}

#[test]
fn a_page_new_to_the_run_has_its_loading_before_it() {
    let loading = Ok(json!({"still": false, "loading": true, "quiet": 5}));
    let page = Scripted::new(vec![loading.clone(), loading, still()], vec![Some(Vec::new())]);
    let (rest, asks, _) = waited(&page, &Before { new: true, ..Before::default() });
    assert!(rest.unwrap().known);
    assert_eq!((asks.len(), &asks[0]["most"]), (3, &json!(1000)), "it is asked in turns of a second: {asks:?}");
}

#[test]
fn an_answer_that_is_still_to_come_is_waited_for_and_then_the_page_again() {
    let open = Some(vec![asked(10, None)]);
    let page = Scripted::new(vec![still()], vec![open.clone(), open.clone(), open, Some(vec![asked(60, Some(5))]), Some(vec![asked(200, Some(120))])]);
    let (rest, asks, _) = waited(&page, &touched(50));
    assert!(rest.unwrap().known);
    assert_eq!(asks.len(), 4, "asked again while one is on its way, or has only just come: {asks:?}");
}

#[test]
fn a_platform_that_does_not_tell_leaves_it_unknown_and_the_page_a_little_longer() {
    for told in [None, Some(vec![Asked { stays: true, ..asked(9000, None) }])] {
        let page = Scripted::new(vec![still()], vec![told]);
        let (rest, asks, _) = waited(&page, &touched(50));
        assert!(!rest.unwrap().known);
        assert_eq!((asks.len(), &asks[0]["still"]), (1, &json!(250)));
        assert!(asks[0]["least"].as_u64().unwrap() > 200, "{asks:?}");
    }
}

#[test]
fn something_typed_gives_the_page_time_for_its_suggestions() {
    let page = Scripted::new(vec![still()], vec![Some(Vec::new())]);
    let mut before = touched(50);
    before.touched.as_mut().unwrap().typed = true;
    let (_, asks, _) = waited(&page, &before);
    assert!((300..=350).contains(&asks[0]["typed"].as_u64().unwrap()), "{asks:?}");
}

#[test]
fn a_page_that_is_never_still_costs_its_limit_and_no_more() {
    let page = Scripted::new(vec![Ok(json!({"still": false, "loading": false, "quiet": 3}))], vec![Some(Vec::new())]);
    let began = Instant::now();
    let (rest, _, told) = waited(&page, &touched(0));
    assert!(!rest.unwrap().known && !told);
    assert!((MOST..MOST + ago(400)).contains(&began.elapsed()), "{:?}", began.elapsed());
    // One that says it never is, is not waited for to be, and is not known to be at rest either.
    let page = Scripted::new(vec![Ok(json!({"still": true, "restless": true, "loading": false, "quiet": 3}))], vec![Some(Vec::new())]);
    let (rest, asks, _) = waited(&page, &touched(0));
    assert_eq!((rest.unwrap().known, asks.len()), (false, 1));
}

#[test]
fn a_page_that_stands_still_while_it_loads_is_not_waited_for_to_the_end() {
    // Something it asked for has not come, and it has not moved for long: what it shows is what it has.
    let page = Scripted::new(vec![Ok(json!({"still": true, "loading": false, "quiet": 850}))], vec![Some(vec![asked(900, None)])]);
    let (rest, asks, _) = waited(&page, &Before { new: true, ..Before::default() });
    assert_eq!((rest.unwrap().known, asks.len()), (false, 1));
}

/// What is still open is let be only on a page that loads, is whole and has stood for long: one that was touched is waited for.
#[test]
fn what_a_page_still_asks_for_is_let_be_only_while_it_loads() {
    let open = || vec![Some(vec![asked(10, None)]), Some(vec![asked(10, None)]), Some(vec![asked(10, None)]), Some(Vec::new())];
    let says = |loading: bool, quiet: u64| Ok(json!({"still": true, "loading": loading, "quiet": quiet}));
    let new = Before { new: true, ..Before::default() };
    let asks = |says: Vec<Result<Value, &'static str>>, before: &Before| {
        let (rest, asks, _) = waited(&Scripted::new(says, open()), before);
        (rest.unwrap().known, asks.len())
    };
    assert_eq!(asks(vec![says(false, 850)], &new), (false, 1), "it shows what it has");
    assert_eq!(asks(vec![says(false, 700)], &new), (true, 3), "not for long enough yet");
    assert_eq!(asks(vec![says(false, 850)], &touched(50)), (true, 3), "an answer to the touch is still to come");
    // One that turns out to load is given a loading page's time, and is not known to be at rest while a part of it is missing.
    assert_eq!(asks(vec![says(true, 850), says(false, 850)], &touched(50)), (false, 2));
    let (rest, asked, _) = waited(&Scripted::new(vec![says(true, 850)], vec![Some(Vec::new())]), &touched(50));
    assert_eq!((rest.unwrap().known, asked.len()), (false, 1));
}

#[test]
fn a_page_that_goes_away_or_cannot_say_is_no_wait() {
    let page = Scripted::new(vec![Err("Execution context was destroyed.")], vec![Some(Vec::new())]);
    assert_eq!(waited(&page, &touched(0)).0.unwrap_err(), "Execution context was destroyed.");
    let page = Scripted::new(vec![Ok(Value::Null)], vec![Some(Vec::new())]);
    assert_eq!(waited(&page, &touched(0)).0.unwrap(), Rest::default());
}

#[test]
fn a_page_on_its_way_elsewhere_is_not_asked_and_the_person_is_told_when_it_takes_long() {
    let page = Scripted::new(vec![Err("gone")], vec![Some(vec![Asked { leaves: true, ..asked(10, None) }])]);
    let began = Instant::now();
    let (rest, asks, told) = waited(&page, &touched(0));
    assert_eq!(rest.unwrap_err(), "gone", "it is asked once its time is over");
    assert!(began.elapsed() >= MOST_LOADING && asks.len() == 1 && told);
    // Once it is answered the page is asked at once.
    let next = Asked { leaves: true, ..asked(10, None) };
    let page = Scripted::new(vec![still()], vec![Some(vec![next]), Some(vec![next]), Some(Vec::new())]);
    let began = Instant::now();
    let (rest, asks, told) = waited(&page, &touched(0));
    assert!(rest.unwrap().known && asks.len() == 1 && !told && (AGAIN * 2..MOST).contains(&began.elapsed()), "{:?}", began.elapsed());
}

/// How long a planned wait of `ms` took, and whether it was over before its time.
fn planned(page: &Scripted, ms: u64) -> (bool, Duration) {
    let began = Instant::now();
    let over = wait_for_news(page, &Pace::default(), ago(ms)).unwrap();
    (over, began.elapsed())
}

fn says(still: bool, quiet: u64) -> Result<Value, &'static str> {
    Ok(json!({"still": still, "restless": false, "loading": false, "quiet": quiet}))
}

#[test]
fn a_planned_wait_is_over_once_what_it_waits_for_has_come() {
    // The page stood still before the wait, then something changed, then it stands still again.
    let page = Scripted::new(vec![says(true, 9000), says(false, 40), says(true, 200)], vec![Some(Vec::new())]);
    let (over, took) = planned(&page, 5000);
    assert!(over && (WATCH * 3..WATCH * 3 + ago(400)).contains(&took), "{took:?}");
    assert_eq!(page.asks.lock().unwrap()[0], json!({"still": 1500, "most": 0}), "it is asked how it is, and does not wait itself");
    // It asked for something with the change: that is waited for first.
    let page = Scripted::new(vec![says(true, 100)], vec![Some(vec![asked(90, None)]), Some(vec![asked(300, Some(20))]), Some(vec![asked(600, Some(300))])]);
    let (over, took) = planned(&page, 5000);
    assert!(over && took >= WATCH * 3 && page.asks.lock().unwrap().len() == 1, "{took:?}");
    // Another document.
    let page = Scripted { shows: Mutex::new(vec!["first", "first", "second"]), ..Scripted::new(vec![says(true, 9000)], vec![Some(Vec::new())]) };
    let (over, took) = planned(&page, 5000);
    assert!(over && took < WATCH * 2 + ago(400), "{took:?}");
}

#[test]
fn a_planned_wait_takes_its_time_where_nothing_shows_that_it_came() {
    let quiet = || vec![Some(Vec::new())];
    let restless = Ok(json!({"still": true, "restless": true, "loading": false, "quiet": 10}));
    let pages = [
        ("the page stays as it is", Scripted::new(vec![says(true, 9000)], quiet())),
        ("it goes on changing", Scripted::new(vec![says(false, 300)], quiet())),
        ("it never rests", Scripted::new(vec![restless], quiet())),
        ("an answer is still to come", Scripted::new(vec![says(true, 10)], vec![Some(vec![asked(90, None)])])),
        ("the platform does not tell", Scripted::new(vec![says(true, 10)], vec![None])),
        ("the page cannot say", Scripted::new(vec![Err("gone"), Ok(Value::Null)], quiet())),
    ];
    std::thread::scope(|scope| {
        for (why, page) in &pages {
            scope.spawn(move || {
                let (over, took) = planned(page, 1800);
                assert!(!over && (ago(1800)..ago(2300)).contains(&took), "{why}: {took:?}");
            });
        }
    });
    // A short one is not worth asking.
    let page = Scripted::new(vec![says(true, 10)], quiet());
    let (over, took) = planned(&page, 300);
    assert!(!over && took >= ago(300) && page.asks.lock().unwrap().is_empty());
}
