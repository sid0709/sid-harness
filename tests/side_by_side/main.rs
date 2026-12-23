//! A request that is the same work for each of several things, from the list they stand on to the answer, in a real browser: a
//! run reads the list, gives the things out, and each is worked on in a tab of its own while the others go on. Its form is filled
//! in with a file of the person's, sent, and what the page says in the end is kept as a picture. The pages are made up
//! (`pages/gardens`). No model is real: they answer by the map they are shown.
//!
//! Run with `cargo test --test side_by_side`; `-- --ignored --nocapture` measures how much sooner ten are done at once than one
//! after the other, when an answer takes the time that one of the driving model takes.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::AtomicBool, mpsc},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use sid_harness::{
    browse::{Pace, Tab},
    chat::Chat,
    conduct::{
        Beside, Job, Lines, RunBrowser, RunHost, conduct,
        options::{Clients, DEFAULT_FACTS, Models, RunOptions},
        toolbox::{AppCall, DataAsk, SiteAsk, ToolHost, Toolbox},
    },
    mission::{PieceId, Teller, Told},
    profile::Profile,
    task::Mode,
    work::Handed,
};

#[path = "../chromium.rs"]
mod chromium;
mod models;

use chromium::Chromium;
use models::Scripted;

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/browser/browser.mjs")
}

/// One browser, a tab of it for the run and one more for each part.
struct Window {
    first: Mutex<Option<Chromium>>,
    /// Another's place in the same browser, for each part that begins.
    more: Chromium,
    carries: usize,
    stopped: Arc<AtomicBool>,
    teller: Teller,
}

struct Desk {
    window: Arc<Window>,
    /// The tab of the part this is the platform of; none for the run's own.
    part: Mutex<Option<Chromium>>,
    is_part: bool,
}

impl RunHost for Desk {
    fn page_in_view(&self) -> Option<(String, String)> {
        None
    }

    fn browser(&self, tabs: bool, read_only: bool) -> Box<dyn RunBrowser> {
        let held = if self.is_part { &self.part } else { &self.window.first };
        let page = held.lock().unwrap().take().expect("a run has one browser");
        Box::new(Tab::new(Box::new(page), Pace::new(self.window.stopped.clone()), self.window.teller.clone()).with_tabs(tabs).reading_only(read_only))
    }

    fn on_sites(&self, _sites: &[String], _address: &str) -> bool {
        false
    }

    fn carries(&self) -> usize {
        self.window.carries
    }

    fn beside(&self, _piece: PieceId, _title: &str) -> Option<Beside> {
        let page = self.window.more.beside(&script()).ok()?;
        let (tools, _) = Toolbox::new(None, Box::new(NoTools));
        Some(Beside { host: Box::new(Desk { window: self.window.clone(), part: Mutex::new(Some(page)), is_part: true }), tools: Box::new(tools) })
    }
}

struct NoTools;

impl ToolHost for NoTools {
    fn page_address(&self) -> Option<String> {
        None
    }

    fn site(&self, _ask: SiteAsk) -> Result<Value, String> {
        Err("There is no such tool here.".into())
    }

    fn browser_data(&self, _ask: DataAsk) -> Result<Value, String> {
        Err("There is no profile here.".into())
    }

    fn app(&self, _call: AppCall) -> Result<String, String> {
        Err("No app is connected here.".into())
    }
}

/// What is asked: of so many gardens, some of which are full, so many are to have the person's form.
struct Asked {
    gardens: usize,
    full: Vec<usize>,
    enough: usize,
    /// How many are worked on at once, and how long the driving model takes for an answer.
    at_once: usize,
    thinks: Duration,
}

struct Done {
    answer: Result<String, String>,
    chat: Chat,
    told: Vec<Told>,
    /// What the server of the pages was sent.
    sent: Vec<Value>,
    took: Duration,
    _folder: tempfile::TempDir,
}

fn carried_out(asked: &Asked) -> Done {
    let folder = tempfile::tempdir().unwrap();
    let first = Chromium::launch_with(&script(), &["--shared".into()]).expect("Chromium did not start: run npm install in tests/browser");
    let more = first.beside(&script()).unwrap();
    let pages = more.serve(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pages/gardens")).unwrap();
    let told = Arc::new(Mutex::new(Vec::new()));
    let teller = {
        let told = told.clone();
        Teller::new(move |said| told.lock().unwrap().push(said))
    };
    let stopped = Arc::new(AtomicBool::new(false));
    let window = Arc::new(Window { first: Mutex::new(Some(first)), more, carries: asked.at_once, stopped: stopped.clone(), teller: teller.clone() });

    let chat = Chat::default();
    chat.keep_files_in(folder.path().join("files"));
    let letter = Handed::Bytes { name: "letter.pdf".into(), bytes: b"%PDF-1.4\n% A letter of Ada's.\n".as_slice().into() };
    let given = chat.workspace().unwrap().take(&[letter]).unwrap();
    chat.hand_over(&given.into_iter().map(|one| one.file).collect::<Vec<_>>());

    let (tools, catalog) = Toolbox::new(None, Box::new(NoTools));
    let clients: Arc<dyn Clients> = Arc::new(Scripted::new(&pages, asked));
    let job = Job {
        goal: format!("Offer my help to any {} of these gardens with my letter, and keep a picture of what each answers. Ada Marsh, ada@marsh.example, free from June 5 2027.", asked.enough),
        chat: chat.clone(),
        options: RunOptions {
            clients,
            models: Models { driving: "driving".into(), decider: "decider".into(), ..Models::default() },
            read_only: false,
            decides: true,
            steps: false,
            mode: Mode::Dom,
            language: String::new(),
            download_folder: None,
            profile: Profile::new(DEFAULT_FACTS),
            resources: Vec::new(),
            skills: Vec::new(),
            unattended: None,
            keeping: None,
            key_values: None,
        },
        tools: Box::new(tools),
        catalog,
        runs: folder.path().join("runs"),
        grants: None,
        files: Vec::new(),
    };
    // Kept so that somebody is there until the end.
    let (_person, commands) = mpsc::channel();
    let lines = Lines { teller, commands, cancelled: stopped, host: Box::new(Desk { window: window.clone(), part: Mutex::new(None), is_part: false }), on_call: None };
    let began = Instant::now();
    let answer = conduct(job, &lines);
    let took = began.elapsed();
    let told = told.lock().unwrap().clone();
    Done { answer, chat, told, sent: window.more.sent(), took, _folder: folder }
}

/// Of five gardens three are enough, and one is full: the three that took the form are told with a picture each, the full one with
/// what its page said, and each got the person's own file and words.
#[test]
fn the_same_work_for_several_things_is_done_in_tabs_side_by_side() {
    let done = carried_out(&Asked { gardens: 5, full: vec![2], enough: 3, at_once: 3, thinks: Duration::ZERO });
    let answer = done.answer.as_ref().unwrap_or_else(|why| panic!("{why}\n{:#?}", done.told));
    assert!(answer.contains("3 gardens have your letter"), "{answer}");

    let mut sent = done.sent.clone();
    sent.sort_by_key(|sent| sent["garden"].as_str().unwrap().to_owned());
    let gardens: Vec<&str> = sent.iter().map(|sent| sent["garden"].as_str().unwrap()).collect();
    assert!(gardens.starts_with(&["Garden 1", "Garden 2", "Garden 3", "Garden 4"]), "each once, and the next one for the full one: {gardens:?}");
    for sent in &sent {
        let garden = sent["garden"].as_str().unwrap();
        let expected = json!({
            "garden": garden, "name": "Ada Marsh", "email": "ada@marsh.example", "from": "2027-06-05", "day": "Saturday",
            "why": format!("I walk past {garden} every day."), "lifts": "on", "letter": "letter.pdf, 30 bytes",
        });
        assert_eq!(*sent, expected);
    }

    let files = done.chat.workspace().unwrap();
    for garden in [1, 3, 4] {
        let picture = files.path(&format!("Garden {garden}/answer.png")).unwrap_or_else(|| panic!("a picture of garden {garden}: {}", files.table()));
        assert!(std::fs::read(picture).unwrap().starts_with(b"\x89PNG"));
    }
    assert!(files.path("Garden 2/answer.png").is_none(), "the full one's page proves nothing");
    let rows = std::fs::read_to_string(files.path("Gardens.csv").expect("what came of each")).unwrap();
    assert!(rows.contains("Garden 2,not done,") && rows.contains("The garden is full") && rows.contains("form.html?garden=3"), "{rows}");
}

/// Ten parts, each of three answers of the model with the work on its page between them. An answer takes the 1.9 seconds that one of
/// the driving model took in the runs of 2026-12-22, however many are asked at once.
#[test]
#[ignore = "a measurement of two minutes"]
fn how_much_sooner_ten_are_done_side_by_side_is_measured() {
    let took = |at_once: usize| {
        let done = carried_out(&Asked { gardens: 10, full: Vec::new(), enough: 10, at_once, thinks: Duration::from_millis(1_900) });
        assert_eq!((done.answer.is_ok(), done.sent.len()), (true, 10), "{:?}", done.answer);
        done.took
    };
    let times: Vec<(usize, Duration)> = [10, 5, 1].map(|at_once| (at_once, took(at_once))).into();
    let alone = times[2].1.as_secs_f64();
    for (at_once, took) in times {
        println!("ten gardens, {at_once} at once: {:.1} s, {:.1} times as fast", took.as_secs_f64(), alone / took.as_secs_f64());
    }
}
