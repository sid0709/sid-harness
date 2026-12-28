use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::Ordering,
        mpsc::{Receiver, RecvTimeoutError, TryRecvError},
    },
    time::{Duration, SystemTime},
};

use crate::{
    grants,
    intake::Sheet,
    kept,
    lookup::{Draft, Online},
    milestones::Milestones,
    observe::without_fragment,
    ports::Model,
    run::{Agent, Config, Question, Step},
    task::Task,
    thread::{Carried, Via},
    tools::ToolPort,
    trace,
};

use crate::words::phrase;

use super::history::{Outcome, history_budget, history_read_back};
use super::{
    Job, Lines,
    abilities::{Abilities, Bench, with_files},
    allowed_phrase, check,
    execution::run_heard,
    inbox::Inbox,
    options::RunOptions,
    search::{self, DRAFT_WAIT},
    told_files::ToldFiles,
    unclear::Asking,
    watch::{Watch, Watched},
    workers::{Crews, WithCrews},
};
use crate::{chat::Chat, mission::{DraftNote, Told}};

/// The draft of a fact's answer: in hand, or on its way from the search.
pub(super) enum Drafting {
    Ready(Draft),
    Coming(Receiver<Online>),
}

/// What a browser run is told besides its task, and what it leaves for the chat when it ends.
#[derive(Default)]
pub struct Journey {
    /// The chat and the run's name in it, for what the person says while the run goes on.
    chat: Option<(Chat, String)>,
    drafting: Option<Drafting>,
    /// Where the run started, which a draft's page must be on to be opened.
    start_url: Option<String>,
    /// Whether the run starts on the page the person has open, as it is (`Sheet::stays`): its start
    /// is that page, which is not opened again.
    pub(super) stays: bool,
    looks: u32,
    /// The last page looked at: its address and title.
    pub page: (String, String),
    /// Whether the run ended on the search's draft, confirmed on the page.
    pub checked_draft: bool,
    /// The step the run ended with, when it ended by itself.
    pub last: Option<Step>,
    /// What the run waits for the person to do, while it does.
    pub waiting: Option<String>,
    /// The pause told for the person's hand on the page while the run watches it (`verification.rs`): told once for the
    /// whole wait, however many looks the run answers meanwhile.
    pub(super) hand_told: Option<String>,
    /// Where a yes the person gives is kept, and the request it is given for.
    keeping: Option<(PathBuf, String)>,
    /// The person's Memory Vault keeps what lasts by itself after the run: no answer the run typed is offered to keep.
    pub(super) keeps_memories: bool,
    /// How long the person is waited for with a form of the view's own, for what only they can type (`execution/secure_form.rs`). None when no
    /// form is to be shown.
    pub(super) form_wait: Option<Duration>,
    /// The request being read into what it asks for, on a thread of its own, for a run that did not wait for it (the run on the connected
    /// apps: a model that thinks takes 15 to 35 seconds, and the run has work to begin on): it is told to the run when it is read
    /// (`apply_sheet`).
    pub sheet: Option<Receiver<Result<Sheet, String>>>,
    /// The files the run makes, told to the person as they come.
    pub(super) files: Option<ToldFiles>,
    /// What the run may ask the person of what they meant.
    pub(super) asking: Asking,
}

impl Journey {
    pub(super) fn with_draft(drafting: Option<Drafting>) -> Self {
        Self {
            drafting,
            ..Self::default()
        }
    }

    /// Takes the request's sheet when it is read (`sheet`) and tells it to the run, as what its end is checked against; and gives the question
    /// for the writes the request asks for, when it asks for any: asked once, as the run goes on reading. Nothing while the request is
    /// still being read.
    pub fn apply_sheet(
        &mut self,
        agent: &Agent,
        run: &str,
        tools: &dyn ToolPort,
    ) -> Option<Question> {
        let read = match self.sheet.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                self.sheet = None;
                return None;
            }
            Ok(read) => read,
        };
        self.sheet = None;
        if let Ok(sheet) = read
            && agent.apply_checks(run, &sheet).is_err()
        {
            return None;
        }
        agent.offer_tool_grant(run, tools).ok().flatten()
    }

    /// Keeps each yes the person gave to a question that asked leave, for the next run on its
    /// site, and says what is allowed from now on.
    pub fn keep_grants(&self, agent: &Agent, run: &str) -> Vec<String> {
        let given = agent.take_grants(run);
        let Some((path, goal)) = &self.keeping else {
            return Vec::new();
        };
        let today: String = trace::rfc3339(SystemTime::now()).chars().take(10).collect();
        let mut said = Vec::new();
        for (url, from, kind) in given {
            // Read again under the lock, so that a yes another run kept meanwhile stays.
            let _held = kept::lock(path).ok();
            let mut held = grants::load(path);
            if let Some(given) = held.remember(&url, &from, kind, &today, goal) {
                match grants::save(path, &held) {
                    Ok(()) => said.push(phrase(
                        "Remembered: {} on {} is allowed from now on.",
                        &[&allowed_phrase(kind), &given.site],
                    )),
                    Err(why) => eprintln!("Sid: the permission could not be kept: {why}"),
                }
            }
        }
        said
    }

    /// Tells the person of the files that came since the last time.
    pub(super) fn tell_files(&mut self, tell: impl Fn(Told)) {
        if let Some(files) = &mut self.files {
            files.tell(tell);
        }
    }

    /// The person wrote while the run went on: the chat keeps it, with the files they handed over with it, and the run is told
    /// of it as this says it.
    pub(super) fn heard(&self, text: &str) -> String {
        let Some((chat, run)) = &self.chat else { return text.to_owned() };
        let files = chat.take_attached();
        chat.said_with(run, Via::Say, text, &files);
        with_files(text, &files)
    }

    /// Whether what the person says next comes with files, which the run has not seen.
    pub(super) fn brings_files(&self) -> bool {
        self.chat.as_ref().is_some_and(|(chat, _)| !chat.handed_over().is_empty())
    }

    /// The person answered a question of the run, which the run keeps; the chat keeps it when files came with it.
    pub(super) fn answered(&self, text: String) -> String {
        match &self.chat {
            Some(_) if self.brings_files() => self.heard(&text),
            _ => text,
        }
    }

    /// The draft to check on this look, when there is one, and whether this look is the first. The
    /// first look waits a while for a draft still being written.
    pub fn draft_for_look(&mut self) -> (Option<Draft>, bool) {
        let first = self.looks == 0;
        self.looks += 1;
        let ready = match self.drafting.take() {
            Some(Drafting::Ready(draft)) => Some(draft),
            Some(Drafting::Coming(waiting)) => {
                match waiting.recv_timeout(if first { DRAFT_WAIT } else { Duration::ZERO }) {
                    Ok(online) => online.draft,
                    Err(RecvTimeoutError::Timeout) => {
                        self.drafting = Some(Drafting::Coming(waiting));
                        None
                    }
                    Err(RecvTimeoutError::Disconnected) => None,
                }
            }
            None => None,
        };
        (ready, first)
    }

    /// Whether a draft of another page than the one looked at may be opened to check it there.
    pub fn may_open(&self, shown: &str, draft: &str) -> DraftPage {
        if without_fragment(shown) == without_fragment(draft) {
            DraftPage::Shown
        } else if search::on_task_site(self.start_url.as_deref(), draft) {
            DraftPage::Open
        } else {
            DraftPage::Elsewhere
        }
    }
}

/// Where the page a draft came from is, as seen from the page looked at.
#[derive(Debug, PartialEq, Eq)]
pub enum DraftPage {
    /// It is the one looked at, which is looked at again.
    Shown,
    /// Another one, which the run may go to.
    Open,
    /// One on another site than the task's, where the run is not taken.
    Elsewhere,
}

/// A run of the harness on the tab.
pub(super) struct Leg {
    pub(super) task: Task,
    /// The model that drives it.
    pub(super) model: String,
    pub(super) journey: Journey,
    pub(super) by: &'static str,
    pub(super) carried: Option<Carried>,
}

/// Runs the harness on the tab, and keeps how it ended in the chat.
pub(super) fn browse(
    job: &Job,
    leg: Leg,
    bench: &Bench,
    folder: &Path,
    outcome: &Outcome<'_>,
    lines: &Lines,
) -> Result<String, String> {
    let Leg {
        task,
        model,
        mut journey,
        by,
        carried,
    } = leg;
    let cancelled = &*lines.cancelled;
    // What the person says is heard by the run, and by the parts of its task while it has them worked on side by side.
    let inbox = Inbox::new(&lines.commands);
    // A request that can be read in two ways is asked about before a page is opened for it, when that is known by now.
    if journey.asking.asks_first(&inbox) {
        check(cancelled)?;
        return ends_asking(by, journey, carried, outcome, lines);
    }
    let mut browser = lines.host.browser(task.tabs, job.options.read_only);
    browser.work_with(bench.files.clone());
    browser.work_in(bench.shop.clone());
    // A run that goes on with the chat works on the page as it is when it already shows where the
    // run starts: opening it again would lose what was typed on it. So does a run that starts on the
    // page the person has open.
    if let Some(url) = &task.start_url
        && !journey.stays
        && (task.conversation.trim().is_empty() || !browser.shows(url))
        && let Err(error) = browser.open(url)
    {
        check(cancelled)?;
        return outcome.broke(phrase("Could not open {}: {}", &[&url, &error.message]));
    }
    journey.chat = Some((outcome.chat.clone(), outcome.run.to_owned()));
    journey.start_url = task.start_url.clone();
    journey.keeping = job.grants.clone().map(|path| (path, job.goal.clone()));
    journey.keeps_memories = job.options.keeping.is_some();
    // Nobody is there to fill one in for a scheduled run, and one that only reads types nothing.
    let in_form = lines.host.cards().secure_form && job.options.unattended.is_none() && !job.options.read_only;
    journey.form_wait = in_form.then_some(super::execution::ANSWER_WAIT);
    journey.files = Some(ToldFiles::new(bench.files.clone()));
    if !task.milestones.is_empty() {
        lines.teller.tell(Told::Plan(Milestones::with_tools(
                &task.milestones,
                job.tools.connected(&task.tools),
            )));
    }
    let watch = Watch {
        teller: lines.teller.clone(),
        cancelled: lines.cancelled.clone(),
        on_call: lines.on_call,
    };
    let agent = agent(&job.options, &model, folder, &watch).with_files(bench.files.clone());
    let id = agent.start(task, job.options.profile.clone());
    // What the request writes with the connected tools is asked once, now, and not at the first write: the run goes on reading while the
    // card waits, and by the time it writes the person has most likely answered (a run was held 15 minutes at its first write, with nothing
    // left to read, for a person who was at another task). A run that nobody watches is not asked: its calls wait as they did.
    if job.options.unattended.is_none()
        && let Ok(Some(offer)) = agent.offer_tool_grant(&id, job.tools.as_ref())
    {
        lines.teller.tell(Told::Question(offer));
    }
    // A key of the Key Vault sent in a request is the harness's to send (`keys::request`).
    let tools = super::key_tools::WithKeys::new(
        job.tools.as_ref(),
        job.options.profile.vault.keys.clone(),
        job.options.key_values.clone(),
        crate::keys::request::https(),
    );
    let tools = Abilities::new(&tools, bench);
    let tools = WithCrews { tools: &tools, crews: Crews::new(&agent, &id, &model, &job.options, bench, folder, lines, &inbox) };
    let result = run_heard(&agent, &id, browser.as_mut(), &inbox, &tools, &mut journey);
    journey.tell_files(|told| lines.teller.tell(told));
    browser.release_pickers();
    browser.hide_cursor();
    count_keys(&job.options, &agent, &id);
    agent.end(&id);
    if by == "browser" {
        lines.teller.tell(Told::Draft(DraftNote::Settled {
                checked: journey.checked_draft,
            }));
    }
    let stopped = cancelled.load(Ordering::Acquire);
    if !stopped && journey.asking.asks() {
        return ends_asking(by, journey, carried, outcome, lines);
    }
    match (&journey.last, &result) {
        (Some(last), _) => outcome.ran(by, last, &journey, &result, carried),
        // A run stopped while it waited for the person is theirs to go on with.
        (None, Err(_)) if stopped && journey.waiting.is_some() => {
            outcome.waiting(by, &journey, carried);
        }
        (None, Err(error)) if !stopped => {
            let _ = outcome.broke(error.clone());
        }
        _ => {}
    }
    result
}

/// The run ends with what it asks the person: the chat keeps it as what the agent waits for, and the card stands under the run.
fn ends_asking(by: &'static str, mut journey: Journey, carried: Option<Carried>, outcome: &Outcome<'_>, lines: &Lines) -> Result<String, String> {
    let (unclear, sent_from) = journey.asking.take_asked().unwrap_or_default();
    let page = if journey.page.0.is_empty() { sent_from } else { journey.page };
    outcome.asks(by, &unclear, page, carried);
    let words = unclear.words();
    lines.teller.tell(Told::Unclear { unclear, waits: false });
    Ok(words)
}

/// The keys of the Key Vault a run typed are counted as used.
pub(super) fn count_keys(options: &RunOptions, agent: &Agent, id: &str) {
    let Some(folder) = &options.keeping else { return };
    let now = crate::diary::millis(crate::tools::clock::local_now());
    for name in agent.keys_typed(id) {
        if let Err(error) = crate::keys::used(folder, &name, now) {
            eprintln!("A use of the key {name:?} was not counted: {error}");
        }
    }
}

/// The harness as the reference runner sets it up, with the models chosen in Settings.
pub(super) fn agent(options: &RunOptions, model: &str, folder: &Path, watch: &Watch) -> Agent {
    let config = Config {
        history_tokens: history_budget(model),
        history_read_back: history_read_back(model),
        // Nobody is there to answer a scheduled run's question for a detail; and it has a clock.
        answer_waits: options.unattended.is_none(),
        budget: options
            .unattended
            .as_ref()
            .map(|unattended| Duration::from_secs(unattended.limits.minutes * 60)),
        ..Config::default()
    };
    // The models that plan a step are the ones the run waits on: the panel says how long they take, and a Stop is heard
    // while they are asked (`watch.rs`).
    let watched = |model: Box<dyn Model + Send + Sync>| -> Box<dyn Model + Send + Sync> {
        Box::new(Watched::new(model, watch))
    };
    let mut agent = Agent::new(config, watched(options.driver(model)))
        .with_trace_dir(folder)
        .with_decider(options.decider());
    if let Some(captcha) = options.captcha().filter(|captcha| *captcha != model) {
        agent = agent.with_captcha_model(watched(options.client(captcha)));
    }
    if let Some(writer) = options.summary().filter(|writer| *writer != model) {
        agent = agent.with_summarizer(options.client(writer));
    }
    if let Some(planner) = options.planning().filter(|planner| *planner != model) {
        agent = agent.with_planner(options.client(planner));
    }
    if let Some(stronger) = options.stronger(model) {
        agent = agent.with_escalation(watched(stronger));
    }
    if let Some(stand_in) = options.stand_in(model) {
        agent = agent.with_stand_in(watched(stand_in));
    }
    agent
}
