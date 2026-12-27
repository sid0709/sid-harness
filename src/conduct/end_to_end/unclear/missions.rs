//! The card in its mission, carried out by the missions' runner: asked, answered, changed, and opened again for a run that cannot start.

use std::time::Instant;

use super::*;
use crate::{
    browse::Pace,
    mission::{
        Again, How, Intent, Line, MissionHost, MissionSnapshot, Pick, RoundAct, RoundState, RunState, Unkept,
        runs::{self, Runs},
    },
};

/// The runs of the scripted platform, in the order they are begun; none for one that cannot begin.
struct Desk {
    runs: Mutex<VecDeque<Option<Run>>>,
    hosts: Mutex<VecDeque<(Box<dyn RunHost>, Seen)>>,
}

impl Desk {
    fn new(runs: Vec<Option<Run>>) -> Runs {
        Runs::new(MissionHost::new(None), Arc::new(Desk { runs: Mutex::new(runs.into()), hosts: Mutex::default() }))
    }
}

impl runs::Platform for Desk {
    fn job(&self, goal: &str, chat: Chat) -> Result<Job, String> {
        let run = self.runs.lock().unwrap().pop_front().expect("no more runs than the script has");
        let Run { mut job, lines, seen, .. } = run.ok_or("There is no network.")?;
        job.goal = goal.into();
        job.chat = chat;
        self.hosts.lock().unwrap().push_back((lines.host, seen));
        Ok(job)
    }

    /// The run's browser tells the mission, as a platform's does, and then the script.
    fn host(&self, _mission: &str, _pace: Pace, teller: Teller) -> Box<dyn RunHost> {
        let (host, seen) = self.hosts.lock().unwrap().pop_front().expect("the host of the job");
        let mut hears = seen.hears.lock().unwrap();
        let mut script = hears.take();
        *hears = Some(Box::new(move |told| {
            teller.tell(told.clone());
            if let Some(script) = &mut script {
                script(told);
            }
        }));
        drop(hears);
        host
    }
}

fn once(runs: &Runs, id: &str, wanted: impl Fn(&MissionSnapshot) -> bool) -> MissionSnapshot {
    let begun = Instant::now();
    loop {
        let mission = runs.host().snapshot(id).cloned().expect("the mission");
        if wanted(&mission) {
            return mission;
        }
        assert!(begun.elapsed() < Duration::from_secs(30), "it does not come to it: {mission:#?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn idle(runs: &Runs, id: &str, leg: u32) -> MissionSnapshot {
    let mission = once(runs, id, |mission| mission.leg == leg && mission.run == RunState::Idle);
    while runs.running(id) {
        std::thread::sleep(Duration::from_millis(5));
    }
    mission
}

fn picks(runs: &Runs, id: &str, label: &str) -> Option<String> {
    let round = runs.host().snapshot(id).unwrap().open_round().expect("an open card").id.clone();
    let act = RoundAct::Answer { picks: vec![Pick::label(label)] };
    runs.send(id, Intent::Round { round, act }, &mut Unkept).expect("the mission").begin
}

/// The run that asks, and what its folder is removed by.
fn asks(name: &str) -> Run {
    Run::new(name, "", "act", &[], Judge::says(UNCLEAR), Waits::Reading)
}

fn answers(name: &str, judge: Judge, waits: Waits) -> Run {
    Run::new(name, "", "act", &[SCROLLS, CLICKS], judge, waits)
}

#[test]
fn a_request_is_asked_about_and_the_answer_begins_the_run_that_does_it() {
    let (first, second) = (asks("desk-asks"), answers("desk-answers", Judge::never(), Waits::Nothing));
    let (folders, judge, read) = ([first.runs.clone(), second.runs.clone()], second.judge.clone(), second.seen.clone());
    let runs = Desk::new(vec![Some(first), Some(second)]);
    let id = runs.host().open();
    runs.send(&id, Intent::Type { text: REQUEST.into() }, &mut Unkept);
    let mission = idle(&runs, &id, 1);
    assert!(mission.open_round().is_some_and(|round| !round.waits) && read.opened.lock().unwrap().is_empty());
    assert_eq!(mission.ended.as_ref().map(|ended| ended.how), Some(How::Done));
    assert_eq!(picks(&runs, &id, "The school library").as_deref(), Some("The school library"));
    let mission = idle(&runs, &id, 2);
    assert_eq!(mission.rounds[0].state, RoundState::Answered { leg: 2 });
    let at = mission.lines.iter().position(|line| *line == Line::Person { text: "The school library".into() }).expect("the answer");
    assert_eq!(mission.lines[at + 1], Line::Step { text: "Asked which library".into() });
    assert!(mission.ended.is_some_and(|ended| ended.text.contains("9:00")));
    assert!(judge.shown().is_empty(), "it asks once");
    folders.map(std::fs::remove_dir_all).into_iter().for_each(drop);
}

#[test]
fn an_answer_is_changed_while_its_run_only_looks_and_the_new_one_says_what_it_answers() {
    // The second run is held at its second step, having only scrolled.
    let (first, second, third) = (asks("change-asks"), answers("change-first", Judge::never(), Waits::Nothing), answers("change-second", Judge::never(), Waits::Nothing));
    let folders = [first.runs.clone(), second.runs.clone(), third.runs.clone()];
    let judge = third.judge.clone();
    let hold = Arc::new(AtomicBool::new(true));
    let still = hold.clone();
    let second = second.hearing(move |told| {
        while matches!(told, Told::Progress(said) if said.contains("timetable")) && still.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let seen = second.seen.clone();
    let runs = Desk::new(vec![Some(first), Some(second), Some(third)]);
    let id = runs.host().open();
    runs.send(&id, Intent::Type { text: REQUEST.into() }, &mut Unkept);
    idle(&runs, &id, 1);
    picks(&runs, &id, "The town library");
    let mission = once(&runs, &id, |mission| mission.leg == 2 && mission.reached == Some(Reached::Started));
    let round = mission.rounds[0].clone();
    assert!(mission.can_change(&round));
    let effects = runs.send(&id, Intent::Round { round: round.id, act: RoundAct::Change }, &mut Unkept).unwrap();
    assert!(effects.stop && !runs.running(&id));
    let mission = runs.host().snapshot(&id).cloned().unwrap();
    assert_eq!(mission.open_round().map(|round| (round.again, round.picks.clone())), Some((Some(Again::Changed), vec![Pick::label("The town library")])));
    seen.stopped.store(true, Ordering::Release);
    hold.store(false, Ordering::Release);
    assert_eq!(picks(&runs, &id, "The school library").as_deref(), Some("Which library do you mean? The school library"));
    assert!(idle(&runs, &id, 3).ended.is_some_and(|ended| ended.how == How::Done));
    assert!(!seen.acted.lock().unwrap().iter().any(|done| done.starts_with("click")), "the first did nothing");
    assert!(!judge.read()[0].contains("Person said: \"The town library\""), "{}", judge.read()[0]);
    folders.map(std::fs::remove_dir_all).into_iter().for_each(drop);
}

#[test]
fn a_run_that_cannot_start_leaves_the_answer_to_be_given_again() {
    let (first, third) = (asks("lost-asks"), answers("lost-again", Judge::never(), Waits::Nothing));
    let folders = [first.runs.clone(), third.runs.clone()];
    let runs = Desk::new(vec![Some(first), None, Some(third)]);
    let id = runs.host().open();
    runs.send(&id, Intent::Type { text: REQUEST.into() }, &mut Unkept);
    idle(&runs, &id, 1);
    picks(&runs, &id, "The school library");
    let mission = idle(&runs, &id, 2);
    assert_eq!(mission.open_round().map(|round| (round.again, round.picks.clone())), Some((Some(Again::NotStarted), vec![Pick::label("The school library")])));
    assert_eq!(picks(&runs, &id, "The school library").as_deref(), Some("Which library do you mean? The school library"));
    let mission = idle(&runs, &id, 3);
    assert!(mission.open_round().is_none() && mission.ended.is_some_and(|ended| ended.how == How::Done));
    folders.map(std::fs::remove_dir_all).into_iter().for_each(drop);
}
