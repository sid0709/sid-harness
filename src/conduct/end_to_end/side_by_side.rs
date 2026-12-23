//! A task whose parts are worked on side by side, from the call that gives them out to the answer that is written from what
//! came of them: on the scripted platform, with a script for each part, and a person who answers by a script too.

mod person;
mod working;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};

use super::{LINE, Nothing, Page, Scripted, Seen, begin, conduct};
use crate::{
    action::Action,
    chat::Chat,
    conduct::{
        Beside, Job, Lines, RunBrowser, RunHost,
        options::Clients,
        toolbox::Toolbox,
    },
    decisions::Decisions,
    mission::{Crew, Piece, PieceId, PieceState, RunCommand, Teller, Told, picture::Drawer},
    observe::{ActionResult, Observation},
    openrouter::OpenRouter,
    page::PageNode,
    ports::{Browser, Decider, Error, ErrorKind, Model, ModelRequest, ModelResponse},
    work::{Workshop, Workspace},
};

/// What a part's model answers: by the words of its part, how often it was asked before, and all it is told now.
type Play = Arc<dyn Fn(&str, usize, &str) -> String + Send + Sync>;
/// What the person says to something they are told.
type Person = Arc<dyn Fn(&Told) -> Option<RunCommand> + Send + Sync>;

/// The answer of a part that is done, in which it reports what it found.
fn done(answer: &str) -> String {
    json!({"status": "done", "message": "Done.", "answer": answer, "source": [{"node": 1, "text": LINE}], "actions": []}).to_string()
}

/// A part that asks the person for a detail and waits for it.
const ASKS: &str = r#"{"status":"need_person","message":"The form needs a shoe size.","question":{"text":"What is your shoe size?","about":"Shoe size","options":null,"private":false},"stop":{"reason":"missing_detail","problem":"The form needs a shoe size.","action":"Give it in the chat."},"actions":[]}"#;
/// A part that only the person's hand can move on.
const STOPS: &str = r#"{"status":"need_person","message":"Sign in first.","stop":{"reason":"credentials","problem":"The site asks to sign in.","action":"Sign in on the page."},"actions":[]}"#;
/// A part that goes on and does nothing yet.
const WAITS: &str = r#"{"status":"working","message":"Reading the page.","actions":[{"kind":"wait","ms":100}]}"#;

/// The lead's reply that gives parts out.
fn gives_out(order: Value) -> String {
    json!({"status": "working", "message": "Asking each.", "actions": [], "tool": null, "tools": [{"id": "workers", "argumentsJson": order.to_string()}]}).to_string()
}

/// Parts called `titles`, each on a site of its own.
fn parts(titles: &[&str]) -> Value {
    titles.iter().map(|title| json!({"title": title, "task": format!("Ask {title}."), "url": format!("https://{}.example/", title.to_lowercase())})).collect()
}

/// The models of the lead, which are the scripted ones, and of the parts, which answer by `play`.
struct Models {
    lead: Scripted,
    play: Play,
    turns: Arc<Mutex<HashMap<String, usize>>>,
    /// The whole of what each part was told at each step, by its words.
    told: Arc<Mutex<Vec<(String, String)>>>,
}

/// Whoever drives a page, the lead or a part: told apart by what stands at the end of the instructions.
struct Drives {
    lead: Box<dyn Model + Send + Sync>,
    play: Play,
    turns: Arc<Mutex<HashMap<String, usize>>>,
    told: Arc<Mutex<Vec<(String, String)>>>,
}

impl Model for Drives {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let all: String = request.messages.iter().map(|message| message.text.as_str()).collect::<Vec<_>>().join("\n");
        let Some((_, own)) = all.split_once("\n# Your part\n\n") else { return self.lead.complete(request) };
        let part = own.lines().next().unwrap_or_default().to_owned();
        self.told.lock().unwrap().push((part.clone(), all.clone()));
        let turn = {
            let mut turns = self.turns.lock().unwrap();
            let turn = turns.entry(part.clone()).or_default();
            *turn += 1;
            *turn - 1
        };
        Ok(ModelResponse { content: (self.play)(&part, turn, &all), ..Default::default() })
    }
    fn name(&self) -> &str {
        "drives"
    }
}

impl Clients for Models {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.lead.client(model)
    }
    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        Box::new(Drives { lead: self.lead.driver(model), play: self.play.clone(), turns: self.turns.clone(), told: self.told.clone() })
    }
    fn summarizer(&self, model: &str, timeout: Duration) -> Box<dyn Model + Send + Sync> {
        self.lead.summarizer(model, timeout)
    }
    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        self.lead.keyed(model, effort)
    }
    fn openrouter(&self) -> bool {
        false
    }
    fn decisions(&self, model: &str) -> Decisions {
        self.lead.decisions(model)
    }
    fn decider(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        self.lead.decider(model)
    }
    fn router(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        self.lead.router(model)
    }
    fn drawer(&self) -> Result<Drawer, String> {
        self.lead.drawer()
    }
}

/// What the platform saw of the parts' tabs.
struct Tabs {
    /// How many it carries at once, and how many it can open at all.
    carries: usize,
    most: usize,
    open: AtomicUsize,
    /// The most that were open at the same time.
    peak: AtomicUsize,
    /// The parts in the order their tabs were opened, with their pages; and what became of each tab.
    begun: Mutex<Vec<(u32, String)>>,
    over: Mutex<Vec<(u32, bool)>>,
    /// The parts whose tabs the person closed.
    closed: Mutex<Vec<u32>>,
    /// The stop of the run, which every part's browser hears.
    stopped: Arc<AtomicBool>,
    /// What each part's browser was given to type without a model reading it.
    secrets: Mutex<Vec<(u32, String, String)>>,
    /// The pages that do not open.
    broken: Vec<&'static str>,
}

struct Stage {
    seen: Seen,
    tabs: Arc<Tabs>,
    /// The part whose platform this is; none for the run's own.
    piece: Option<PieceId>,
    /// What runs programs, where a test has something that does.
    shop: Option<Arc<dyn Workshop>>,
}

impl RunHost for Stage {
    fn page_in_view(&self) -> Option<(String, String)> {
        None
    }
    fn browser(&self, _tabs: bool, _read_only: bool) -> Box<dyn RunBrowser> {
        let page = Page { seen: self.seen.clone(), url: String::new() };
        match self.piece {
            None => Box::new(page),
            Some(piece) => Box::new(PartPage { page, piece: piece.piece, tabs: self.tabs.clone(), teller: None, files: None }),
        }
    }
    fn on_sites(&self, _sites: &[String], _address: &str) -> bool {
        unreachable!("no scheduled run")
    }
    fn workshop(&self) -> Option<Arc<dyn Workshop>> {
        self.shop.clone()
    }
    fn carries(&self) -> usize {
        self.tabs.carries
    }
    fn beside(&self, piece: PieceId, _title: &str) -> Option<Beside> {
        if self.tabs.open.load(Ordering::SeqCst) >= self.tabs.most {
            return None;
        }
        let open = self.tabs.open.fetch_add(1, Ordering::SeqCst) + 1;
        self.tabs.peak.fetch_max(open, Ordering::SeqCst);
        let (tools, _) = Toolbox::new(None, Box::new(Nothing));
        Some(Beside { host: Box::new(Stage { seen: self.seen.clone(), tabs: self.tabs.clone(), piece: Some(piece), shop: None }), tools: Box::new(tools) })
    }
    fn over(&self, keep: bool) {
        self.tabs.open.fetch_sub(1, Ordering::SeqCst);
        self.tabs.over.lock().unwrap().push((self.piece.expect("a part's platform").piece, keep));
    }
}

/// A part's tab: the library's page at the part's own address, with a field where the address names a form, which writes a file
/// when it is first acted on.
struct PartPage {
    page: Page,
    piece: u32,
    tabs: Arc<Tabs>,
    teller: Option<Teller>,
    files: Option<Workspace>,
}

impl Browser for PartPage {
    fn observe(&mut self, survey: bool) -> Result<Observation, Error> {
        assert!(!self.page.url.contains("fault"), "a fault of the test's");
        let mut look = self.page.observe(survey)?;
        if self.page.url.contains("form") {
            let field = PageNode { id: 2, role: "textbox".into(), name: "Card number".into(), x: 1.0, y: 20.0, w: 60.0, h: 10.0, ..PageNode::default() };
            look.page.as_mut().expect("the page's map").nodes.push(field);
        }
        Ok(look)
    }
    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        if let Some(files) = self.files.take() {
            files.write("notes.txt", format!("Notes of part {}", self.piece).as_bytes(), crate::work::Origin::Made, "").expect("a file of the part's");
        }
        self.page.act(actions)
    }
}

impl RunBrowser for PartPage {
    fn work_with(&mut self, files: Workspace) {
        self.files = Some(files);
    }
    fn tell(&self, told: Told) {
        self.teller.as_ref().expect("a part tells as a part").tell(told);
    }
    fn tell_through(&mut self, teller: Teller) {
        self.teller = Some(teller);
    }
    fn check(&self) -> Result<(), String> {
        let gone = self.tabs.stopped.load(Ordering::SeqCst) || self.tabs.closed.lock().unwrap().contains(&self.piece);
        if gone { Err("Stopped.".into()) } else { Ok(()) }
    }
    fn wait(&self, _duration: Duration) -> Result<(), String> {
        Ok(())
    }
    fn open(&mut self, url: &str) -> Result<(), Error> {
        self.tabs.begun.lock().unwrap().push((self.piece, url.to_owned()));
        if self.tabs.broken.contains(&url) {
            return Err(Error::new(ErrorKind::Transport, "the site did not answer"));
        }
        self.page.url = url.to_owned();
        Ok(())
    }
    fn shows(&self, url: &str) -> bool {
        self.page.shows(url)
    }
    fn hide_cursor(&self) {}
    fn release_pickers(&mut self) {}
    fn keep_secret(&self, key: &str, value: &str) {
        self.tabs.secrets.lock().unwrap().push((self.piece, key.into(), value.into()));
    }
    fn focus_survey(&mut self, _focus: Vec<f64>) {}
}

/// A run whose lead gives out parts once, or as often as `orders` has it, and then answers.
struct Show {
    job: Job,
    lines: Lines,
    seen: Seen,
    tabs: Arc<Tabs>,
    chat: Chat,
    runs: PathBuf,
    /// What the lead was shown at each of its steps, and what each part was told at each of its own.
    shown: Arc<Mutex<Vec<String>>>,
    told: Arc<Mutex<Vec<(String, String)>>>,
    /// Kept so that the person is there until the end; let go, they are gone.
    line: Option<std::sync::mpsc::Sender<RunCommand>>,
}

/// What the run is set on: how many tabs the platform carries, and what a test changes of that.
struct Set {
    carries: usize,
    most: usize,
    broken: Vec<&'static str>,
}

fn carries(carries: usize) -> Set {
    Set { carries, most: usize::MAX, broken: Vec::new() }
}

impl Show {
    fn new(name: &str, set: Set, orders: &[Value], play: impl Fn(&str, usize) -> String + Send + Sync + 'static) -> Self {
        Self::reading(name, set, orders, move |part, turn, _| play(part, turn))
    }

    fn reading(name: &str, set: Set, orders: &[Value], play: impl Fn(&str, usize, &str) -> String + Send + Sync + 'static) -> Self {
        let lead = Scripted::new("act", "{}", &Arc::default());
        lead.before.lock().unwrap().extend(orders.iter().cloned().map(gives_out));
        let shown = lead.shown.clone();
        let (mut job, mut lines, seen, commands, runs) = begin(name, "Ask each shop whether it is open on Sunday", Scripted::new("act", "{}", &Arc::default()));
        let told = Arc::default();
        job.options.clients = Arc::new(Models { lead, play: Arc::new(play), turns: Arc::default(), told: Arc::clone(&told) });
        let tabs = Arc::new(Tabs {
            carries: set.carries,
            most: set.most,
            open: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            begun: Mutex::default(),
            over: Mutex::default(),
            closed: Mutex::default(),
            stopped: lines.cancelled.clone(),
            secrets: Mutex::default(),
            broken: set.broken,
        });
        lines.host = Box::new(Stage { seen: seen.clone(), tabs: tabs.clone(), piece: None, shop: None });
        let chat = job.chat.clone();
        chat.keep_files_in(&runs.with_extension("files"));
        Self { job, lines, seen, tabs, chat, runs, shown, told, line: Some(commands) }
    }

    /// Has the person answer what they are told by `person`.
    fn with_person(mut self, person: impl Fn(&Told) -> Option<RunCommand> + Send + Sync + 'static) -> Self {
        let (told, commands, person) = (self.seen.told.clone(), self.line.clone().expect("the person's line"), Arc::new(person) as Person);
        self.lines.teller = Teller::new(move |said| {
            let answer = person(&said);
            told.lock().unwrap().push(said);
            if let Some(answer) = answer {
                let _ = commands.send(answer);
            }
        });
        self
    }

    fn with_programs(mut self, shop: Arc<dyn Workshop>) -> Self {
        self.lines.host = Box::new(Stage { seen: self.seen.clone(), tabs: self.tabs.clone(), piece: None, shop: Some(shop) });
        self
    }

    fn stop(&self) -> Arc<AtomicBool> {
        self.lines.cancelled.clone()
    }

    fn play(self) -> Played {
        let answer = conduct(self.job, &self.lines);
        let told = self.seen.told.lock().unwrap().clone();
        let shown = self.shown.lock().unwrap().clone();
        let parts = self.told.lock().unwrap().clone();
        Played { answer, told, shown, parts, tabs: self.tabs, chat: self.chat, runs: self.runs }
    }
}

/// A run that is over, and all that was seen of it.
struct Played {
    answer: Result<String, String>,
    told: Vec<Told>,
    shown: Vec<String>,
    parts: Vec<(String, String)>,
    tabs: Arc<Tabs>,
    chat: Chat,
    runs: PathBuf,
}

impl Drop for Played {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.runs);
        let _ = std::fs::remove_dir_all(self.runs.with_extension("files"));
    }
}

impl Played {
    /// What the lead was told came of its order.
    fn table(&self, order: usize) -> &str {
        let shown = self.shown.get(order + 1).unwrap_or_else(|| panic!("the lead went on after order {order}: {:?}\n{:#?}", self.answer, self.told));
        let start = shown.find("Connected tool \"Side by side\"").unwrap_or_else(|| panic!("no answer of the tool: {shown}"));
        &shown[start..]
    }

    /// The pieces as the person's list has them in the end.
    fn pieces(&self) -> Vec<Piece> {
        let mut pieces = Vec::new();
        for told in &self.told {
            match told {
                Told::Crew(Crew { pieces: all, .. }) => pieces.clone_from(all),
                Told::Piece(id, piece) => pieces[id.piece as usize - 1] = piece.clone(),
                _ => {}
            }
        }
        pieces
    }

    fn states(&self) -> Vec<PieceState> {
        self.pieces().iter().map(|piece| piece.state).collect()
    }

    /// The folder the run kept its records in.
    fn folder(&self) -> PathBuf {
        std::fs::read_dir(&self.runs).unwrap().flatten().next().expect("the run's folder").path()
    }
}
