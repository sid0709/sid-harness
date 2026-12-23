//! When a run looks at its page (`browse/rest.rs`, `see/page_rest.js`), in a real browser: what an action brings is on the map of the
//! next look, however it comes, and a page that never rests costs its limit and no more. The pages are made up. Run with
//! `cargo test --test page_rest`; `-- --ignored --nocapture measured` prints what each kind of page costs in time and in calls.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use sid_harness::{
    action::Action,
    browse::{Pace, Tab},
    mission::Teller,
    observe::Observation,
    ports::Browser,
};

#[path = "../chromium.rs"]
mod chromium;
mod measured;

use chromium::Chromium;

const DESK: &str = "https://desk.example/";
const HTML: &str = "text/html; charset=utf-8";
const WORDS: &str = "text/plain";

/// What the made-up sites answer, and after how many milliseconds.
const ANSWERED: [(&str, u64, &str, &str); 15] = [
    ("https://desk.example/", 0, include_str!("../pages/rest/desk.html"), HTML),
    ("https://desk.example/prices", 300, "Bread costs three", WORDS),
    ("https://desk.example/stock", 250, "bread", WORDS),
    ("https://desk.example/stock-of-bread", 250, "Nine loaves left", WORDS),
    ("https://desk.example/order", 900, "Your order is on its way", WORDS),
    ("https://desk.example/editor.js", 200, "document.getElementById('chunk').textContent = 'Editor ready'", "text/javascript"),
    ("https://desk.example/cities", 150, "Fresno,Fremont", WORDS),
    ("https://desk.example/news", 60, "nothing new", WORDS),
    ("https://desk.example/later", 30_000, "at last", WORDS),
    ("https://desk.example/slow", 700, "<title>Next</title><h1>Second page</h1><p>Here at last</p>", HTML),
    ("https://desk.example/shop", 0, include_str!("../pages/rest/shop.html"), HTML),
    ("https://desk.example/goods", 600, "Lamps and chairs", WORDS),
    ("https://desk.example/late-goods", 5000, "Lamps and chairs", WORDS),
    ("https://bank.example/", 0, include_str!("../pages/rest/bank.html"), HTML),
    ("https://bank.example/agrees", 200, "The bank agrees", WORDS),
];

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// A browser on one of the made-up pages, and the calls it is asked.
struct Desk {
    tab: Tab,
    calls: Arc<Mutex<Vec<String>>>,
}

impl Desk {
    fn on(address: &str) -> Self {
        Self::through(address, |browser| browser)
    }

    /// The browser as `made` changes it.
    fn through(address: &str, made: impl FnOnce(Chromium) -> Chromium) -> Self {
        let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/browser/browser.mjs");
        let browser = Chromium::launch(&helper).expect("Chromium did not start: run npm install in tests/browser");
        for (url, after, body, kind) in ANSWERED {
            browser.fixture_after(ms(after), url, body, kind).unwrap();
        }
        let browser = made(browser);
        let calls = browser.calls();
        let mut tab = Tab::new(Box::new(browser), Pace::default(), Teller::new(|_| {}));
        tab.open(address).expect("the page did not open");
        Self { tab, calls }
    }

    fn look(&mut self) -> Observation {
        self.tab.observe(false).expect("the page was not read")
    }

    /// A look at the page, with how long it was until it read the page for the last time, and how many calls came until then. The
    /// picture, which costs a browser with no screen far more than one that has one, comes after that.
    fn timed(&mut self) -> (Observation, Duration, usize) {
        let calls = self.calls.clone();
        let (first, began, over) = (calls.lock().unwrap().len(), Instant::now(), AtomicBool::new(false));
        std::thread::scope(|scope| {
            let watch = scope.spawn(|| {
                let (mut seen, mut read) = (first, (Duration::ZERO, 0));
                while !over.load(Ordering::Relaxed) {
                    let now = calls.lock().unwrap();
                    if let Some(at) = now[seen..].iter().rposition(|call| call.contains("(\\\"snapshot\\\", null)")) {
                        read = (began.elapsed(), seen + at + 1 - first);
                    }
                    seen = now.len();
                    drop(now);
                    std::thread::sleep(ms(1));
                }
                read
            });
            let look = self.look();
            over.store(true, Ordering::Relaxed);
            let (after, asked) = watch.join().unwrap();
            (look, after, asked)
        })
    }

    /// Does it, `alone` after a look: a model takes its time to answer, and nobody touches the page meanwhile.
    fn does(&mut self, alone: Duration, does: &Does) {
        let before = self.look();
        std::thread::sleep(alone);
        let results = self.tab.act(&actions(&before, does)).unwrap();
        assert!(results.iter().all(|result| result.ok), "{results:?}");
    }

    /// Does it, and gives the look after it with how long it was until that read the page.
    fn after(&mut self, does: &Does) -> (Observation, Duration) {
        self.does(Duration::ZERO, does);
        let (seen, took, _) = self.timed();
        (seen, took)
    }
}

fn shows(look: &Observation, words: &str) -> bool {
    look.page.as_ref().is_some_and(|page| page.nodes.iter().any(|node| node.name.contains(words) || node.value.contains(words)))
}

fn at_rest(look: &Observation) -> bool {
    look.load.as_ref().is_some_and(|load| load.at_rest)
}

/// What is done to a control of the page, by its name.
enum Does<'a> {
    Clicks(&'a str),
    /// Types into it, and leaves it with the tab key when it is to be left.
    Types(&'a str, &'a str, bool),
}
use Does::{Clicks, Types};

fn actions(look: &Observation, does: &Does) -> Vec<Action> {
    let (Clicks(name) | Types(name, ..)) = does;
    let node = look.page.as_ref().unwrap().nodes.iter().find(|node| node.is_control() && node.name == *name).unwrap_or_else(|| panic!("no control {name:?}"));
    let target = json!({"id": node.id, "role": node.role, "name": node.name, "frame": node.frame});
    let (x, y) = (node.x + node.w / 2., node.y + node.h / 2.);
    let mut list = vec![json!({"id": "a1", "kind": "click", "x": x, "y": y, "label": name, "target": target})];
    if let Types(_, text, left) = does {
        list.push(json!({"id": "a2", "kind": "type", "text": text, "label": name, "target": target}));
        list.extend(left.then(|| json!({"id": "a3", "kind": "key", "keys": "Tab"})));
    }
    serde_json::from_value(json!(list)).unwrap()
}

/// What is done to the desk, and what is on it once that has come.
const ANSWERS: [(Does, &str); 9] = [
    (Clicks("Count"), "One counted"),
    (Clicks("Sort"), "Sorted by name"),
    (Clicks("Load prices"), "Bread costs three"),
    (Clicks("Load stock"), "Nine loaves left"),
    (Clicks("Send order"), "Your order is on its way"),
    (Clicks("Open editor"), "Editor ready"),
    (Clicks("More options"), "Gift wrapping"),
    (Types("Postal code", "12", true), "That code has too few digits"),
    (Types("City", "Fre", false), "Fremont"),
];

#[test]
fn what_an_action_brings_is_on_the_next_look_however_it_comes() {
    let mut desk = Desk::on(DESK);
    for (does, brings) in &ANSWERS {
        let (seen, took) = desk.after(does);
        assert!(shows(&seen, brings), "{brings:?} was not waited for ({took:?})");
        assert!(at_rest(&seen), "{brings:?} was there, and nothing else to come");
    }
    let (seen, _) = desk.after(&Clicks("Close offer"));
    assert!(!shows(&seen, "Ten percent off"), "the dialog was on its way out");
    let (seen, _) = desk.after(&Clicks("Next page"));
    assert!(shows(&seen, "Here at last"), "the next page was on its way: {}", seen.url);
}

#[test]
fn what_a_page_does_all_the_time_is_not_waited_for() {
    for does in ["polls", "waits", "moves", "grows"] {
        let mut desk = Desk::on(&format!("{DESK}?does={does}"));
        desk.does(ms(1500), &Clicks("Count"));
        let (seen, took, _) = desk.timed();
        assert!(shows(&seen, "One counted"), "{does}");
        assert!(took < ms(780), "a page that {does} is not waited for: {took:?}");
        // Something may still come to it that nobody can tell of, unless what it does shows on it only.
        assert_eq!(at_rest(&seen), does == "moves", "{does}");
    }
}

/// A frame of another site is a part of what a look reads, and the browser tells nothing of what it asks for.
#[test]
fn what_an_action_in_a_frame_of_another_site_brings_is_on_the_next_look() {
    let mut desk = Desk::on(&format!("{DESK}?does=frames"));
    let (seen, _) = desk.after(&Clicks("Ask the bank"));
    assert!(shows(&seen, "The bank agrees"), "{:?}", seen.page);
    assert!(!at_rest(&seen), "more may come to the frame that nobody can tell of");
    let (seen, _) = desk.after(&Clicks("Load prices"));
    assert!(shows(&seen, "Bread costs three"));
    assert!(at_rest(&seen), "of the page itself the run is told again");
}

/// A platform that knows nothing of the page's requests, as a phone's web view, gives the page a little longer.
#[test]
fn a_page_whose_requests_nobody_knows_is_given_a_little_longer() {
    let mut desk = Desk::through(DESK, Chromium::without_real_input);
    for (does, brings) in &ANSWERS[..2] {
        let (seen, took) = desk.after(does);
        assert!(shows(&seen, brings) && took >= ms(200), "{brings:?} {took:?}");
        assert!(!at_rest(&seen), "nobody knows what is still to come");
    }
}

/// A request that nobody answers goes with the page that made it, and the browser may never tell its end.
#[test]
fn what_the_page_before_it_asked_for_is_not_waited_for() {
    let mut desk = Desk::on(&format!("{DESK}?does=waits"));
    assert!(!at_rest(&desk.look()), "an answer may still come to it");
    desk.tab.open("https://bank.example/").unwrap();
    let seen = desk.look();
    assert!(shows(&seen, "Ask the bank"), "{:?}", seen.page);
    assert!(at_rest(&seen));
}

#[test]
fn a_page_that_builds_itself_is_looked_at_when_it_is_there() {
    let mut desk = Desk::on(&format!("{DESK}shop"));
    let seen = desk.look();
    assert!(shows(&seen, "Lamps and chairs"), "{:?}", seen.page);
    assert!(at_rest(&seen));
    // What takes long is not waited out here, and the look says that the page is not at rest: the run asks whether it still loads.
    desk.tab.open(&format!("{DESK}shop?late-")).unwrap();
    let began = Instant::now();
    let (seen, took, _) = desk.timed();
    assert!(shows(&seen, "Shop") && !shows(&seen, "Lamps and chairs"));
    assert!(took < ms(2500), "{took:?}");
    assert!(!at_rest(&seen));
    // A wait does not end what the page is waiting for: it is at rest once the goods are there, and never before.
    while began.elapsed() < ms(15_000) {
        desk.tab.act(&[serde_json::from_value(json!({"id": "w1", "kind": "wait", "ms": 300})).unwrap()]).unwrap();
        let seen = desk.look();
        if at_rest(&seen) {
            assert!(shows(&seen, "Lamps and chairs"));
            return;
        }
    }
    panic!("the page never came to rest");
}
