//! The parts of an order at work side by side: which begins when, what of theirs the person sees, what the person says to
//! them, and when the whole is over. All of it on the run's own thread, which has nothing else to do meanwhile.

mod parts;
mod person;

use std::{
    cell::RefMut,
    sync::{
        atomic::Ordering,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use super::{
    Crews,
    asks::Asks,
    order::Order,
    table::Came,
    worker::{Given, Over, Said, Shared, Worker, work},
};
use crate::{
    conduct::told_files::ToldFiles,
    mission::{Crew, Piece, PieceId, PieceState, RunCommand, Told},
    model::clip_text,
    recipes::site_of,
    task::{Task, Whole},
    words::{phrase, t},
    work::{WORKERS, Workspace},
};

/// How often the person's words and a stop are looked for while nothing comes from the parts.
const POLL: Duration = Duration::from_millis(50);
/// How far apart two parts begin, so that their tabs do not all open at once.
const APART: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 300 });
/// How long the person is waited for once only they can move the parts on: as long as a run waits for an answer.
const PATIENCE: Duration = if cfg!(test) { Duration::from_millis(400) } else { Duration::from_secs(900) };
/// How many parts end undone, one after another, before no more are begun: something is wrong with all of them then. Fewer
/// are enough while none was done.
const UNDONE: usize = 5;
const UNDONE_AT_FIRST: usize = 3;
/// The most letters of what a part does that the person's list shows.
const LINE: usize = 160;

/// What came of an order.
pub(super) struct Ended {
    pub(super) came: Vec<Came>,
    /// Why some were not begun, for the model.
    pub(super) closed: Option<String>,
    /// What the person answered to the parts, for the model.
    pub(super) answered: Vec<String>,
}

/// One part as whoever gave it out knows it.
struct Part {
    piece: Piece,
    /// The piece as the person's list has it.
    told: Piece,
    site: String,
    /// The line to its run while that goes on; let go, it waits for the person no longer.
    say: Option<Sender<RunCommand>>,
    live: bool,
    waits: Option<Wait>,
    /// Something was said to it since it began to wait: when it goes on, it is for that.
    spoken_to: bool,
    /// It was let go since enough others were done.
    unwanted: bool,
    began: Option<Instant>,
    came: Option<Came>,
}

/// What a part waits for from the person.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wait {
    /// Their word that they did what it says on its page.
    Word(String),
    /// Their answer to a question.
    Answer,
}

pub(super) struct Going<'a> {
    crews: &'a Crews<'a>,
    number: u32,
    order: &'a Order,
    /// The task and what the person gave, of the run that gives the parts out.
    lead: Task,
    given: Given,
    files: Vec<Workspace>,
    parts: Vec<Part>,
    asks: RefMut<'a, Asks>,
    say: Sender<(usize, Said)>,
    heard: Receiver<(usize, Said)>,
    told_files: ToldFiles,
    offered: Vec<String>,
    begun: Option<Instant>,
    /// No more tabs could be opened: one has to close first.
    full: bool,
    /// Why no more parts are begun.
    closed: Option<String>,
    stopped: bool,
    /// How many ended undone since the last one that was done.
    undone: usize,
    /// When anything last moved.
    moved: Instant,
    /// What the person was told that all of it waits for.
    paused: Option<(String, crate::ending::Waiting)>,
    status: String,
    runs: Vec<serde_json::Value>,
}

impl<'a> Going<'a> {
    pub(super) fn new(crews: &'a Crews<'a>, number: u32, order: &'a Order, lead: Task, given: Given) -> Self {
        let (say, heard) = mpsc::channel();
        let titles: Vec<&str> = order.parts.iter().map(|part| part.title.as_str()).collect();
        let parts = order
            .parts
            .iter()
            .map(|part| {
                let url = part.url.clone().unwrap_or_default();
                let piece = Piece { title: part.title.clone(), page: url.clone(), ..Piece::default() };
                Part { told: piece.clone(), piece, site: site_of(&url), say: None, live: false, waits: None, spoken_to: false, unwanted: false, began: None, came: None }
            })
            .collect();
        Self {
            crews,
            number,
            order,
            lead,
            given,
            files: crews.bench.files.parts(&titles),
            parts,
            asks: crews.asks.borrow_mut(),
            say,
            heard,
            told_files: ToldFiles::new(crews.bench.files.clone()),
            offered: Vec::new(),
            begun: None,
            full: false,
            closed: None,
            stopped: false,
            undone: 0,
            moved: Instant::now(),
            paused: None,
            status: String::new(),
            runs: Vec::new(),
        }
    }

    /// Has the parts worked on until all are over, as many at a time as the device carries. None when the run was stopped.
    pub(super) fn carry<'scope>(mut self, scope: &'scope thread::Scope<'scope, '_>, shared: &'scope Shared<'scope>) -> Option<Ended> {
        let title = if self.order.title.is_empty() { t("Parts of the task, side by side").to_owned() } else { self.order.title.clone() };
        self.tell(Told::Progress(phrase("Working on {} parts side by side: {}", &[&self.parts.len(), &title])));
        self.tell(Told::Crew(Crew { number: self.number, title, pieces: self.parts.iter().map(|part| part.piece.clone()).collect() }));
        loop {
            self.hear_a_stop();
            self.let_go_of_the_unwanted();
            self.begin(scope, shared);
            if !self.parts.iter().any(|part| part.live) && !self.more_can_begin() {
                break;
            }
            self.wait_for_the_person();
            self.show_how_it_stands();
            match self.heard.recv_timeout(POLL) {
                Ok(said) => {
                    self.hear(said);
                    while let Ok(said) = self.heard.try_recv() {
                        self.hear(said);
                    }
                    self.told_files.tell(|told| self.crews.lines.teller.tell(told));
                }
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
            }
            self.hear_the_person();
        }
        self.end()
    }

    fn tell(&self, told: Told) {
        self.crews.lines.teller.tell(told);
    }

    fn working(&self) -> usize {
        self.parts.iter().filter(|part| part.live && part.waits.is_none()).count()
    }

    fn live(&self) -> usize {
        self.parts.iter().filter(|part| part.live).count()
    }

    fn done(&self) -> usize {
        self.parts.iter().filter(|part| part.piece.state == PieceState::Done).count()
    }

    fn enough(&self) -> bool {
        self.done() >= self.order.enough
    }

    // ---- what begins, and what is let go

    fn hear_a_stop(&mut self) {
        if self.stopped || !self.crews.lines.cancelled.load(Ordering::Acquire) {
            return;
        }
        self.stopped = true;
        self.closed = Some(String::new());
        // A part that waits for the person hears it by this; one at work, by the stop itself.
        self.parts.iter_mut().for_each(|part| part.say = None);
    }

    /// Enough are done: whoever still waits for the person is not wanted any more.
    fn let_go_of_the_unwanted(&mut self) {
        if !self.enough() {
            return;
        }
        for part in self.parts.iter_mut().filter(|part| part.live && part.waits.is_some()) {
            part.unwanted = true;
            part.say = None;
        }
    }

    /// Whether a part that has not begun is to begin, now or when there is room.
    fn more_can_begin(&self) -> bool {
        self.closed.is_none() && !self.enough() && self.parts.iter().any(|part| part.piece.state == PieceState::Waiting)
    }

    /// Whether one more may begin now. Those that wait for the person keep their tabs and give their places away, up to as many
    /// again as work at once.
    fn has_room(&self) -> bool {
        let carries = self.crews.lines.host.carries().max(1);
        !self.full && self.working() < carries.min(self.order.enough.saturating_sub(self.done())) && self.live() < 2 * carries
    }

    fn begin<'scope>(&mut self, scope: &'scope thread::Scope<'scope, '_>, shared: &'scope Shared<'scope>) {
        while self.more_can_begin() && self.has_room() {
            if self.begun.is_some_and(|begun| begun.elapsed() < APART) {
                return;
            }
            let at = self.next();
            let piece = self.piece(at);
            let Some(beside) = self.crews.lines.host.beside(piece, &self.parts[at].piece.title) else {
                self.full = true;
                if self.live() == 0 {
                    self.closed = Some("no more tabs can be opened now.".into());
                }
                return;
            };
            let (tell_it, commands) = mpsc::channel();
            let worker = Worker { at, task: self.task(at), files: self.files[at].clone(), given: self.given.clone(), beside, commands, say: self.say.clone() };
            let began = thread::Builder::new().name(format!("sid-part-{}-{}", piece.crew, piece.piece)).spawn_scoped(scope, move || work(worker, shared));
            let now = Instant::now();
            self.begun = Some(now);
            self.moved = now;
            let part = &mut self.parts[at];
            part.began = Some(now);
            match began {
                Ok(_) => {
                    part.say = Some(tell_it);
                    part.live = true;
                    part.piece.state = PieceState::Working;
                }
                Err(why) => {
                    part.piece.state = PieceState::Failed;
                    part.piece.said = why.to_string();
                    part.came = Some(Came { state: PieceState::Failed, said: format!("It could not be begun: {why}"), ..Came::default() });
                    self.undone += 1;
                }
            }
            self.show(at);
        }
    }

    /// The next part to begin: the first on the site that has the fewest at work, so that no site has many at once while others
    /// wait, and one that stands in the way of a part is not met by all of them.
    fn next(&self) -> usize {
        let at_work = |site: &str| if site.is_empty() { 0 } else { self.parts.iter().filter(|part| part.live && part.site == site).count() };
        let waiting = self.parts.iter().enumerate().filter(|(_, part)| part.piece.state == PieceState::Waiting);
        waiting.min_by_key(|(at, part)| (at_work(&part.site), *at)).map(|(at, _)| at).expect("a part waits to begin")
    }

    fn piece(&self, at: usize) -> PieceId {
        PieceId { crew: self.number, piece: at as u32 + 1 }
    }

    /// The task of a part: that of the run, with the part in the place of the request, and without what was read out of the
    /// request for the run's own way through it.
    fn task(&self, at: usize) -> Task {
        let part = &self.order.parts[at];
        let mut task = self.lead.clone();
        task.whole = Some(Whole { request: std::mem::replace(&mut task.goal, part.task.clone()), shared: self.order.together.clone(), tell: self.order.tell.clone() });
        task.start_url.clone_from(&part.url);
        // It is said of all of them as often as of each ("all five report the price"), and one part can answer only for itself.
        task.done_when = if self.order.done_when.is_empty() { String::new() } else { format!("for the part {:?} alone, whatever becomes of the others: {}", part.title, self.order.done_when) };
        for lines in [&mut task.requirements, &mut task.approach, &mut task.watch_out, &mut task.web_results, &mut task.search_queries, &mut task.leads, &mut task.writes_with] {
            lines.clear();
        }
        task.milestones.clear();
        task.show_screen = false;
        // A part is not divided again.
        task.tools.retain(|tool| tool.id != WORKERS);
        task
    }

    // ---- the end

    fn end(mut self) -> Option<Ended> {
        if self.paused.take().is_some() {
            self.tell(Told::Resumed);
        }
        self.told_files.tell(|told| self.crews.lines.teller.tell(told));
        for at in 0..self.parts.len() {
            if self.parts[at].piece.state == PieceState::Waiting {
                self.parts[at].piece.state = PieceState::Left;
                self.show(at);
            }
        }
        self.tell(Told::Status(None));
        // The person may still answer what a part asked: the run hears it with the question.
        let (open, answered) = self.asks.end();
        for (id, text) in open {
            self.crews.inbox.orphan(id, text);
        }
        self.crews.keep_runs(std::mem::take(&mut self.runs));
        let came = self.parts.into_iter().map(|part| part.came.unwrap_or(Came { state: PieceState::Left, ..Came::default() })).collect();
        (!self.stopped).then_some(Ended { came, closed: self.closed, answered })
    }
}

/// One line of what a part says, for the person's list.
fn line(text: &str) -> String {
    clip_text(text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default(), LINE)
}

#[cfg(test)]
mod tests;
