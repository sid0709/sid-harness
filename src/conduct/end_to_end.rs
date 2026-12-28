//! A whole run, from the chat's request to its answer, on a platform made of scripts (docs/agent-core.md H2.6 in the
//! app): the router picks a route, the request is read into its sheet, the run works on a page, and the answer, what
//! the person was told and the chat's thread come out as on any platform. No model, browser or window is real.

mod files;
mod found;
mod frozen;
mod heard;
mod in_private;
mod missions;
mod programs;
mod side_by_side;
mod unclear;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Sender},
    },
    time::Duration,
};

use serde_json::Value;

use super::{
    Job, Lines, RunBrowser, RunHost, conduct,
    options::{Clients, Models, RunOptions},
    toolbox::{AppCall, DataAsk, SiteAsk, ToolHost, Toolbox},
};
use crate::{
    action::Action,
    chat::Chat,
    decisions::Decisions,
    mission::{RunCommand, Teller, Told, picture::Drawer},
    observe::{ActionResult, Observation},
    openrouter::{OpenRouter, UreqTransport},
    page::{PageMap, PageNode},
    ports::{Browser, Decider, Decision, Error, Model, Verdicts},
    profile::Profile,
    task::Mode,
    testing::{Chooses, Reads, Replying, Sure},
    work::Workspace,
};

const SHEET: &str = r#"{"start_url":"https://library.example/hours","done_when":"the opening hours are read","approach":[],"watch_out":[],"allow":{},"relentless":false,"show_screen":false,"summary":"Find the town library's opening hours"}"#;
const LINE: &str = "The library opens at 9:00 every weekday.";
/// What each answer of the scripted reader and writer costs, in dollars.
const PRICE: f64 = 0.001;
const DONE: &str = r#"{"status":"done","message":"Found it.","answer":"The library opens at 9:00 on weekdays.","source":[{"node":1,"text":"The library opens at 9:00 every weekday."}],"actions":[]}"#;

/// The models of a run that is told what to say: the router picks `route`, the request is read into `sheet`, a
/// conversation is answered with `reply`, and the page is driven by `step`. Every other decision is no.
pub(super) struct Scripted {
    route: &'static str,
    sheet: &'static str,
    reply: &'static str,
    step: &'static str,
    asked: Arc<Mutex<Vec<String>>>,
    /// What the page is driven by before `step`, a reply each, and what each step showed the model that drives it, with the
    /// instructions before it, which hold the request.
    before: Arc<Mutex<VecDeque<String>>>,
    shown: Arc<Mutex<Vec<String>>>,
    instructions: Arc<Mutex<Vec<String>>>,
    /// What the decision model is sure of; every other question is no.
    sure: &'static [(&'static str, f64)],
    /// What it answers instead where it has to choose, by the key of the question.
    reads: &'static [(&'static str, &'static [&'static str])],
    /// The router reads the request as one that points back to the turns before it.
    follows: bool,
    /// The router answers when the request's sheet has been read (it is set then). The two are asked side by side, and which of them
    /// answers first is the computer's load to say.
    after_sheet: Option<Arc<AtomicBool>>,
}

impl Scripted {
    pub(super) fn new(route: &'static str, reply: &'static str, asked: &Arc<Mutex<Vec<String>>>) -> Self {
        Self { route, sheet: SHEET, reply, step: DONE, asked: asked.clone(), before: Arc::default(), shown: Arc::default(), instructions: Arc::default(), sure: &[], reads: &[], follows: false, after_sheet: None }
    }
}

/// The model that drives a page by the replies it is given, and keeps what it was shown.
struct Driving {
    before: Arc<Mutex<VecDeque<String>>>,
    then: &'static str,
    shown: Arc<Mutex<Vec<String>>>,
    instructions: Arc<Mutex<Vec<String>>>,
}

impl Model for Driving {
    fn complete(&self, request: crate::ports::ModelRequest) -> Result<crate::ports::ModelResponse, Error> {
        self.shown.lock().unwrap().push(request.messages.last().map(|message| message.text.clone()).unwrap_or_default());
        self.instructions.lock().unwrap().push(request.messages.first().map(|message| message.text.clone()).unwrap_or_default());
        let content = self.before.lock().unwrap().pop_front().unwrap_or_else(|| self.then.to_owned());
        Ok(crate::ports::ModelResponse { content, ..Default::default() })
    }
    fn name(&self) -> &str {
        "driving"
    }
}

impl Clients for Scripted {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        // The reading of a request and the answer in words are asked of the same model; each is told apart by its prompt.
        Box::new(ByPrompt { name: model.to_owned(), sheet: self.sheet, reply: self.reply, read: self.after_sheet.clone() })
    }
    fn driver(&self, _model: &str) -> Box<dyn Model + Send + Sync> {
        Box::new(Driving { before: self.before.clone(), then: self.step, shown: self.shown.clone(), instructions: self.instructions.clone() })
    }
    fn summarizer(&self, model: &str, _timeout: Duration) -> Box<dyn Model + Send + Sync> {
        Replying::new(model).0
    }
    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        OpenRouter::new("key", model, "https://openrouter.ai/api/v1", effort, Box::new(UreqTransport::default()))
    }
    fn openrouter(&self) -> bool {
        false
    }
    fn decisions(&self, model: &str) -> Decisions {
        Decisions::new(false, zeroize::Zeroizing::new("key".into()), model)
    }
    fn decider(&self, _model: &str) -> Box<dyn Decider + Send + Sync> {
        if !self.reads.is_empty() {
            return Reads::of(self.reads).0;
        }
        Box::new(Keeps { asked: self.asked.clone(), sure: *Sure::of(self.sure) })
    }
    fn router(&self, _model: &str) -> Box<dyn Decider + Send + Sync> {
        if self.follows {
            return Reads::of(&[("route", &[self.route]), ("refers_back", &["0.97"])]).0;
        }
        match &self.after_sheet {
            Some(read) => Box::new(AfterSheet { read: read.clone(), then: Chooses::of(self.route) }),
            None => Chooses::of(self.route),
        }
    }
    fn drawer(&self) -> Result<Drawer, String> {
        Err("no model draws here".into())
    }
}

/// A model that reads a request into `sheet` when asked for its sheet, and answers `reply` to anything else.
struct ByPrompt {
    name: String,
    sheet: &'static str,
    reply: &'static str,
    /// Set when the sheet has been read.
    read: Option<Arc<AtomicBool>>,
}

/// A router that waits for the request's sheet (`Scripted::after_sheet`), and a moment more for the run to be handed it.
struct AfterSheet {
    read: Arc<AtomicBool>,
    then: Box<dyn Decider + Send + Sync>,
}

impl Decider for AfterSheet {
    fn decide(&self, decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, Error> {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while !self.read.load(Ordering::SeqCst) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(60));
        self.then.decide(decision)
    }
    fn name(&self) -> &str {
        self.then.name()
    }
}

impl Model for ByPrompt {
    fn complete(&self, request: crate::ports::ModelRequest) -> Result<crate::ports::ModelResponse, Error> {
        let asked: String = request.messages.iter().map(|message| message.text.as_str()).collect::<Vec<_>>().join("\n");
        let sheet = asked.contains("done_when") && asked.contains("start_url");
        if let Some(read) = self.read.as_ref().filter(|_| sheet) {
            read.store(true, Ordering::SeqCst);
        }
        Ok(crate::ports::ModelResponse {
            content: if sheet { self.sheet } else { self.reply }.into(),
            usage: crate::ports::Usage { cost: PRICE, ..Default::default() },
            ..Default::default()
        })
    }
    fn name(&self) -> &str {
        &self.name
    }
}

/// A decision model that says no to everything, as `Sure` with nothing set, and keeps the wording of what it was asked.
struct Keeps {
    asked: Arc<Mutex<Vec<String>>>,
    sure: Sure,
}

impl Decider for Keeps {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        self.asked.lock().unwrap().extend(decision.questions.values().map(|question| question.instructions.clone()));
        self.sure.decide(decision)
    }
    fn name(&self) -> &str {
        "keeps"
    }
}

/// What the scripted platform saw: the pages it opened and what the run told the person.
#[derive(Clone, Default)]
pub(super) struct Seen {
    opened: Arc<Mutex<Vec<String>>>,
    pub(super) told: Arc<Mutex<Vec<Told>>>,
    /// What the person does when the run at work tells them something.
    hears: Arc<Mutex<Option<Hears>>>,
    /// What the run did on the page, and how many times it looked at it.
    acted: Arc<Mutex<Vec<String>>>,
    looks: Arc<AtomicUsize>,
    /// The stop of the run, which the browser hears.
    stopped: Arc<AtomicBool>,
    /// Where the files are that the browser was given to work with.
    files: Arc<Mutex<Option<PathBuf>>>,
}

type Hears = Box<dyn FnMut(&Told) + Send>;

/// A platform whose page in view is none, whose browser shows one page of the library, and whose tools are none.
struct Platform(Seen);

impl RunHost for Platform {
    fn page_in_view(&self) -> Option<(String, String)> {
        None
    }
    fn browser(&self, _tabs: bool, _read_only: bool) -> Box<dyn RunBrowser> {
        Box::new(Page { seen: self.0.clone(), url: String::new() })
    }
    fn on_sites(&self, _sites: &[String], _address: &str) -> bool {
        unreachable!("no scheduled run")
    }
}

/// The library's page, as a browser shows it.
struct Page {
    seen: Seen,
    url: String,
}

impl Browser for Page {
    fn observe(&mut self, _survey: bool) -> Result<Observation, Error> {
        self.seen.looks.fetch_add(1, Ordering::Relaxed);
        let mut look = crate::testing::look(false, &[]);
        look.url = self.url.clone();
        look.title = "Opening hours".into();
        look.page = Some(PageMap {
            nodes: vec![PageNode { id: 1, role: "text".into(), name: LINE.into(), w: 10.0, h: 10.0, ..Default::default() }],
        });
        Ok(look)
    }
    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        self.seen.acted.lock().unwrap().extend(actions.iter().map(|action| crate::memory::describe(action)));
        Ok(actions.iter().map(|action| ActionResult { id: action.id.clone(), ok: true, ..Default::default() }).collect())
    }
}

impl RunBrowser for Page {
    fn tell(&self, told: Told) {
        if let Some(hears) = &mut *self.seen.hears.lock().unwrap() {
            hears(&told);
        }
        self.seen.told.lock().unwrap().push(told);
    }
    fn work_with(&mut self, files: Workspace) {
        *self.seen.files.lock().unwrap() = Some(files.folder().to_owned());
    }
    fn check(&self) -> Result<(), String> {
        if self.seen.stopped.load(Ordering::Acquire) { Err("Stopped.".into()) } else { Ok(()) }
    }
    fn wait(&self, _duration: Duration) -> Result<(), String> {
        Ok(())
    }
    fn open(&mut self, url: &str) -> Result<(), Error> {
        self.seen.opened.lock().unwrap().push(url.to_owned());
        self.url = url.to_owned();
        Ok(())
    }
    fn shows(&self, url: &str) -> bool {
        self.url == url
    }
    fn hide_cursor(&self) {}
    fn release_pickers(&mut self) {}
    fn keep_secret(&self, _key: &str, _value: &str) {}
    fn focus_survey(&mut self, _focus: Vec<f64>) {}
}

/// Tools that the platform answers with nothing: the run is given none of its own.
struct Nothing;

impl ToolHost for Nothing {
    fn page_address(&self) -> Option<String> {
        None
    }
    fn site(&self, _ask: SiteAsk) -> Result<Value, String> {
        Err("no page".into())
    }
    fn browser_data(&self, _ask: DataAsk) -> Result<Value, String> {
        Err("no profile".into())
    }
    fn app(&self, _call: AppCall) -> Result<String, String> {
        Err("no app".into())
    }
}

/// A folder of the test's own under the system's temporary folder.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("sid-whole-run-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

/// A job and its lines on the scripted platform, and what it saw.
pub(super) fn begin(name: &str, goal: &str, clients: Scripted) -> (Job, Lines, Seen, Sender<RunCommand>, PathBuf) {
    let seen = Seen::default();
    let runs = scratch(name);
    let (tools, catalog) = Toolbox::new(None, Box::new(Nothing));
    let job = Job {
        goal: goal.into(),
        chat: Chat::default(),
        options: RunOptions {
            clients: Arc::new(clients),
            models: Models { driving: "driving".into(), decider: "decider".into(), ..Models::default() },
            read_only: false,
            decides: false,
            steps: false,
            mode: Mode::Dom,
            language: String::new(),
            download_folder: None,
            profile: Profile::new(super::options::DEFAULT_FACTS),
            resources: Vec::new(),
            skills: Vec::new(),
            unattended: None,
            keeping: None,
            key_values: None,
        },
        tools: Box::new(tools),
        catalog,
        runs: runs.clone(),
        grants: None,
        files: Vec::new(),
    };
    let told = seen.told.clone();
    let (commands, heard) = mpsc::channel();
    let lines = Lines {
        teller: Teller::new(move |said| told.lock().unwrap().push(said)),
        commands: heard,
        cancelled: seen.stopped.clone(),
        host: Box::new(Platform(seen.clone())),
        on_call: None,
    };
    (job, lines, seen, commands, runs)
}

/// A conversation needs no page: the router picks talk, the reply is written, and the chat keeps the turn.
#[test]
fn a_conversation_is_answered_in_words_and_kept_in_the_chat() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    // With nothing in the vault to read, the model's words are the answer as they are.
    let reply = "I can open pages, read them and fill in forms for you.";
    let clients = Scripted::new("talk", reply, &asked);
    let (job, lines, seen, _commands, runs) = begin("talk", "What can you do?", clients);
    let chat = job.chat.clone();
    let answer = conduct(job, &lines).expect("the reply");
    assert_eq!(answer, "I can open pages, read them and fill in forms for you.");
    assert!(seen.opened.lock().unwrap().is_empty(), "no page is opened for a conversation");
    assert!(seen.told.lock().unwrap().contains(&Told::Progress("Writing a reply".into())));
    let thread = chat.render().full;
    assert!(thread.contains("What can you do?") && thread.contains("fill in forms"), "{thread}");
    // What the run's calls cost is kept with its ending: the reply's at least, and only whole answers of it.
    let cost: f64 = chat
        .snapshot()
        .iter()
        .filter_map(|line| match &line.item {
            crate::thread::Item::Agent { cost, .. } => Some(*cost),
            _ => None,
        })
        .sum();
    let answers = cost / PRICE;
    assert!(answers >= 1. - 1e-9 && (answers.round() - answers).abs() < 1e-6, "{cost}");
    // The run kept a folder of its own, with how it ended.
    let folders: Vec<_> = std::fs::read_dir(&runs).unwrap().flatten().collect();
    assert_eq!(folders.len(), 1);
    assert!(folders[0].path().join("ending.json").exists());
    let _ = std::fs::remove_dir_all(runs);
}

/// A request for the web is read into its sheet, the run opens the page the sheet names, reads the answer there and
/// says where it came from: the whole of a browser run on the scripted platform.
#[test]
fn a_request_for_a_page_is_read_opened_and_answered_from_the_page() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let clients = Scripted::new("act", "{}", &asked);
    let (job, lines, seen, _commands, runs) = begin("browser", "Find the opening hours of the town library", clients);
    let chat = job.chat.clone();
    let answer = conduct(job, &lines);
    let told = seen.told.lock().unwrap().clone();
    let answer = answer.unwrap_or_else(|error| panic!("{error}\ntold: {told:#?}\nasked: {:#?}", asked.lock().unwrap()));
    assert!(answer.contains("9:00"), "{answer}");
    assert_eq!(*seen.opened.lock().unwrap(), ["https://library.example/hours"], "the sheet's page is opened");
    assert!(
        told.iter().any(|said| matches!(said, Told::Note { text, .. } if text == "Find the town library's opening hours")),
        "the person is told what was understood: {told:#?}"
    );
    let thread = chat.render().full;
    assert!(thread.contains("Find the opening hours of the town library") && thread.contains("9:00"), "{thread}");
    let _ = std::fs::remove_dir_all(runs);
}

/// A run stopped before it began says so, opens nothing, and still keeps how it ended.
#[test]
fn a_run_stopped_before_it_began_ends_as_stopped() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let clients = Scripted::new("act", "{}", &asked);
    let (job, lines, seen, _commands, runs) = begin("stopped", "Find the opening hours of the town library", clients);
    lines.cancelled.store(true, std::sync::atomic::Ordering::Release);
    assert_eq!(conduct(job, &lines), Err("Stopped.".to_owned()));
    assert!(seen.opened.lock().unwrap().is_empty());
    let folders: Vec<_> = std::fs::read_dir(&runs).unwrap().flatten().collect();
    let ending = std::fs::read_to_string(folders[0].path().join("ending.json")).unwrap();
    assert!(ending.contains("stopped"), "{ending}");
    let _ = std::fs::remove_dir_all(runs);
}
