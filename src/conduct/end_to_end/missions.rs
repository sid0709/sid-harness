//! The missions' runner on the scripted platform (docs/agent-core.md H4.1 in the app): a request begins a run in its
//! mission, what the run says becomes the mission's lines, its answer ends it, and a stop ends it at once.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use super::{DONE, Nothing, Platform, Scripted, Seen, scratch};
use crate::{
    browse::Pace,
    chat::Chat,
    conduct::{
        Job, RunHost,
        options::{DEFAULT_FACTS, Models, RunOptions},
        toolbox::Toolbox,
    },
    mission::{
        Change, How, Intent, KeptDetail, KeptFact, Line, MissionEvent, MissionHost, MissionListener, MissionSnapshot, MissionVault, RunState,
        Teller,
        runs::{self, Runs},
    },
    profile::Profile,
    task::Mode,
};

const REPLY: &str = "I can read pages for you.";

/// The scripted platform as the runner asks it: a job on the scripted models, and the library's page. With `hold`, a
/// run waits at its start until the test lets it go on.
struct Phone {
    seen: Seen,
    runs: PathBuf,
    hold: Mutex<Option<Receiver<()>>>,
    /// The paces the runs' browsers were given.
    paces: Arc<Mutex<Vec<Pace>>>,
}

impl Phone {
    fn new(name: &str) -> Self {
        Self { seen: Seen::default(), runs: scratch(name), hold: Mutex::default(), paces: Arc::default() }
    }

    fn holding(self, hold: Receiver<()>) -> Self {
        *self.hold.lock().unwrap() = Some(hold);
        self
    }
}

impl runs::Platform for Phone {
    fn job(&self, goal: &str, chat: Chat) -> Result<Job, String> {
        if let Some(hold) = self.hold.lock().unwrap().take() {
            let _ = hold.recv();
        }
        let (tools, catalog) = Toolbox::new(None, Box::new(Nothing));
        let clients = Scripted { route: "talk", reply: REPLY, step: DONE, asked: Arc::default() };
        Ok(Job {
            goal: goal.into(),
            chat,
            options: RunOptions {
                clients: Arc::new(clients),
                models: Models { driving: "driving".into(), decider: "decider".into(), ..Models::default() },
                read_only: false,
                decides: false,
                steps: false,
                mode: Mode::Dom,
                language: String::new(),
                download_folder: None,
                profile: Profile::new(DEFAULT_FACTS),
                resources: Vec::new(),
                skills: Vec::new(),
                unattended: None,
                keeping: None,
                key_values: None,
            },
            tools: Box::new(tools),
            catalog,
            runs: self.runs.clone(),
            grants: None,
            files: Vec::new(),
        })
    }

    fn host(&self, _mission: &str, pace: Pace, _teller: Teller) -> Box<dyn RunHost> {
        self.paces.lock().unwrap().push(pace);
        Box::new(Platform(self.seen.clone()))
    }
}

/// A vault that keeps nothing.
struct NoVault;

impl MissionVault for NoVault {
    fn answer_detail(&mut self, _about: &str, _question: &str, _text: &str, _private: bool) -> Result<Option<KeptDetail>, String> {
        Ok(None)
    }
    fn answer_fact(&mut self, question: &str, yes: bool) -> KeptFact {
        KeptFact { saved: String::new(), message: format!("{question} {yes}") }
    }
    fn keep_answer(&mut self, _title: &str, _text: &str) {}
}

/// What a listener was told, in the order it was told.
struct Heard(Arc<Mutex<Vec<MissionEvent>>>);

impl MissionListener for Heard {
    fn changed(&self, _mission: &str, event: &MissionEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

/// The mission once its run ended and let go.
fn ended(runs: &Runs, id: &str) -> MissionSnapshot {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let mission = runs.host().snapshot(id).cloned().expect("the mission");
        if mission.run == RunState::Idle && mission.ended.is_some() && !runs.running(id) {
            return mission;
        }
        assert!(Instant::now() < deadline, "the run did not end: {mission:#?}");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_request_begins_a_run_in_its_mission_and_its_answer_ends_it() {
    let phone = Phone::new("missions-talk");
    let folder = phone.runs.clone();
    let runs = Runs::new(MissionHost::new(None), Arc::new(phone));
    let heard = Arc::new(Mutex::new(Vec::new()));
    runs.host().listen(Box::new(Heard(heard.clone())));
    let id = runs.host().open();
    let effects = runs.send(&id, Intent::Type { text: "What can you do?".into() }, &mut NoVault).expect("the mission");
    assert_eq!(effects.begin.as_deref(), Some("What can you do?"));
    let mission = ended(&runs, &id);
    assert_eq!(mission.leg, 1);
    let ending = mission.ended.as_ref().expect("how it ended");
    assert_eq!((ending.how, ending.text.as_str()), (How::Done, REPLY));
    assert!(mission.lines.iter().any(|line| matches!(line, Line::Person { text } if text == "What can you do?")), "{:#?}", mission.lines);
    // Told in the order they happened: the run's beginning first, what it said, then its end.
    let heard = heard.lock().unwrap();
    assert_eq!(heard.iter().map(|event| event.seq).collect::<Vec<_>>(), (1..=heard.len() as u64).collect::<Vec<_>>());
    assert!(matches!(heard.first().map(|event| &event.change), Some(Change::Begun { .. })), "{heard:#?}");
    assert!(matches!(heard.last().map(|event| &event.change), Some(Change::Finished { answered: true, .. })), "{heard:#?}");
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_stop_ends_the_run_at_once_and_what_it_says_after_is_not_kept() {
    let (release, hold) = mpsc::channel();
    let phone = Phone::new("missions-stop").holding(hold);
    let folder = phone.runs.clone();
    let runs = Runs::new(MissionHost::new(None), Arc::new(phone));
    let id = runs.host().open();
    runs.send(&id, Intent::Type { text: "What can you do?".into() }, &mut NoVault).expect("the mission");
    assert!(runs.running(&id));
    let effects = runs.send(&id, Intent::Stop, &mut NoVault).expect("the mission");
    assert!(effects.stop);
    assert!(!runs.running(&id));
    let mission = runs.host().snapshot(&id).cloned().unwrap();
    assert_eq!(mission.run, RunState::Idle);
    assert_eq!(mission.ended.as_ref().map(|ending| ending.how), Some(How::Stopped));
    // The run goes on to its end on its own thread, and nothing it says is kept.
    let _ = release.send(());
    thread::sleep(Duration::from_millis(400));
    let after = runs.host().snapshot(&id).cloned().unwrap();
    assert_eq!(after.seq, mission.seq, "nothing was recorded after the stop: {:#?}", after.lines);
    let _ = std::fs::remove_dir_all(folder);
}

/// The person takes the tab of a mission's run and gives it back (docs/full-agent-harness.md §11 W4b): the mission
/// says so in every view, and the run's browser goes at a pace that the take held.
#[test]
fn the_person_takes_the_tab_of_a_run_and_gives_it_back_and_the_run_s_pace_follows() {
    let (release, hold) = mpsc::channel();
    let phone = Phone::new("missions-hand").holding(hold);
    let (folder, paces) = (phone.runs.clone(), phone.paces.clone());
    let runs = Runs::new(MissionHost::new(None), Arc::new(phone));
    let id = runs.host().open();
    runs.send(&id, Intent::Type { text: "Book a table".into() }, &mut NoVault).expect("the mission");
    let effects = runs.send(&id, Intent::TakeOver, &mut NoVault).expect("the mission");
    assert_eq!(effects.taken, Some(true));
    assert!(runs.host().snapshot(&id).unwrap().taken);
    let effects = runs.send(&id, Intent::GiveBack, &mut NoVault).expect("the mission");
    assert_eq!(effects.taken, Some(false));
    assert!(!runs.host().snapshot(&id).unwrap().taken);
    let _ = release.send(());
    ended(&runs, &id);
    let paces = paces.lock().unwrap();
    assert_eq!(paces.len(), 1);
    assert_eq!(paces[0].taken(), 1, "the run's pace counts the take");
    let _ = std::fs::remove_dir_all(folder);
}
