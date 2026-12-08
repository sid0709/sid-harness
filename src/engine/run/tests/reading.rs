//! Pages read out of sight are told whole, and a page the browser has drawn nothing of is waited for, then told to the model, before the run
//! is ended for it.

use std::sync::{Arc, Mutex};

use super::*;
use crate::observe::ReadPage;
use crate::page::{PageMap, PageNode};

const WORKING: &str = r#"{"status":"working","message":"Reading.","actions":[{"kind":"wait","ms":100}]}"#;

/// A model that takes in at most `limit` characters beyond its system prompt (whatever size that has): a longer request is refused as a
/// provider refuses a context too long.
struct Takes {
    limit: usize,
    sent: Arc<Mutex<Vec<String>>>,
}

impl Model for Takes {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let beyond_system: usize = request.messages.iter().skip(1).map(|message| message.text.len()).sum();
        self.sent.lock().unwrap().push(request.messages.last().map(|message| message.text.clone()).unwrap_or_default());
        if beyond_system > self.limit {
            return Err(Error::new(ErrorKind::ContextWindow, "prompt is too long"));
        }
        Ok(ModelResponse { content: WORKING.to_string(), ..Default::default() })
    }

    fn name(&self) -> &str {
        "takes"
    }
}

/// A page of 400 lines of about 150 characters each: some 60,000 in all.
fn long_page(tag: &str) -> PageMap {
    PageMap { nodes: (1..=400).map(|i| PageNode { id: i, role: "text".into(), name: format!("{tag} line {i:03}: {}", "x".repeat(120)), w: 10.0, h: 10.0, ..Default::default() }).collect() }
}

fn dom_task() -> Task {
    let mut task = Task::new("compare the three models");
    task.mode = crate::task::Mode::Dom;
    task
}

/// Three pages read at once were each cut to a third of 30 KB, which left out the half of the table a run had read them for, and the
/// run opened the pages one after another instead. They are told whole; only once the provider has said that it is too much are they
/// told less, and the model reads in them that they are cut.
#[test]
fn the_pages_read_out_of_sight_are_told_whole_and_less_only_when_the_provider_refuses() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Takes { limit: 70_000, sent: sent.clone() }));
    let id = agent.start(dom_task(), Profile::default());
    let mut obs = look();
    obs.url = "https://example.test/".into();
    obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "Compare".into(), w: 10.0, h: 10.0, ..Default::default() }] });
    obs.pages_read = ["a", "b", "c"]
        .iter()
        .map(|tag| ReadPage { asked: format!("https://example.test/{tag}"), url: format!("https://example.test/{tag}"), title: tag.to_string(), page: Some(long_page(tag)), ..Default::default() })
        .collect();
    let step = agent.step(&id, obs).unwrap();
    assert_eq!(step.status, Status::Working, "{:?}", step.stop);
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 3, "the whole, a share of 120 KB, a share of 30 KB");
    // The first try has every line of every page; the last has less of each, and says so.
    assert!(sent[0].contains("c line 400") && sent[0].contains("a line 400") && !sent[0].contains("did not fit"), "the first try was not given the whole");
    assert!(!sent[2].contains("c line 400") && sent[2].contains("(the rest of the page did not fit)"));
    assert!(sent[2].contains("a line 001") && sent[2].contains("c line 001"), "each page has its share");
}

/// With room enough, nothing is cut, and the model is asked once.
#[test]
fn pages_that_fit_are_told_whole_and_asked_once() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Takes { limit: usize::MAX, sent: sent.clone() }));
    let id = agent.start(dom_task(), Profile::default());
    let mut obs = look();
    obs.url = "https://example.test/".into();
    obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "Compare".into(), w: 10.0, h: 10.0, ..Default::default() }] });
    obs.pages_read = vec![ReadPage { asked: "https://example.test/a".into(), url: "https://example.test/a".into(), title: "a".into(), page: Some(long_page("a")), ..Default::default() }];
    agent.step(&id, obs).unwrap();
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("a line 400") && !sent[0].contains("did not fit"));
}

/// A model that keeps what it is sent at each look: how many pictures, and the text.
struct Records(Arc<Mutex<Vec<(usize, String)>>>);

impl Model for Records {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let last = request.messages.last().unwrap();
        self.0.lock().unwrap().push((last.images.len(), last.text.clone()));
        Ok(ModelResponse { content: WORKING.to_string(), ..Default::default() })
    }

    fn name(&self) -> &str {
        "records"
    }
}

fn unmapped_page() -> Observation {
    let mut obs = look();
    obs.url = "https://shop.example/buy".into();
    obs.title = "Buy".into();
    obs.page = Some(PageMap::default());
    obs
}

/// A run was ended at the first look of a store page that had not drawn itself yet ("the browser sent no page map for it", in DOM mode),
/// with two of the prices it was asked for unread, and the page drew itself a moment later. A page with no map is waited for, as a page
/// that is loading is; then the model is told, with the picture, and has the other ways to what it came for; the run ends only when
/// the looks at such a page go on.
#[test]
fn a_dom_page_with_no_map_is_waited_for_then_told_and_only_then_ended_for() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config { hollow_waits: 2, hollow_wait_ms: 100, max_stale: 100, ..Config::default() }, Box::new(Records(seen.clone())));
    let id = agent.start(dom_task(), Profile::default());
    // Two waits, longer each time, and the model is not asked.
    assert_eq!(agent.step(&id, unmapped_page()).unwrap().actions[0].kind, Kind::Wait { ms: 100 });
    assert_eq!(agent.step(&id, unmapped_page()).unwrap().actions[0].kind, Kind::Wait { ms: 200 });
    assert!(seen.lock().unwrap().is_empty());
    // Then it is told, three looks, with the picture and the other ways; it is not the end.
    for told in 1..=3 {
        let step = agent.step(&id, unmapped_page()).unwrap();
        assert_eq!(step.status, Status::Working, "look {told}: {:?}", step.stop);
        let seen = seen.lock().unwrap();
        let (pictures, text) = seen.last().unwrap();
        assert_eq!(*pictures, 1, "the picture comes with it");
        assert!(text.contains("The browser sent no map for this page, so it cannot be read as text. Its picture comes with this look"), "{text}");
        assert!(text.contains("read it out of sight (read_pages)"), "{text}");
    }
    // And the looks go on: the run ends, as it did, with what to do.
    let ended = agent.step(&id, unmapped_page()).unwrap();
    assert_eq!(ended.status, Status::Stuck);
    assert_eq!(ended.stop.unwrap().reason, StopReason::PageProblem);
}

/// A page that draws itself after the wait is read as any page, and the count of looks without a map starts again.
#[test]
fn a_page_that_draws_itself_after_the_wait_is_read_as_any_page() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config { hollow_waits: 2, hollow_wait_ms: 100, max_stale: 100, ..Config::default() }, Box::new(Records(seen.clone())));
    let id = agent.start(dom_task(), Profile::default());
    assert_eq!(agent.step(&id, unmapped_page()).unwrap().actions[0].kind, Kind::Wait { ms: 100 });
    let mut drawn = unmapped_page();
    drawn.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "Buy MacBook Air".into(), w: 100.0, h: 20.0, ..Default::default() }] });
    assert_eq!(agent.step(&id, drawn).unwrap().status, Status::Working);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].1.contains("Buy MacBook Air") && !seen[0].1.contains("sent no map"), "{}", seen[0].1);
}
