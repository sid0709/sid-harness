//! One chat's thread, kept as the reference runner keeps it: what the person said and how each
//! run ended, told to the next run's router, intake, models and browser
//! (`crate::thread`), and the files its runs work with (`crate::work`). It lasts as long as the
//! chat does.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;
use crate::{
    thread::{Carried, Digest, Item, Line, Page, Plan, Rendered, Thread, Via},
    work::{WorkFile, Workspace},
};

#[derive(Clone, Default)]
pub struct Chat {
    thread: Arc<Mutex<Thread>>,
    files: Arc<Mutex<Files>>,
    /// Set when the person asked to take the last task up again: what they say next goes on with it.
    continuing: Arc<AtomicBool>,
    /// Set when the person answered the card of the last turn that asked them something (`mission::Round`).
    answering: Arc<AtomicBool>,
}

/// The files of a chat, once it has a folder for them, and those handed over since the person last said something.
#[derive(Default)]
struct Files {
    workspace: Option<Workspace>,
    attached: Vec<WorkFile>,
}

/// How a run ended, as its chat keeps it.
#[derive(Clone, Debug, Default)]
pub struct Ending {
    /// The route the router took, when it gave one.
    pub route: Option<String>,
    /// What answered: `talk`, `apps`, `image`, `browser`, `content` or `runner`.
    pub by: &'static str,
    /// `done`, `need_person`, `stuck` or `failed`.
    pub status: &'static str,
    pub text: String,
    pub page: (String, String),
    /// The lines of the page the answer was read from.
    pub quotes: Vec<String>,
    pub assumed: Vec<String>,
    pub stop: Option<Value>,
    pub seconds: f64,
    pub cost: f64,
    pub carried: Option<Carried>,
}

impl Chat {
    /// The lines of the thread so far, for a file or a log.
    pub fn snapshot(&self) -> Vec<Line> {
        self.lock().lines.clone()
    }

    /// Whether nothing was said in the chat yet.
    pub fn is_empty(&self) -> bool {
        self.lock().lines.is_empty()
    }

    /// A chat taken up again from the lines a file kept.
    pub fn restored(lines: Vec<Line>) -> Self {
        Self {
            thread: Arc::new(Mutex::new(Thread {
                lines,
                ..Thread::default()
            })),
            ..Self::default()
        }
    }

    /// Has the chat keep its files in `folder`, the ones there already with them: a platform that keeps the chat keeps its
    /// files beside it. One that does not has them in the folder of the first run that needs one (`files_in`).
    pub fn keep_files_in(&self, folder: impl Into<PathBuf>) {
        let folder = folder.into();
        let mut files = self.files();
        // The list a run works with is the one to go on with: a second of the same folder would not know what it does.
        if files.workspace.as_ref().is_none_or(|held| held.folder() != folder) {
            files.workspace = Some(Workspace::open(folder));
        }
    }

    /// The chat's files; none before it has a folder for them.
    pub fn workspace(&self) -> Option<Workspace> {
        self.files().workspace.clone()
    }

    /// The chat's files, in `folder` when it has no other place for them.
    pub(crate) fn files_in(&self, folder: &Path) -> Workspace {
        self.files().workspace.get_or_insert_with(|| Workspace::open(folder)).clone()
    }

    /// Takes in a copy of a file the person hands over with what they ask next. `folder` is where the chat keeps its files
    /// when it was given no place for them.
    pub fn attach(&self, from: &Path, folder: &Path) -> Result<WorkFile, String> {
        let file = self.files_in(folder).give(from)?;
        self.hand_over(std::slice::from_ref(&file));
        Ok(file)
    }

    /// These files of the chat go with what the person says next, to a run at work or as a request of its own: the run that
    /// hears it is told of them with the words. A platform that copies large files does so first (`Workspace::take`).
    pub fn hand_over(&self, files: &[WorkFile]) {
        let mut held = self.files();
        for file in files {
            if !held.attached.iter().any(|known| known.name == file.name) {
                held.attached.push(file.clone());
            }
        }
    }

    /// They do not go with it after all: nothing was said.
    pub fn withdraw(&self, files: &[WorkFile]) {
        self.files().attached.retain(|held| !files.iter().any(|file| file.name == held.name));
    }

    /// The files that go with what the person says next, which no run has heard of.
    pub fn handed_over(&self) -> Vec<WorkFile> {
        self.files().attached.clone()
    }

    /// The files handed over since the person last said something, which what they say now is about.
    pub(crate) fn take_attached(&self) -> Vec<WorkFile> {
        std::mem::take(&mut self.files().attached)
    }

    fn files(&self) -> MutexGuard<'_, Files> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn render(&self) -> Rendered {
        self.lock().render(now())
    }

    /// The person asks to take the last task up again (a Continue button): what they say next goes on with it, on its pages
    /// or with its tools, told where it stood. `false` takes that back, when no run could begin.
    pub fn continue_next(&self, continuing: bool) {
        self.continuing.store(continuing, Ordering::Release);
    }

    pub(crate) fn take_continuing(&self) -> bool {
        self.continuing.swap(false, Ordering::AcqRel)
    }

    /// What the person says next is what they picked on the card of the turn that asked them (`mission::Effects::answers`): it belongs to
    /// that turn, whatever was tried since, and is not asked about again. `false` takes that back, when no run could begin.
    pub fn answer_next(&self, answering: bool) {
        self.answering.store(answering, Ordering::Release);
    }

    pub(crate) fn take_answering(&self) -> bool {
        self.answering.swap(false, Ordering::AcqRel)
    }

    /// The chat as the run of an answer is told it (`Thread::as_it_asked`).
    pub(crate) fn as_it_asked(&self) -> Self {
        Self::restored(self.lock().as_it_asked().lines)
    }

    /// The address and title of the page the turn that asked was about.
    pub(crate) fn asked_on(&self) -> Option<(String, String)> {
        self.lock().asked_on().map(|page| (page.url.clone(), page.title.clone()))
    }

    /// Whether the last task did not come to its end, so that there is something to go on with (`Thread::unfinished`).
    pub fn unfinished(&self) -> bool {
        self.lock().unfinished()
    }

    /// What a summary is to be written from, when the chat has grown long enough to want one.
    pub fn compaction(&self) -> Option<Plan> {
        self.lock().compaction()
    }

    pub fn said(&self, run: &str, via: Via, text: &str) {
        self.said_with(run, via, text, &[]);
    }

    /// What the person said, with the files they handed over with it.
    pub(crate) fn said_with(&self, run: &str, via: Via, text: &str, files: &[WorkFile]) {
        self.push(
            run,
            Item::User {
                via,
                text: text.to_owned(),
                files: files.iter().map(|file| file.name.clone()).collect(),
            },
        );
    }

    /// One call that was not the browser's, such as what was picked on a page.
    pub fn tool(&self, run: &str, name: &str, args: Value, digest: Digest) {
        self.push(
            run,
            Item::Tool {
                name: name.into(),
                conn: "page".into(),
                args,
                ok: true,
                digest,
            },
        );
    }

    pub fn ended(&self, run: &str, ending: Ending) {
        let (url, title) = ending.page;
        self.push(
            run,
            Item::Agent {
                route: ending.route,
                by: ending.by.into(),
                status: ending.status.into(),
                text: ending.text,
                page: Page { url, title },
                quotes: ending.quotes,
                assumed: ending.assumed,
                stop: ending.stop,
                seconds: ending.seconds,
                cost: ending.cost,
                carried: ending.carried.filter(|carried| !carried.is_empty()),
            },
        );
    }

    pub fn summarized(&self, run: &str, text: String, plan: &Plan, model: &str) {
        self.push(
            run,
            Item::Summary {
                text,
                keep_from: plan.keep_from.clone(),
                covered: plan.covered,
                model: model.into(),
            },
        );
    }

    fn push(&self, run: &str, item: Item) {
        self.lock()
            .lines
            .push(Line::new(run, item, SystemTime::now()));
    }

    fn lock(&self) -> MutexGuard<'_, Thread> {
        self.thread.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The time in seconds, for how long ago the last turn was.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::Handed;

    #[test]
    fn a_file_handed_over_is_the_next_requests_and_stays_the_chats() {
        let folder = tempfile::tempdir().unwrap();
        let cv = folder.path().join("cv.txt");
        std::fs::write(&cv, "Ada").unwrap();
        let chat = Chat::default();
        assert!(chat.workspace().is_none());
        let kept = folder.path().join("chat");
        chat.attach(&cv, &kept).unwrap();
        chat.clone().attach(&cv, &folder.path().join("elsewhere")).unwrap();
        assert_eq!(chat.take_attached().iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["cv.txt"], "the same file twice is one");
        assert!(chat.take_attached().is_empty());
        assert_eq!(chat.workspace().unwrap().path("cv.txt"), Some(kept.join("cv.txt")));
        let again = Chat::restored(chat.snapshot());
        again.keep_files_in(&kept);
        let list = again.workspace().unwrap();
        again.keep_files_in(&kept);
        list.write("notes.txt", b"x", crate::work::Origin::Made, "").unwrap();
        assert_eq!(again.workspace().unwrap().files().len(), 2, "the same folder keeps the list it has");
        chat.workspace().unwrap().changes();
        assert_eq!(again.workspace().unwrap().files(), chat.workspace().unwrap().files());
    }

    #[test]
    fn files_the_chat_took_in_go_with_the_next_words_unless_they_are_withdrawn() {
        let folder = tempfile::tempdir().unwrap();
        let chat = Chat::default();
        chat.keep_files_in(folder.path().join("chat"));
        let picture = |name: &str| Handed::Bytes { name: name.into(), bytes: name.as_bytes().into() };
        let taken = chat.workspace().unwrap().take(&[picture("one.png"), picture("two.png")]).unwrap();
        assert!(chat.handed_over().is_empty(), "taken in is not said yet");
        let files: Vec<WorkFile> = taken.into_iter().map(|one| one.file).collect();
        chat.hand_over(&files);
        chat.hand_over(&files[..1]);
        assert_eq!(chat.handed_over(), files);
        chat.withdraw(&files[..1]);
        assert_eq!(chat.take_attached(), files[1..]);
        assert!(chat.handed_over().is_empty());
    }

    #[test]
    fn the_run_of_an_answer_is_told_the_chat_as_it_stood_when_it_asked() {
        let chat = Chat::default();
        assert!(!chat.take_answering() && chat.asked_on().is_none() && chat.as_it_asked().is_empty());
        let ended = |run: &str, status: &'static str, text: &str, address: &str| {
            let page = (address.to_owned(), "A page".to_owned());
            chat.ended(run, Ending { route: Some("act".into()), by: "browser", status, text: text.into(), page, ..Ending::default() });
        };
        chat.said("one", Via::Chat, "Water the plants list");
        ended("one", "done", "Done.", "https://garden.example/list");
        chat.said("two", Via::Chat, "Renew my permit");
        ended("two", "need_person", "Which permit do you mean?", "https://permits.example/?of=me");
        // Told as it is while nothing came of it since.
        assert_eq!(chat.as_it_asked().render(), chat.render());
        // The person changed their answer, and the run after it could not start.
        chat.said("three", Via::Chat, "At home");
        chat.said("four", Via::Chat, "Which permit do you mean? At work");
        ended("four", "failed", "There is no network.", "");
        chat.answer_next(true);
        assert!(chat.take_answering() && !chat.take_answering(), "for the next words alone");
        let told = chat.as_it_asked().render();
        assert_eq!(told.waiting.as_deref(), Some("Which permit do you mean?"));
        assert!(told.browser.contains("Water the plants") && !told.browser.contains("At home") && !told.browser.contains("no network"), "{}", told.browser);
        assert_eq!(chat.asked_on(), Some(("https://permits.example/?of=me".into(), "A page".into())));
        assert!(chat.render().browser.contains("At home"), "the chat itself keeps all of it");
        assert_eq!(chat.snapshot().len(), 7);
    }

    #[test]
    fn the_next_run_is_told_the_turns_and_a_follow_up_what_waits() {
        let chat = Chat::default();
        assert_eq!(chat.render(), Rendered::default());
        chat.said("one", Via::Chat, "Book a table for two");
        chat.ended(
            "one",
            Ending {
                route: Some("act".into()),
                by: "browser",
                status: "need_person",
                text: "Which day?".into(),
                carried: Some(Carried {
                    summary: "Book a table".into(),
                    done_when: String::new(),
                    allow: Default::default(),
                }),
                ..Ending::default()
            },
        );
        let told = chat.render();
        assert!(
            told.browser.contains("Book a table for two"),
            "{}",
            told.browser
        );
        assert_eq!(told.waiting.as_deref(), Some("Which day?"));
        assert_eq!(told.prior.map(|prior| prior.route), Some("act".into()));
        assert_eq!(
            told.carried.map(|carried| carried.summary),
            Some("Book a table".into())
        );
    }
}
