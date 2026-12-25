//! The small call that says whether a request is unclear, played: what it answers and when, so that a test knows which came first.

use super::*;
use crate::ports::{ErrorKind, ModelRequest, ModelResponse};

/// How long a scripted model waits for another before the test has failed.
const LONGEST: Duration = Duration::from_secs(30);

/// What the small call answers, and what the models of a run read.
#[derive(Clone, Default)]
pub(in crate::conduct::end_to_end) struct Judge {
    /// None: it fails.
    reply: Option<&'static str>,
    /// It answers when the run is over at the earliest.
    never: bool,
    /// It answers when the page was looked at this often.
    after: usize,
    /// How often it was.
    pub(in crate::conduct::end_to_end) looks: Arc<AtomicUsize>,
    /// The stop of the run, pressed before it answers.
    pub(in crate::conduct::end_to_end) stops: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    stopping: bool,
    /// What it was shown, and what the reader of the request was.
    shown: Arc<Mutex<Vec<String>>>,
    read: Arc<Mutex<Vec<String>>>,
    /// Its thread is through, with what came of it sent or told.
    over: Arc<AtomicBool>,
    released: Arc<AtomicBool>,
}

/// What of a run is held back until the small call is through.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::conduct::end_to_end) enum Waits {
    Nothing,
    /// The reading of the request.
    Reading,
    /// The step planned after so many others.
    Step(usize),
}

impl Judge {
    pub(in crate::conduct::end_to_end) fn says(reply: &'static str) -> Self {
        Self { reply: Some(reply), ..Self::default() }
    }

    pub(in crate::conduct::end_to_end) fn fails() -> Self {
        Self::default()
    }

    pub(in crate::conduct::end_to_end) fn never() -> Self {
        Self { never: true, ..Self::default() }
    }

    pub(in crate::conduct::end_to_end) fn after_looks(self, after: usize) -> Self {
        Self { after, ..self }
    }

    pub(in crate::conduct::end_to_end) fn stopping(self) -> Self {
        Self { stopping: true, ..self }
    }

    pub(in crate::conduct::end_to_end) fn shown(&self) -> Vec<String> {
        // One whose answer nobody waited for may have been asked a moment ago.
        self.shown.lock().unwrap().clone()
    }

    pub(in crate::conduct::end_to_end) fn read(&self) -> Vec<String> {
        self.read.lock().unwrap().clone()
    }

    pub(in crate::conduct::end_to_end) fn let_go(&self) {
        self.released.store(true, Ordering::Release);
    }

    pub(in crate::conduct::end_to_end) fn wait_until_over(&self) {
        until(|| self.over.load(Ordering::Acquire));
    }

    fn answer(&self) -> Result<ModelResponse, Error> {
        if self.never {
            until(|| self.released.load(Ordering::Acquire));
        }
        until(|| self.looks.load(Ordering::Acquire) >= self.after);
        if self.stopping && let Some(stop) = &*self.stops.lock().unwrap() {
            stop.store(true, Ordering::Release);
        }
        let content = self.reply.ok_or_else(|| Error::new(ErrorKind::Server, "it is down"))?;
        Ok(ModelResponse { content: content.into(), ..Default::default() })
    }
}

fn until(done: impl Fn() -> bool) {
    let begun = std::time::Instant::now();
    while !done() {
        assert!(begun.elapsed() < LONGEST, "what the script waits for does not come");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The scripted clients with the small call among them.
pub(in crate::conduct::end_to_end) struct Judging {
    pub(in crate::conduct::end_to_end) inner: Arc<dyn Clients>,
    pub(in crate::conduct::end_to_end) judge: Judge,
    pub(in crate::conduct::end_to_end) waits: Waits,
}

/// A model that is asked whether the request is unclear, or anything else that the script answers.
struct Reader {
    inner: Box<dyn Model + Send + Sync>,
    judge: Judge,
    waits: bool,
    judged: AtomicBool,
}

/// The driving model, which may wait before a step.
struct Driver {
    inner: Box<dyn Model + Send + Sync>,
    judge: Judge,
    waits: Waits,
    steps: AtomicUsize,
}

impl Model for Reader {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let text = request.messages.iter().map(|message| message.text.as_str()).collect::<Vec<_>>().join("\n");
        if request.schema_name == "unclear" {
            self.judged.store(true, Ordering::Release);
            self.judge.shown.lock().unwrap().push(text);
            return self.judge.answer();
        }
        self.judge.read.lock().unwrap().push(text);
        if self.waits {
            self.judge.wait_until_over();
        }
        self.inner.complete(request)
    }
    fn name(&self) -> &str {
        self.inner.name()
    }
}

impl Drop for Reader {
    /// The thread that asked lets go of its model last: what came of it is where the run finds it by then.
    fn drop(&mut self) {
        if self.judged.load(Ordering::Acquire) {
            self.judge.over.store(true, Ordering::Release);
        }
    }
}

impl Model for Driver {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        if self.waits == Waits::Step(self.steps.fetch_add(1, Ordering::AcqRel)) {
            self.judge.wait_until_over();
        }
        self.inner.complete(request)
    }
    fn name(&self) -> &str {
        self.inner.name()
    }
}

impl Clients for Judging {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        let waits = self.waits == Waits::Reading;
        Box::new(Reader { inner: self.inner.client(model), judge: self.judge.clone(), waits, judged: AtomicBool::new(false) })
    }
    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        Box::new(Driver { inner: self.inner.driver(model), judge: self.judge.clone(), waits: self.waits, steps: AtomicUsize::new(0) })
    }
    fn summarizer(&self, model: &str, timeout: Duration) -> Box<dyn Model + Send + Sync> {
        self.inner.summarizer(model, timeout)
    }
    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        self.inner.keyed(model, effort)
    }
    fn openrouter(&self) -> bool {
        self.inner.openrouter()
    }
    fn decisions(&self, model: &str) -> Decisions {
        self.inner.decisions(model)
    }
    fn decider(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        self.inner.decider(model)
    }
    fn router(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        self.inner.router(model)
    }
    fn drawer(&self) -> Result<Drawer, String> {
        self.inner.drawer()
    }
}
