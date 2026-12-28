//! What every model of a run is sent, held to the words of a recording (docs/agent-asks.md §11.1 in the app). Runs of
//! each kind the app has are played to their end on the scripted platform, and all they sent is compared with what the
//! same runs sent before. How well the agent works hangs on these words, so none of them changes unseen: what is put to
//! the person, what is remembered of them and how their private details are typed are built around the runs, and leave
//! every request here as it was.
//!
//! After a change that is meant: `SID_WRITE_PROMPTS=1 cargo test --lib frozen`, and read in `frozen/recorded.txt` what
//! it changed.

mod in_form;
pub(super) mod kept;
mod office;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc::Sender},
    thread,
    time::{Duration, Instant},
};

use serde_json::json;

use super::{
    Scripted, Seen, begin, conduct, scratch,
    unclear::judge::{Judge, Judging, Waits},
};
use crate::{
    chat::Chat,
    conduct::{
        Cards, Job, Lines, conduct_unattended,
        options::{Limits, Unattended},
        prepare_folder,
    },
    memories::{
        self,
        suggested::{Run, weigh},
        writer::{Said, remember},
    },
    mission::{RunCommand, Told},
    skill,
    task::Mode,
    testing::{Replying, Sure},
};
use kept::{Book, Kept, Keeping};
use office::Office;

/// The recording. It is read as the test runs, so that writing it anew builds nothing.
const RECORDED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/conduct/end_to_end/frozen/recorded.txt");

/// The request on the office's page as it is read: whoever asked for it said that it is to be sent.
const RENEWAL: &str = r#"{"start_url":"https://permits.example/renew","done_when":"the page confirms that the renewal was sent","requirements":["the parking permit is renewed"],"approach":["Fill in the form, then send it."],"watch_out":["A field left empty."],"allow":{"send":"auto"},"relentless":false,"show_screen":false,"summary":"Renew the parking permit"}"#;
/// The same request where nobody said so.
const RENEWAL_NOT_SENT: &str = r#"{"start_url":"https://permits.example/renew","done_when":"the page confirms that the renewal was sent","requirements":["the parking permit is renewed"],"approach":["Fill in the form, then send it."],"watch_out":["A field left empty."],"allow":{},"relentless":false,"show_screen":false,"summary":"Renew the parking permit"}"#;

const ASKS_NUMBER: &str = r#"{"status":"need_person","message":"The form needs a licence number.","question":{"text":"What is your licence number?","about":"Licence number","options":null,"private":false},"stop":{"reason":"missing_detail","problem":"The form needs a licence number.","action":"Give it in the chat."},"actions":[]}"#;
const ASKS_IN_PRIVATE: &str = r#"{"status":"need_person","message":"The form needs a licence number.","question":{"text":"What is your licence number?","about":"Licence number","options":null,"private":true},"stop":{"reason":"missing_detail","problem":"The form needs a licence number.","action":"Give it in the chat."},"actions":[]}"#;
const ASKS_FOR_A_SIGN_IN: &str = r#"{"status":"need_person","message":"The office wants you to sign in.","stop":{"reason":"credentials","problem":"The page asks for a sign-in.","action":"Sign in on the page."},"actions":[]}"#;
const ASKS_FOR_A_HAND: &str = r#"{"status":"need_person","message":"The page asks a question only a person may answer.","stop":{"reason":"captcha","problem":"The page asks a question only a person may answer.","action":"Answer it on the page."},"actions":[]}"#;
const ASKS_WHICH: &str = r#"{"status":"need_person","message":"There are two permits.","stop":{"reason":"decision","problem":"The office lists a permit for zone A and one for zone B.","action":"Say which one to renew."},"actions":[]}"#;
const FILLS: &str = r#"{"status":"working","message":"Filling in the form.","actions":[{"kind":"fill","entries":[{"target":2,"value":"Robin Reed"},{"target":3,"value":"KT 40-118"}],"check":null}]}"#;
const FILLS_BY_KEY: &str = r#"{"status":"working","message":"Filling in the form.","actions":[{"kind":"fill","entries":[{"target":2,"value":"Robin Reed"},{"target":3,"vault":"licence_number"}],"check":null}]}"#;
const SENDS: &str = r#"{"status":"working","message":"Sending it.","actions":[{"kind":"click","target":4,"label":"Send the renewal","commit":"send","check":"the page confirms the renewal"}]}"#;
const SENT: &str = r#"{"status":"done","message":"The renewal is sent.","answer":"Your permit is renewed. The reference is 4-118.","source":[{"node":1,"text":"Your renewal was sent. Reference 4-118."}],"actions":[]}"#;

/// What the small call says of a request that can be read in one way, and of one that can be read in two.
const CLEAR: &str = r#"{"line":"","questions":[]}"#;
const UNCLEAR: &str = r#"{"line":"Asked which permit","questions":[{"text":"Which permit do you mean?","why":"The office lists two.","several":false,"options":[{"label":"The one for zone A","detail":"It ends this month","recommended":true},{"label":"The one for zone B","detail":"","recommended":false}]}]}"#;

/// How long a scene may take. One that is not over by then waits for a word that its person never says.
const LONGEST: Duration = Duration::from_secs(60);

/// What the decision model finds met at the end of a run on the office's page.
const RENEWED: &[(&str, f64)] = &[("r1", 0.97), ("s0", 0.97), ("s1", 0.97), ("supported", 0.97), ("matches", 0.97), ("matters", 0.97)];

/// A run on the scripted platform, with all that its models are sent kept.
struct Scene {
    job: Job,
    lines: Lines,
    seen: Seen,
    person: Sender<RunCommand>,
    runs: PathBuf,
}

impl Scene {
    fn new(name: &str, goal: &str, clients: Scripted, kept: &Kept) -> Self {
        let (mut job, lines, seen, person, runs) = begin(&format!("frozen-{name}"), goal, clients);
        job.options.clients = Arc::new(Keeping { inner: job.options.clients.clone(), kept: kept.clone() });
        Scene { job, lines, seen, person, runs }
    }

    /// A request about the permit, on the office's page: the page is driven by `replies`, then the run is done.
    fn at_the_office(name: &str, sheet: &'static str, replies: &[&str], kept: &Kept) -> Self {
        Self::office("Renew my parking permit", name, sheet, replies, false, kept)
    }

    /// The same, for words that point back to what was said before when `follows`.
    fn office(goal: &str, name: &str, sheet: &'static str, replies: &[&str], follows: bool, kept: &Kept) -> Self {
        let mut clients = Scripted::new("act", "{}", &Arc::default());
        clients.follows = follows;
        clients.sheet = sheet;
        clients.step = SENT;
        clients.sure = RENEWED;
        clients.before.lock().unwrap().extend(replies.iter().map(|reply| (*reply).to_owned()));
        let mut scene = Scene::new(name, goal, clients, kept);
        scene.lines.host = Box::new(Office { seen: scene.seen.clone(), asks: 0, cards: kept.cards() });
        scene
    }

    /// The same run where an unclear request is asked about, with what the small call says of this one. The request is read once that
    /// is known, so that every recording has it.
    fn judged(mut self, says: &'static str, kept: &Kept) -> Self {
        let judging = Judging { inner: self.job.options.clients.clone(), judge: Judge::says(says), waits: Waits::Reading };
        self.job.options.clients = Arc::new(Keeping { inner: Arc::new(judging), kept: kept.clone() });
        self.lines.host = Box::new(Office { seen: self.seen.clone(), asks: 0, cards: Cards { unclear: true, ..Cards::default() } });
        self
    }

    /// Has the person answer what the run tells them.
    fn with_person(self, answers: impl Fn(&Told) -> Option<RunCommand> + Send + 'static) -> Self {
        let person = self.person.clone();
        *self.seen.hears.lock().unwrap() = Some(Box::new(move |told| {
            if let Some(answer) = answers(told) {
                person.send(answer).expect("the run hears the person");
            }
        }));
        self
    }

    /// Plays the run to its end, which has its request done, and gives back its chat.
    fn play(self) -> Chat {
        let (chat, told) = (self.job.chat.clone(), self.seen.told.clone());
        let answer = self.ends();
        assert!(answer.is_ok(), "{answer:?}\n{:#?}", told.lock().unwrap());
        chat
    }

    /// Plays the run to its end, whatever that is.
    fn ends(self) -> Result<String, String> {
        let Scene { job, lines, seen, person, runs } = self;
        let running = thread::spawn(move || match job.options.unattended {
            Some(_) => {
                let folder = prepare_folder(&job.runs, &job.goal)?;
                conduct_unattended(job, folder, &lines)
            }
            None => conduct(job, &lines),
        });
        let begun = Instant::now();
        while !running.is_finished() {
            assert!(begun.elapsed() < LONGEST, "the run does not end: {:#?}", seen.told.lock().unwrap());
            thread::sleep(Duration::from_millis(5));
        }
        let answer = running.join().expect("a run without a fault");
        // The person is there until the end, and what they do holds a line to the run.
        *seen.hears.lock().unwrap() = None;
        drop(person);
        let _ = std::fs::remove_dir_all(runs);
        answer
    }
}

/// A question of the run is answered in the chat's card.
fn answers(told: &Told) -> Option<RunCommand> {
    let Told::Question(question) = told else { return None };
    Some(RunCommand::Answer { id: question.id.clone(), text: "KT 40-118".into(), allow: None })
}

fn a_talk(kept: &Kept) {
    Scene::new("talk", "What can you do?", Scripted::new("talk", "I can open pages, read them and fill in forms.", &Arc::default()), kept).play();
}

fn a_page_read(kept: &Kept) {
    Scene::new("page", "Find the opening hours of the town library", Scripted::new("act", "{}", &Arc::default()), kept).play();
}

fn a_page_seen(kept: &Kept) {
    let mut scene = Scene::new("seen", "Find the opening hours of the town library", Scripted::new("act", "{}", &Arc::default()), kept);
    scene.job.options.mode = Mode::Image;
    scene.play();
}

fn a_detail_asked_for(kept: &Kept) {
    Scene::at_the_office("detail", RENEWAL, &[ASKS_NUMBER, FILLS, SENDS], kept).with_person(answers).play();
}

fn a_private_detail_asked_for(kept: &Kept) {
    let private = |told: &Told| {
        let Told::Question(question) = told else { return None };
        assert!(question.private, "{question:?}");
        Some(RunCommand::Private { id: question.id.clone(), key: "licence_number".into(), label: "Licence number".into(), value: "KT 40-118".into() })
    };
    Scene::at_the_office("private", RENEWAL, &[ASKS_IN_PRIVATE, FILLS_BY_KEY, SENDS], kept).with_person(private).play();
}

fn a_sign_in_left_to_the_person(kept: &Kept) {
    let done = |told: &Told| matches!(told, Told::Paused(_)).then_some(RunCommand::Continue);
    Scene::at_the_office("hand", RENEWAL, &[ASKS_FOR_A_SIGN_IN, FILLS, SENDS], kept).with_person(done).play();
}

fn a_human_check_passed_in_auto(kept: &Kept) {
    let mut scene = Scene::at_the_office("check", RENEWAL, &[ASKS_FOR_A_HAND, FILLS, SENDS], kept);
    scene.job.options.decides = true;
    scene.job.options.skills = vec![skill::built_in(skill::CAPTCHA).expect("a skill of the crate")];
    scene.lines.host = Box::new(Office { seen: scene.seen.clone(), asks: 4, cards: kept.cards() });
    scene.play();
}

fn a_question_that_auto_does_not_ask(kept: &Kept) {
    let mut scene = Scene::at_the_office("auto", RENEWAL, &[ASKS_NUMBER, FILLS, SENDS], kept);
    scene.job.options.decides = true;
    scene.play();
}

fn a_permission_given(kept: &Kept) {
    let allows = |told: &Told| {
        let Told::Question(question) = told else { return None };
        assert!(question.allows.is_some(), "{question:?}");
        Some(RunCommand::Answer { id: question.id.clone(), text: "Yes".into(), allow: Some(true) })
    };
    Scene::at_the_office("permission", RENEWAL_NOT_SENT, &[FILLS, SENDS, SENDS], kept).with_person(allows).play();
}

fn a_step_the_person_follows(kept: &Kept) {
    let allows = |told: &Told| {
        let Told::Question(question) = told else { return None };
        Some(RunCommand::Answer { id: question.id.clone(), text: "Yes".into(), allow: Some(true) })
    };
    let mut scene = Scene::at_the_office("steps", RENEWAL_NOT_SENT, &[FILLS, SENDS, SENDS], kept);
    scene.job.options.steps = true;
    scene.with_person(allows).play();
}

fn a_task_on_its_schedule(kept: &Kept) {
    let mut scene = Scene::at_the_office("scheduled", RENEWAL, &[ASKS_NUMBER, FILLS, SENDS], kept);
    scene.job.options.unattended = Some(Unattended { sites: vec!["permits.example".into()], limits: Limits::default(), start_page: None });
    scene.play();
}

fn a_choice_left_to_the_person_and_made(kept: &Kept) {
    let chooses = |told: &Told| matches!(told, Told::Paused(_)).then(|| RunCommand::Message { text: "The one for zone B".into() });
    Scene::at_the_office("which", RENEWAL, &[ASKS_WHICH, ASKS_WHICH, FILLS, SENDS], kept).with_person(chooses).play();
}

fn a_request_that_follows_another(kept: &Kept) {
    let chat = Scene::at_the_office("before", RENEWAL, &[FILLS, SENDS], &Kept::default()).play();
    let mut next = Scene::office("Now the one for zone B", "after", RENEWAL, &[FILLS, SENDS], true, kept);
    next.job.chat = chat;
    next.play();
}

fn words_said_while_the_run_works(kept: &Kept) {
    let adds = |told: &Told| matches!(told, Told::Progress(said) if said == "Filling in the form.").then(|| RunCommand::Message { text: "Leave my phone number out".into() });
    Scene::at_the_office("words", RENEWAL, &[FILLS, FILLS, SENDS], kept).with_person(adds).play();
}

fn work_on_files(kept: &Kept) {
    let mut clients = Scripted::new("work", "{}", &Arc::default());
    clients.after_sheet = Some(Arc::default());
    let call = json!({"id": "files", "argumentsJson": json!({"do": "write", "file": "names.md", "text": "- Ada\n- Bob\n", "note": "The guests"}).to_string()});
    clients.before.lock().unwrap().push_back(json!({"status": "working", "message": "Writing the list.", "actions": [], "tool": null, "tools": [call]}).to_string());
    let scene = Scene::new("files", "Make a list of the guests Ada and Bob", clients, kept);
    let files = scene.runs.with_extension("files");
    scene.job.chat.keep_files_in(&files);
    scene.play();
    let _ = std::fs::remove_dir_all(files);
}

fn what_the_person_said_remembered(kept: &Kept) {
    let folder = scratch("frozen-memories");
    std::fs::create_dir_all(&folder).unwrap();
    let writer = kept.model("the memory writer", Replying::new(r#"{"changes":[{"op":"add","kind":"fact","text":"Their name is Robin Reed."}]}"#).0);
    let said = [
        Said { person: true, text: "I am Robin Reed. Renew my parking permit".into() },
        Said { person: false, text: "Your permit is renewed.".into() },
    ];
    // Once with nothing remembered yet, and once with what the first left, under a name that is the same at every run.
    remember(&folder, &writer, &said, "2026-03-02", 0).expect("the writer answers");
    memories::change(&folder, |kept| kept.memories[0].id = "m-1".into()).unwrap();
    remember(&folder, &writer, &said, "2026-03-03", 0).expect("the writer answers");
    let _ = std::fs::remove_dir_all(folder);
}

/// The same writer where the person is asked first, and the decision model that says whether they asked for it.
fn what_the_person_said_suggested(kept: &Kept) {
    let folder = scratch("frozen-suggested");
    std::fs::create_dir_all(&folder).unwrap();
    memories::change(&folder, |kept| kept.memories.push(memories::Memory { id: "m-1".into(), text: "Parks in zone A.".into(), ..Default::default() })).unwrap();
    let finds = r#"{"changes":[{"op":"add","kind":"fact","text":"Their name is Robin Reed."},{"op":"update","id":"m-1","text":"Parks in zone B."}]}"#;
    let writer = kept.model("the memory writer", Replying::new(finds).0);
    let decider = kept.decider("the decision model", Sure::of(&[("asked1", 0.1), ("asked2", 0.95)]));
    let said = [Said { person: true, text: "I am Robin Reed. Renew my parking permit, and remember that I park in zone B now".into() }];
    let run = Run { said: &said, chat: "m-1", today: "2026-03-02", now_ms: 0 };
    let weighed = weigh(&folder, writer.as_ref(), decider.as_ref(), &run).expect("the writer answers");
    assert_eq!((weighed.done.len(), weighed.suggested.len()), (1, 1));
    let _ = std::fs::remove_dir_all(folder);
}

fn a_clear_request_where_an_unclear_one_is_asked_about(kept: &Kept) {
    // What the run itself is sent is kept once, by the clients around the judge.
    Scene::at_the_office("clear", RENEWAL, &[FILLS, SENDS], &Kept::default()).judged(CLEAR, kept).play();
}

fn an_unclear_request_and_the_run_its_answer_begins(kept: &Kept) {
    let asks = Scene::at_the_office("unclear", RENEWAL, &[], &Kept::default()).judged(UNCLEAR, kept);
    let seen = asks.seen.clone();
    let chat = asks.play();
    assert!(seen.told.lock().unwrap().iter().any(|told| matches!(told, Told::Unclear { .. })));
    // In the chat that asked, and asked about no more.
    let mut answered = Scene::office("The one for zone B", "answered", RENEWAL, &[FILLS, SENDS], false, kept);
    answered.lines.host = Box::new(Office { seen: answered.seen.clone(), asks: 0, cards: Cards { unclear: true, ..Cards::default() } });
    chat.answer_next(true);
    answered.job.chat = chat;
    answered.play();
}

type Play = fn(&Kept);

const SCENES: &[(&str, Play)] = &[
    ("a talk", a_talk),
    ("a page read", a_page_read),
    ("a page seen", a_page_seen),
    ("a detail asked for", a_detail_asked_for),
    ("a private detail asked for", a_private_detail_asked_for),
    ("a sign-in left to the person", a_sign_in_left_to_the_person),
    ("a human check passed in Auto", a_human_check_passed_in_auto),
    ("a question that Auto does not ask", a_question_that_auto_does_not_ask),
    ("a permission given", a_permission_given),
    ("a step the person follows", a_step_the_person_follows),
    ("a task on its schedule", a_task_on_its_schedule),
    ("a choice left to the person, and made", a_choice_left_to_the_person_and_made),
    ("a request that follows another", a_request_that_follows_another),
    ("words said while the run works", words_said_while_the_run_works),
    ("work on files", work_on_files),
    ("what the person said, remembered", what_the_person_said_remembered),
    ("what the person said, suggested", what_the_person_said_suggested),
    ("a clear request, where an unclear one is asked about", a_clear_request_where_an_unclear_one_is_asked_about),
    ("an unclear request, and the run its answer begins", an_unclear_request_and_the_run_its_answer_begins),
    ("a sign-in by hand in Auto, beside the form", in_form::a_sign_in_by_hand_in_auto),
    ("a sign-in in the form", in_form::a_sign_in_in_the_form),
    ("a private detail in the form", in_form::a_private_detail_in_the_form),
];

#[test]
fn a_clear_request_has_the_small_call_sent_and_nothing_else_changed() {
    let (off, on) = (Kept::default(), Kept::default());
    Scene::at_the_office("off", RENEWAL, &[FILLS, SENDS], &off).play();
    a_clear_request_where_an_unclear_one_is_asked_about(&on);
    assert_eq!((on.leave_out("the reader for unclear"), off.leave_out("the reader for unclear")), (1, 0));
    let written = |kept: &Kept| {
        let mut book = Book::new();
        book.scene("a run", kept);
        book.text().to_owned()
    };
    assert_eq!(written(&on), written(&off));
}

#[test]
fn every_model_is_sent_the_words_it_was_sent_before() {
    let mut book = Book::new();
    for (name, play) in SCENES {
        let kept = Kept::default();
        play(&kept);
        book.scene(name, &kept);
    }
    book.texts(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    if std::env::var_os("SID_WRITE_PROMPTS").is_some() {
        std::fs::write(RECORDED, book.text()).unwrap();
        return;
    }
    let recorded = std::fs::read_to_string(RECORDED).expect("the recording").replace("\r\n", "\n");
    if book.text() != recorded {
        panic!("{}", first_change(&recorded, book.text()));
    }
}

/// Where two recordings part, with the lines around it.
fn first_change(before: &str, now: &str) -> String {
    let (before, now): (Vec<&str>, Vec<&str>) = (before.lines().collect(), now.lines().collect());
    let at = before.iter().zip(&now).take_while(|(before, now)| before == now).count();
    let scene = now[..at.min(now.len())].iter().rev().find(|line| line.starts_with("=== ")).unwrap_or(&"at the beginning");
    let around = |lines: &[&str]| lines[at.saturating_sub(2).min(lines.len())..(at + 4).min(lines.len())].join("\n");
    format!("what a model is sent has changed, line {} of the recording ({scene}).\n\nIt was:\n{}\n\nIt is:\n{}\n\nIf that is meant: SID_WRITE_PROMPTS=1 cargo test --lib frozen", at + 1, around(&before), around(&now))
}
