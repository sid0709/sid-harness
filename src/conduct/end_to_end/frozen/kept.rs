//! What the models of a run are sent, kept word for word, and written down so that two recordings can be compared.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::Value;

use crate::{
    conduct::{Cards, options::Clients},
    decisions::Decisions,
    mission::picture::Drawer,
    openrouter::OpenRouter,
    ports::{Decider, Decision, Error, Model, ModelRequest, ModelResponse, Part, QuestionKind, Role, Verdicts},
};

/// Everything the models of a run were sent, by who was sent it and what for, each in the order it was sent. What is
/// asked side by side is of different kinds, so the order of the threads does not show.
#[derive(Clone, Default)]
pub(in crate::conduct::end_to_end) struct Kept {
    sent: Arc<Mutex<BTreeMap<String, Vec<Sent>>>>,
    /// The person of the run has the secure form.
    pub(super) in_form: bool,
}

enum Sent {
    Request(ModelRequest),
    Decision(Decision),
}

impl Kept {
    pub(super) fn for_a_person_with_the_form() -> Self {
        Kept { in_form: true, ..Kept::default() }
    }

    /// What the person of the run can be asked on.
    pub(super) fn cards(&self) -> Cards {
        Cards { secure_form: self.in_form, ..Cards::default() }
    }

    /// All the words the models were sent, and all the pictures.
    pub(in crate::conduct::end_to_end) fn all(&self) -> (Vec<String>, Vec<String>) {
        let (mut words, mut pictures) = (Vec::new(), Vec::new());
        for sent in self.sent.lock().unwrap().values().flatten() {
            match sent {
                Sent::Request(request) => {
                    words.push(request.schema.to_string());
                    for message in &request.messages {
                        words.push(message.text.clone());
                        pictures.extend(message.images.iter().cloned());
                    }
                }
                Sent::Decision(decision) => {
                    for part in &decision.state {
                        match part {
                            Part::Text(text) => words.push(text.clone()),
                            Part::Image(picture) => pictures.push(picture.clone()),
                        }
                    }
                    for question in decision.questions.values() {
                        words.push(question.instructions.clone());
                        words.extend(question.options.values().cloned());
                    }
                }
            }
        }
        (words, pictures)
    }

    /// `model`, with what it is sent kept as sent to `who`.
    pub(in crate::conduct::end_to_end) fn model(&self, who: &'static str, model: Box<dyn Model + Send + Sync>) -> Box<dyn Model + Send + Sync> {
        Box::new(Heard { inner: model, who, kept: self.clone() })
    }

    pub(super) fn decider(&self, who: &'static str, decider: Box<dyn Decider + Send + Sync>) -> Box<dyn Decider + Send + Sync> {
        Box::new(Heard { inner: decider, who, kept: self.clone() })
    }

    /// Leaves out what was sent `to`, a model and what for, and says how often that was.
    pub(super) fn leave_out(&self, to: &str) -> usize {
        self.sent.lock().unwrap().remove(to).map_or(0, |sent| sent.len())
    }

    fn add(&self, to: String, sent: Sent) {
        self.sent.lock().unwrap().entry(to).or_default().push(sent);
    }
}

/// A model, or a decision model, with what it is sent kept.
struct Heard<T> {
    inner: T,
    who: &'static str,
    kept: Kept,
}

impl Model for Heard<Box<dyn Model + Send + Sync>> {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.kept.add(format!("{} for {}", self.who, request.schema_name), Sent::Request(request.clone()));
        self.inner.complete(request)
    }
    fn complete_streaming(&self, request: ModelRequest, on_text: &mut dyn FnMut(&str)) -> Result<ModelResponse, Error> {
        self.kept.add(format!("{} for {}", self.who, request.schema_name), Sent::Request(request.clone()));
        self.inner.complete_streaming(request, on_text)
    }
    fn name(&self) -> &str {
        self.inner.name()
    }
}

impl Decider for Heard<Box<dyn Decider + Send + Sync>> {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        self.kept.add(format!("{} for {}", self.who, decision.rule), Sent::Decision(decision.clone()));
        self.inner.decide(decision)
    }
    fn name(&self) -> &str {
        self.inner.name()
    }
}

/// The clients of a run, each of which has what it is sent kept.
pub(in crate::conduct::end_to_end) struct Keeping {
    pub(in crate::conduct::end_to_end) inner: Arc<dyn Clients>,
    pub(in crate::conduct::end_to_end) kept: Kept,
}

impl Clients for Keeping {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.kept.model("the reader", self.inner.client(model))
    }
    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.kept.model("the driver", self.inner.driver(model))
    }
    fn summarizer(&self, model: &str, timeout: Duration) -> Box<dyn Model + Send + Sync> {
        self.kept.model("the summarizer", self.inner.summarizer(model, timeout))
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
        self.kept.decider("the decision model", self.inner.decider(model))
    }
    fn router(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        self.kept.decider("the router", self.inner.router(model))
    }
    fn drawer(&self) -> Result<Drawer, String> {
        self.inner.drawer()
    }
}

/// The recording: every request of every scene, one after another. A paragraph that was written down before is only
/// named, by its length and a number that no other words have, so that the whole can be read, and a changed word
/// changes the lines it stands in.
pub(super) struct Book {
    text: String,
    written: BTreeSet<String>,
    /// What differs from one run to the next and says nothing: the day.
    days: BTreeSet<String>,
}

/// The fewest characters that paragraphs seen before must have together to be named instead of written again.
const NAMED_FROM: usize = 160;
/// The most characters of a part of a form that stand on one line.
const ON_A_LINE: usize = 400;
/// What the clock of the computer reports (`tools::clock`), which is another time at every run.
const CLOCK: [&str; 6] = ["iso8601", "date", "time", "weekday", "utcOffset", "unixSeconds"];

impl Book {
    pub(super) fn new() -> Self {
        Book { text: String::new(), written: BTreeSet::new(), days: crate::prompt::today().into_iter().collect() }
    }

    /// Writes down what the models of one scene were sent.
    pub(super) fn scene(&mut self, name: &str, kept: &Kept) {
        // A scene that runs over midnight was told two days.
        self.days.extend(crate::prompt::today());
        for (to, all) in &*kept.sent.lock().unwrap() {
            for (at, sent) in all.iter().enumerate() {
                self.line(&format!("=== {name}: to {to}, {}", at + 1));
                match sent {
                    Sent::Request(request) => self.request(request),
                    Sent::Decision(decision) => self.decision(decision),
                }
            }
        }
    }

    fn request(&mut self, request: &ModelRequest) {
        for message in &request.messages {
            let who = match message.role {
                Role::System => "system",
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            let mut head = format!("--- {who}, {} characters", self.plain(&message.text).chars().count());
            if message.cache {
                head.push_str(", cached to its end");
            }
            if message.kept > 0 {
                let kept = message.text.get(..message.kept).expect("whole characters are kept");
                let _ = write!(head, ", its first {} cached", self.plain(kept).chars().count());
            }
            if !message.images.is_empty() {
                let _ = write!(head, ", {} pictures", message.images.len());
            }
            self.line(&head);
            self.words(&message.text);
        }
        self.line("--- the form of the reply");
        let mut parts = Vec::new();
        parts_of(&request.schema, "", &mut parts);
        self.words(&parts.join("\n\n"));
    }

    fn decision(&mut self, decision: &Decision) {
        for part in &decision.state {
            match part {
                Part::Text(text) => {
                    self.line(&format!("--- shown, {} characters", self.plain(text).chars().count()));
                    self.words(text);
                }
                Part::Image(_) => self.line("--- shown, a picture"),
            }
        }
        for (key, question) in &decision.questions {
            let kind = match question.kind {
                QuestionKind::YesNo => "yes or no",
                QuestionKind::Choice => "one of these",
            };
            self.line(&format!("--- asked as {key:?}, {kind}"));
            self.words(&question.instructions);
            for (option, text) in &question.options {
                self.words(&format!("- {option}: {text}"));
            }
        }
    }

    /// Writes down which texts the models may be given there are, a line each: how long each is, and a number that no
    /// other words have. Those that no scene is sent are held to their words by this.
    pub(super) fn texts(&mut self, folder: &Path) {
        self.line("=== the texts of the crate");
        let mut files = Vec::new();
        texts_in(folder, &mut files);
        files.sort();
        for file in files {
            let text = std::fs::read_to_string(&file).expect("a text").replace("\r\n", "\n");
            let name = file.strip_prefix(folder).expect("a file of the folder").to_string_lossy().replace('\\', "/");
            self.line(&format!("{name}: {} characters, {:016x}", text.chars().count(), number(&text)));
        }
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    fn line(&mut self, line: &str) {
        self.text.push_str(line);
        self.text.push('\n');
    }

    /// A text as it is written down: with the line ends of every other checkout, and with no day or time of its own.
    fn plain(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n");
        let text = self.days.iter().fold(text, |text, day| text.replace(day.as_str(), "(the day)"));
        if !text.contains("\"iso8601\"") {
            return text;
        }
        let timed = |line: &str| CLOCK.iter().find(|key| line.trim_start().starts_with(&format!("\"{key}\":")));
        text.split('\n').filter(|line| !line.starts_with("  \"timeZone\":")).map(|line| timed(line).map_or_else(|| line.to_owned(), |key| format!("  \"{key}\": (the clock)"))).collect::<Vec<_>>().join("\n")
    }

    /// Writes a text down by its paragraphs, naming those written before.
    fn words(&mut self, text: &str) {
        let text = self.plain(text);
        let mut before: Vec<&str> = Vec::new();
        for paragraph in text.split("\n\n") {
            if self.written.contains(paragraph) {
                before.push(paragraph);
                continue;
            }
            self.named(&mut before);
            self.line(paragraph);
            self.line("");
            self.written.insert(paragraph.to_owned());
        }
        self.named(&mut before);
    }

    /// Names paragraphs that were written down before, or writes them again when they are short.
    fn named(&mut self, before: &mut Vec<&str>) {
        if before.is_empty() {
            return;
        }
        let joined = before.join("\n\n");
        if joined.chars().count() < NAMED_FROM {
            self.line(&joined);
        } else {
            let begins: String = joined.chars().take(60).collect();
            let paragraphs = if before.len() == 1 { "a paragraph".to_owned() } else { format!("{} paragraphs", before.len()) };
            self.line(&format!("[as before, {paragraphs} of {} characters, {:016x}: {begins:?} ...]", joined.chars().count(), number(&joined)));
        }
        self.line("");
        before.clear();
    }
}

/// The form of a reply by its parts, each with where it stands in the form: two forms that differ in one part differ in
/// one line.
fn parts_of(form: &Value, at: &str, parts: &mut Vec<String>) {
    let whole = form.to_string();
    match form {
        Value::Object(fields) if whole.chars().count() > ON_A_LINE => {
            for (name, field) in fields {
                parts_of(field, &format!("{at}.{name}"), parts);
            }
        }
        Value::Array(items) if whole.chars().count() > ON_A_LINE => {
            for (index, item) in items.iter().enumerate() {
                parts_of(item, &format!("{at}[{index}]"), parts);
            }
        }
        _ => parts.push(format!("{at}: {whole}")),
    }
}

/// The number of some words (FNV-1a): the same words have the same one on every machine and in every build.
fn number(words: &str) -> u64 {
    words.bytes().fold(0xcbf2_9ce4_8422_2325, |number, byte| (number ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// The texts (`.md`) in `folder` and the folders in it.
fn texts_in(folder: &Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("a folder of the crate").flatten() {
        let path = entry.path();
        if path.is_dir() {
            texts_in(&path, files);
        } else if path.extension().is_some_and(|end| end == "md") {
            files.push(path);
        }
    }
}
