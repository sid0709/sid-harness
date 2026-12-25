//! A request that can be read in two ways, from the request to the run that the person's answer begins (docs/agent-asks.md §5 in the app):
//! asked before a page is opened or before the first action, or not at all, and never waited for.

mod in_form;
pub(super) mod judge;
mod missions;
mod stops;

use super::*;
use crate::{
    conduct::{
        Cards, conduct_unattended,
        options::{Limits, Unattended},
        prepare_folder,
    },
    mission::Reached,
    thread::{Item, Via},
};
use judge::{Judge, Judging, Waits};

const UNCLEAR: &str = r#"{"line":"Asked which library","questions":[{"text":"Which library do you mean?","why":"The town has two.","several":false,"options":[{"label":"The town library","detail":"On the square","recommended":true},{"label":"The school library","detail":"","recommended":false}]}]}"#;
const CLEAR: &str = r#"{"line":"","questions":[]}"#;
const WORDS: &str = "Which library do you mean? The town has two.\n- The town library: On the square\n- The school library";
const SCROLLS: &str = r#"{"status":"working","message":"I am looking further down.","actions":[{"kind":"scroll","dy":300}]}"#;
const CLICKS: &str = r#"{"status":"working","message":"I am opening the timetable.","actions":[{"kind":"click","x":5,"y":5,"label":"Timetable"}]}"#;
const REQUEST: &str = "Find the opening hours of the library";
/// The decision model finds that the questions matter.
const MATTERS: &[(&str, f64)] = &[("matters", 0.6)];

/// The scripted platform with a page in front of the person, and the card for an unclear request.
struct Window {
    seen: Seen,
    front: Option<(String, String)>,
    cards: Cards,
}

impl RunHost for Window {
    fn page_in_view(&self) -> Option<(String, String)> {
        self.front.clone()
    }
    fn browser(&self, _tabs: bool, _read_only: bool) -> Box<dyn RunBrowser> {
        Box::new(Page { seen: self.seen.clone(), url: self.front.clone().map(|(address, _)| address).unwrap_or_default() })
    }
    fn on_sites(&self, _sites: &[String], _address: &str) -> bool {
        true
    }
    fn cards(&self) -> Cards {
        self.cards
    }
}

/// A run to be played, with the card on, and what came of it.
struct Run {
    job: Job,
    lines: Lines,
    seen: Seen,
    person: Sender<RunCommand>,
    runs: PathBuf,
    judge: Judge,
}

struct Played {
    result: Result<String, String>,
    told: Vec<Told>,
    opened: Vec<String>,
    acted: Vec<String>,
    judge: Judge,
}

impl Run {
    /// `goal` on the library's page, driven by `steps` and then its answer. `waits` holds back the reading of the request or a step
    /// until the judge is through.
    fn new(name: &str, goal: &str, route: &'static str, steps: &[&str], judge: Judge, waits: Waits) -> Self {
        let mut clients = Scripted::new(route, "I know nothing of libraries.", &Arc::default());
        clients.sure = MATTERS;
        clients.before.lock().unwrap().extend(steps.iter().map(|step| (*step).to_owned()));
        Self::with(name, goal, clients, judge, waits)
    }

    fn with(name: &str, goal: &str, clients: Scripted, mut judge: Judge, waits: Waits) -> Self {
        let (mut job, mut lines, seen, person, runs) = begin(&format!("unclear-{name}"), goal, clients);
        judge.looks = seen.looks.clone();
        job.options.clients = Arc::new(Judging { inner: job.options.clients.clone(), judge: judge.clone(), waits });
        lines.host = Box::new(Window { seen: seen.clone(), front: None, cards: Cards { unclear: true, ..Cards::default() } });
        Run { job, lines, seen, person, runs, judge }
    }

    fn in_front(mut self, address: &str) -> Self {
        let front = Some((address.to_owned(), "A page".to_owned()));
        self.lines.host = Box::new(Window { seen: self.seen.clone(), front, cards: Cards { unclear: true, ..Cards::default() } });
        self
    }

    /// The run of what the person picked, in the chat that asked them.
    fn answering(mut self, chat: &Chat) -> Self {
        chat.answer_next(true);
        self.job.chat = chat.clone();
        self
    }

    fn hearing(self, hears: impl FnMut(&Told) + Send + 'static) -> Self {
        *self.seen.hears.lock().unwrap() = Some(Box::new(hears));
        self
    }

    fn play(self) -> Played {
        let Run { job, lines, seen, person, runs, judge } = self;
        let result = match job.options.unattended {
            Some(_) => prepare_folder(&job.runs, &job.goal).and_then(|folder| conduct_unattended(job, folder, &lines)),
            None => conduct(job, &lines),
        };
        *seen.hears.lock().unwrap() = None;
        judge.let_go();
        drop(person);
        let _ = std::fs::remove_dir_all(runs);
        let taken = |list: &Mutex<Vec<String>>| list.lock().unwrap().clone();
        Played { result, told: seen.told.lock().unwrap().clone(), opened: taken(&seen.opened), acted: taken(&seen.acted), judge }
    }
}

impl Played {
    fn asked(&self) -> Option<&Told> {
        self.told.iter().find(|told| matches!(told, Told::Unclear { .. }))
    }

    /// How often it pressed something: the harness waits by itself on a page that did not change.
    fn clicks(&self) -> usize {
        self.acted.iter().filter(|done| done.starts_with("click")).count()
    }

    fn reached(&self) -> Vec<Reached> {
        self.told.iter().filter_map(|told| if let Told::Reached(reached) = told { Some(*reached) } else { None }).collect()
    }
}

/// How the last run of `chat` ended: its status, its words, its page and why it stopped.
fn last(chat: &Chat) -> (String, String, String, Option<Value>) {
    match chat.snapshot().pop().expect("a line").item {
        Item::Agent { status, text, page, stop, .. } => (status, text, page.url, stop),
        other => panic!("the run did not end: {other:?}"),
    }
}

/// A chat in which the person was asked which library, before a page was opened.
fn a_chat_that_asked(name: &str, front: &str) -> Chat {
    let run = Run::new(name, REQUEST, "act", &[], Judge::says(UNCLEAR), Waits::Reading).in_front(front);
    let chat = run.job.chat.clone();
    assert!(run.play().asked().is_some());
    chat
}

#[test]
fn an_unclear_request_is_asked_about_before_a_page_is_opened_for_it() {
    let run = Run::new("first", REQUEST, "act", &[], Judge::says(UNCLEAR), Waits::Reading).in_front("https://town.example/news?day=1");
    let chat = run.job.chat.clone();
    let played = run.play();
    assert_eq!(played.result.as_deref(), Ok(WORDS));
    assert!(played.opened.is_empty() && played.acted.is_empty() && played.reached().is_empty(), "nothing was done");
    let Some(Told::Unclear { unclear, waits: false }) = played.asked() else { panic!("{:#?}", played.told) };
    assert_eq!((unclear.line.as_str(), unclear.questions.len()), ("Asked which library", 1));
    // The chat keeps the turn as one that ended needing the person, with the page that was in front and the task it had understood.
    let (status, text, page, stop) = last(&chat);
    assert_eq!((status.as_str(), text.as_str(), page.as_str()), ("need_person", WORDS, "https://town.example/news?day=1"));
    assert_eq!(stop, Some(serde_json::json!({"reason": "unclear"})));
    let told = chat.render();
    assert!(told.waiting.is_some_and(|asked| asked.contains("Which library do you mean?") && asked.contains("The school library")));
    assert_eq!(told.carried.map(|carried| carried.summary).as_deref(), Some("Find the town library's opening hours"));
    // What the judge was shown is what the sheet's call is, with the page the person asked from.
    let shown = played.judge.shown();
    assert_eq!(shown.len(), 1);
    assert!(shown[0].contains(REQUEST) && shown[0].contains("town.example/news") && !shown[0].contains("day=1"), "{}", shown[0]);
}

#[test]
fn the_questions_may_come_when_the_page_is_open_but_not_after_the_first_action() {
    // Known once the page was looked at: nothing planned goes out, and the page stays as it is.
    for (name, steps, done) in [("before-act", &[CLICKS][..], 0), ("after-look", &[SCROLLS, CLICKS][..], 1)] {
        let run = Run::new(name, REQUEST, "act", steps, Judge::says(UNCLEAR).after_looks(done + 1), Waits::Step(done));
        let chat = run.job.chat.clone();
        let played = run.play();
        assert_eq!(played.result.as_deref(), Ok(WORDS), "{name}");
        assert_eq!((played.opened.len(), played.acted.len()), (1, done), "{name}: {:?}", played.acted);
        assert!(played.clicks() == 0 && !played.reached().contains(&Reached::Acted));
        assert_eq!(last(&chat).2, "https://library.example/hours", "the page the run was on");
        assert_eq!(chat.render().waiting.is_some(), true);
    }
    // Known after a click: the run has begun with one of the readings.
    let played = Run::new("after-act", REQUEST, "act", &[CLICKS], Judge::says(UNCLEAR).after_looks(2), Waits::Step(1)).play();
    assert!(played.result.as_ref().is_ok_and(|answer| answer.contains("9:00")), "{:?}", played.result);
    assert_eq!(played.judge.shown().len(), 1, "it was judged, too late");
    assert!(played.asked().is_none() && played.clicks() == 1);
}

#[test]
fn nobody_waits_for_a_judge_that_is_late_or_fails_and_a_clear_request_goes_on() {
    let judges = [("never", Judge::never()), ("fails", Judge::fails()), ("nonsense", Judge::says("no idea")), ("clear", Judge::says(CLEAR))];
    for (name, judge) in judges {
        let waits = if name == "never" { Waits::Nothing } else { Waits::Reading };
        let played = Run::new(name, REQUEST, "act", &[CLICKS], judge, waits).play();
        assert!(played.result.as_ref().is_ok_and(|answer| answer.contains("9:00")), "{name}: {:?}", played.result);
        assert!(played.asked().is_none(), "{name}");
        assert_eq!(played.clicks(), 1, "{name}");
        assert_eq!(played.judge.shown().len(), 1, "{name}");
        assert_eq!(played.reached(), [Reached::Started, Reached::Acted], "{name}");
    }
}

#[test]
fn the_decision_model_has_to_agree() {
    let mut clients = Scripted::new("act", "{}", &Arc::default());
    clients.sure = &[("matters", 0.59)];
    let played = Run::with("unsure", REQUEST, clients, Judge::says(UNCLEAR), Waits::Reading).play();
    assert!(played.result.unwrap().contains("9:00") && !played.told.iter().any(|told| matches!(told, Told::Unclear { .. })));
}

#[test]
fn no_small_call_goes_out_where_nobody_is_asked() {
    let run = |name: &str| Run::new(name, REQUEST, "act", &[], Judge::says(UNCLEAR), Waits::Nothing);
    let mut off = run("off");
    off.lines.host = Box::new(Window { seen: off.seen.clone(), front: None, cards: Cards::default() });
    let mut auto = run("auto");
    auto.job.options.decides = true;
    let mut scheduled = run("scheduled");
    scheduled.job.options.unattended = Some(Unattended { sites: vec!["library.example".into()], limits: Limits::default(), start_page: None });
    for (name, run) in [("off", off), ("auto", auto), ("scheduled", scheduled)] {
        let played = run.play();
        assert!(played.result.is_ok(), "{name}: {:?}", played.result);
        assert!(played.judge.shown().is_empty() && played.asked().is_none() && played.reached().is_empty(), "{name}");
    }
    // Read only and step by step are asked, as asking first is.
    let (mut reads, mut steps) = (run("reads"), run("steps"));
    reads.job.options.read_only = true;
    steps.job.options.steps = true;
    assert!([reads, steps].into_iter().all(|run| run.play().judge.shown().len() == 1));
}

#[test]
fn what_is_answered_in_words_or_drawn_is_not_asked_about() {
    for route in ["talk", "image"] {
        let run = Run::new(route, "What is a library?", route, &[], Judge::says(UNCLEAR), Waits::Nothing);
        let chat = run.job.chat.clone();
        let played = run.play();
        assert!(played.result.is_ok() && played.asked().is_none(), "{route}: {:?}", played.result);
        assert_eq!(last(&chat).0, "done", "{route}");
    }
}

#[test]
fn work_on_files_is_asked_about_before_its_first_call_of_a_tool() {
    let call = serde_json::json!({"id": "files", "argumentsJson": r#"{"do":"write","file":"hours.md","text":"9:00","note":""}"#});
    let writes = serde_json::json!({"status": "working", "message": "Writing it down.", "actions": [], "tool": null, "tools": [call]}).to_string();
    let run = Run::new("files", "Write the hours down", "work", &[&writes], Judge::says(UNCLEAR).after_looks(1), Waits::Step(0));
    let chat = run.job.chat.clone();
    let files = run.runs.with_extension("files");
    chat.keep_files_in(&files);
    let played = run.play();
    assert_eq!(played.result.as_deref(), Ok(WORDS));
    assert!(chat.workspace().unwrap().files().is_empty(), "nothing was written");
    assert_eq!(chat.render().prior.map(|prior| (prior.route, prior.by)), Some(("work".into(), "work".into())));
    let _ = std::fs::remove_dir_all(files);
}

#[test]
fn a_person_who_said_more_meanwhile_is_not_asked() {
    // Said while the step is planned, and while the run opens the page.
    let run = Run::new("said", REQUEST, "act", &[SCROLLS, CLICKS], Judge::says(UNCLEAR).after_looks(1), Waits::Step(0));
    run.person.send(RunCommand::Message { text: "The town library, I mean".into() }).unwrap();
    let chat = run.job.chat.clone();
    let played = run.play();
    assert!(played.result.is_ok_and(|answer| answer.contains("9:00")) && !played.told.iter().any(|told| matches!(told, Told::Unclear { .. })));
    assert!(chat.snapshot().iter().any(|line| matches!(&line.item, Item::User { via: Via::Say, text, .. } if text == "The town library, I mean")));
}

#[test]
fn a_stop_before_the_card_drops_the_questions() {
    let run = Run::new("stop", REQUEST, "act", &[], Judge::says(UNCLEAR).stopping(), Waits::Reading);
    *run.judge.stops.lock().unwrap() = Some(run.seen.stopped.clone());
    let chat = run.job.chat.clone();
    let played = run.play();
    assert_eq!(played.result, Err("Stopped.".into()));
    assert!(played.asked().is_none() && played.opened.is_empty());
    assert!(chat.render().waiting.is_none());
}

#[test]
fn the_run_of_an_answer_is_told_what_it_answers_and_nobody_is_asked_again() {
    let chat = a_chat_that_asked("answered-first", "https://town.example/news");
    // Its few words alone look like talk.
    let run = Run::new("answered", "The school library", "talk", &[CLICKS], Judge::says(UNCLEAR), Waits::Nothing).answering(&chat);
    let played = run.play();
    assert!(played.result.as_ref().is_ok_and(|answer| answer.contains("9:00")), "{:?}", played.result);
    assert!(played.judge.shown().is_empty() && played.asked().is_none(), "it asks once");
    assert_eq!(played.reached(), [Reached::Started, Reached::Acted]);
    let read = played.judge.read();
    assert!(read[0].contains(REQUEST) && read[0].contains("waiting for the person's answer to: \"Which library do you mean?"), "{}", read[0]);
    assert_eq!(played.opened, ["https://library.example/hours"]);
}

#[test]
fn an_answer_allows_nothing_that_the_request_did_not() {
    const PAYS: &str = r#"{"start_url":"https://library.example/hours","done_when":"the fee is paid","approach":[],"watch_out":[],"allow":{"pay":"auto"},"relentless":false,"show_screen":false,"summary":"Pay the fee"}"#;
    let chat = a_chat_that_asked("leave-first", "https://town.example/news");
    let leave = |name: &str, picked: bool, decides: bool| {
        let mut clients = Scripted::new("act", "{}", &Arc::default());
        clients.sheet = PAYS;
        clients.before.lock().unwrap().extend([stops::WHICH.to_owned(), stops::WHICH.to_owned()]);
        let mut run = Run::with(name, "Pay with the card you have", clients, Judge::says(CLEAR), Waits::Nothing);
        run.job.options.decides = decides;
        let chat = Chat::restored(chat.snapshot());
        if picked {
            run = run.answering(&chat);
        } else {
            run.job.chat = chat.clone();
        }
        // Stopped where it waits for the person, it leaves what it was allowed to the next.
        let (stopped, mut person) = (run.seen.stopped.clone(), Some(std::mem::replace(&mut run.person, std::sync::mpsc::channel().0)));
        let run = run.hearing(move |told| {
            if matches!(told, Told::Paused(_)) {
                stopped.store(true, Ordering::Release);
                drop(person.take());
            }
        });
        assert!(run.play().result.is_err(), "{name}");
        chat.render().carried.and_then(|carried| carried.allow.get("pay").cloned())
    };
    assert_eq!(leave("leave-picked", true, false).as_deref(), Some("ask"));
    assert_eq!(leave("leave-typed", false, false).as_deref(), Some("auto"), "typed as a request of its own, as ever");
    assert_eq!(leave("leave-auto", true, true).as_deref(), Some("auto"), "they handed the decisions over");
}

#[test]
fn a_changed_answer_is_told_without_the_one_before_it() {
    let chat = a_chat_that_asked("changed-first", "https://town.example/news");
    // The first answer's run was stopped before it did anything.
    let run = Run::new("changed-stopped", "The town library", "act", &[], Judge::never(), Waits::Nothing).answering(&chat);
    run.seen.stopped.store(true, Ordering::Release);
    assert!(run.play().result.is_err());
    chat.said("lost", Via::Chat, "The town library");
    let run = Run::new("changed", "Which library do you mean? The school library", "act", &[], Judge::never(), Waits::Nothing).answering(&chat);
    let read = run.play().judge.read();
    assert!(read[0].contains("Which library do you mean? The school library") && read[0].contains(REQUEST));
    assert!(!read[0].contains("Person said: \"The town library\""), "{}", read[0]);
}

#[test]
fn words_typed_after_a_card_are_asked_about_only_when_they_are_something_new() {
    let chat = a_chat_that_asked("typed-first", "https://town.example/news");
    let typed = |name: &str, follows: bool| {
        let mut clients = Scripted::new("act", "{}", &Arc::default());
        clients.follows = follows;
        clients.sure = MATTERS;
        let mut run = Run::with(name, "The one on the square", clients, Judge::says(CLEAR), Waits::Nothing);
        run.job.chat = Chat::restored(chat.snapshot());
        run.play().judge.shown().len()
    };
    assert_eq!((typed("typed-answer", true), typed("typed-new", false)), (0, 1));
}

#[test]
fn an_answer_about_the_page_that_was_in_front_goes_back_to_it() {
    const STAYS: &str = r#"{"start_url":"https://town.example/news","done_when":"the opening hours are read","approach":[],"watch_out":[],"allow":{},"relentless":false,"show_screen":false,"summary":"Read the page"}"#;
    let asked_on = "https://town.example/news?day=1#top";
    let chat = a_chat_that_asked("page-first", asked_on);
    let opened = |name: &str, front: &str| {
        let mut clients = Scripted::new("act", "{}", &Arc::default());
        clients.sheet = STAYS;
        let run = Run::with(name, "The town library", clients, Judge::never(), Waits::Nothing).in_front(front).answering(&Chat::restored(chat.snapshot()));
        let played = run.play();
        assert!(played.judge.read()[0].contains("town.example/news"), "its sheet is told that page");
        played.opened
    };
    assert_eq!(opened("page-other", "https://other.example/"), [asked_on]);
    assert!(opened("page-same", "https://town.example/news?day=1").is_empty(), "it is there already, and is not opened again");
}
