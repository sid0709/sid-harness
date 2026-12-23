//! One task of a benchmark, carried out as Sid carries out a request typed in its chat (`conduct`): the request is read,
//! routed and run by the same models, on the test browser (`tests/chromium.rs`). Nobody is at the keyboard (`Away`).
//!
//! No CAPTCHA is solved: the run has neither the skills for one nor a model that reads one, and a page that asks for a
//! person's hand is left. The run has no login, vault, connected app or tool of the site in view either.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Sender},
    },
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;
use sid_harness::{
    browse::{Pace, Tab},
    chat::Chat,
    conduct::{
        Job, Lines, RunBrowser, RunHost, conduct,
        options::{Clients, DEFAULT_FACTS, Models, RunOptions},
        toolbox::{AppCall, DataAsk, SiteAsk, ToolHost, Toolbox},
    },
    mission::{RunCommand, Teller, Told},
    profile::Profile,
    skill, skillset,
    task::Mode,
    thread::Item,
};

use crate::chromium::Chromium;

/// What a run hears when it hands the page over, since nobody is there to take it.
const NOBODY: &str = "I am away and cannot do anything on the page. Leave this page's check or sign-in alone, get what you \
     need elsewhere, or finish with what you have and say what is missing.";
/// How many times a run may hand the page over before it is stopped: it was told each time that nobody comes.
const HANDS: usize = 3;

/// A task as the benchmark gives it.
pub struct Given {
    pub task: String,
    pub models: Models,
    /// Where the run's folder goes, with the record of each step (`record::trace`).
    pub runs: PathBuf,
    /// How long the benchmark gives a task, when it says so.
    pub limit: Option<Duration>,
}

/// How the task went.
#[derive(Debug, Serialize)]
pub struct Outcome {
    /// What the run told the person at its end.
    pub answer: String,
    /// Whether the run ended by itself with the task done.
    pub done: bool,
    /// Why it did not, when it did not: `time`, `hands` or `ended`.
    pub cut: &'static str,
    pub seconds: f64,
    /// What its model calls cost, in dollars.
    pub cost: f64,
    /// The run's folder.
    pub folder: Option<PathBuf>,
}

/// Carries out the task on `chromium`, asking `clients`, and says how it went.
pub fn carry_out(given: Given, clients: Arc<dyn Clients>, chromium: Chromium) -> Outcome {
    let started = Instant::now();
    let cancelled = Arc::new(AtomicBool::new(false));
    let (commands, heard) = mpsc::channel();
    let away = Arc::new(Away { commands, cancelled: cancelled.clone(), hands: AtomicUsize::new(0), late: AtomicBool::new(false) });
    let teller = {
        let away = away.clone();
        Teller::new(move |told| away.hear(&told))
    };
    if let Some(limit) = given.limit {
        let away = Arc::downgrade(&away);
        std::thread::spawn(move || {
            std::thread::sleep(limit);
            if let Some(away) = away.upgrade() {
                away.late.store(true, Ordering::Release);
                away.stop();
            }
        });
    }
    let (mut tools, mut catalog) = Toolbox::new(None, Box::new(NoTools));
    catalog.push(tools.with_clock());
    let chat = Chat::default();
    let job = Job {
        goal: given.task,
        chat: chat.clone(),
        options: RunOptions {
            clients,
            models: Models { captcha: None, ..given.models },
            read_only: false,
            // The person handed the decisions over: there is nobody to ask.
            decides: true,
            steps: false,
            mode: Mode::Hybrid,
            language: String::new(),
            download_folder: None,
            profile: Profile::new(DEFAULT_FACTS),
            resources: Vec::new(),
            skills: skillset::SKILLS.iter().filter_map(|site| skill::built_in(site.name)).collect(),
            unattended: None,
            keeping: None,
            key_values: None,
        },
        tools: Box::new(tools),
        catalog,
        runs: given.runs.clone(),
        grants: None,
        files: Vec::new(),
    };
    let lines = Lines {
        teller: teller.clone(),
        commands: heard,
        cancelled: cancelled.clone(),
        host: Box::new(Desk { chromium: Mutex::new(Some(chromium)), cancelled, teller }),
        on_call: None,
    };
    let result = conduct(job, &lines);
    let done = result.is_ok();
    Outcome {
        answer: result.unwrap_or_else(|why| why),
        done,
        cut: match (done, away.late.load(Ordering::Acquire), away.hands.load(Ordering::Acquire) > HANDS) {
            (true, ..) => "",
            (_, true, _) => "time",
            (_, _, true) => "hands",
            _ => "ended",
        },
        seconds: started.elapsed().as_secs_f64(),
        cost: chat
            .snapshot()
            .iter()
            .filter_map(|line| match &line.item {
                Item::Agent { cost, .. } => Some(*cost),
                _ => None,
            })
            .sum(),
        folder: std::fs::read_dir(&given.runs).ok().and_then(|folders| folders.flatten().map(|folder| folder.path()).filter(|path| path.is_dir()).max()),
    }
}

/// The person who is not there: each thing the run asks of them is answered as it is told.
struct Away {
    commands: Sender<RunCommand>,
    cancelled: Arc<AtomicBool>,
    /// How many times the run handed the page over.
    hands: AtomicUsize,
    /// The benchmark's time for the task ran out.
    late: AtomicBool,
}

impl Away {
    fn hear(&self, told: &Told) {
        let command = match told {
            // Leave to do what cannot be taken back is not given; a detail is not known.
            Told::Question(question) if question.needs_decision() => {
                RunCommand::Answer { id: question.id.clone(), text: String::new(), allow: Some(false) }
            }
            Told::Question(question) => RunCommand::Skip { id: question.id.clone() },
            Told::Paused(_) if self.hands.fetch_add(1, Ordering::AcqRel) >= HANDS => return self.stop(),
            Told::Paused(_) => RunCommand::Message { text: NOBODY.into() },
            _ => return,
        };
        let _ = self.commands.send(command);
    }

    /// Stops the run, also one that waits for the person's word.
    fn stop(&self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.commands.send(RunCommand::Continue);
    }
}

/// The platform: one browser, and nobody's page in view.
struct Desk {
    /// Taken by the run's one browser.
    chromium: Mutex<Option<Chromium>>,
    cancelled: Arc<AtomicBool>,
    teller: Teller,
}

impl RunHost for Desk {
    fn page_in_view(&self) -> Option<(String, String)> {
        None
    }

    fn browser(&self, tabs: bool, read_only: bool) -> Box<dyn RunBrowser> {
        let chromium = self.chromium.lock().ok().and_then(|mut held| held.take()).expect("a request has one browser");
        Box::new(Tab::new(Box::new(chromium), Pace::new(self.cancelled.clone()), self.teller.clone()).with_tabs(tabs).reading_only(read_only))
    }

    fn on_sites(&self, _sites: &[String], _address: &str) -> bool {
        false
    }
}

/// The clock is the run's only tool.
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
