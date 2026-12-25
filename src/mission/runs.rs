//! The runs of a platform's missions, carried out in the harness (docs/agent-core.md H4.1 in the app). What the
//! person's intent comes to is carried out here: its changes recorded, the run going on told, a run begun or stopped.
//! Each run goes on a thread of its own over the platform's ports (`Platform`), and what it says is recorded as the
//! changes of its mission, which the host tells its listeners. The phones use it through mobile-bridge. Sid's desktop
//! carries out the same effects on its window's thread (`sidebar/mission.rs` and `sidebar/submit.rs` in the app).
//!
//! A listener is told on the thread that recorded the change, with the missions held: it hands what it was told on
//! (to the main thread of an app) and never records or sends on that thread.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
};

use super::{
    Change, Effects, Intent, MissionHost, MissionVault, RunCommand, Teller, Told, guarded, intend,
    sources::{Noting, Visited},
};
use crate::{
    browse::{Hand, Pace},
    chat::Chat,
    conduct::{self, Job, Lines, RunHost},
    words::t,
};

/// What a platform gives each run of its missions.
pub trait Platform: Send + Sync {
    /// The run's job: the request, the mission's chat, and what the platform's settings make of the run (its models,
    /// its tools, its folders). An error ends the run with it, as the run's answer.
    fn job(&self, goal: &str, chat: Chat) -> Result<Job, String>;
    /// The platform as the run of mission `mission` asks it: the page in view, and the browser the run works in, which
    /// goes at `pace` (stopped, or held while the person has its tab) and tells the person by `teller`.
    fn host(&self, mission: &str, pace: Pace, teller: Teller) -> Box<dyn RunHost>;
    /// Whether the platform keeps the person's answers in a vault: one that keeps none is offered none to keep.
    fn keeps_vault(&self) -> bool {
        false
    }
    /// What runs on each model call's own thread (`conduct::watch`).
    fn on_call(&self) -> Option<fn(Arc<AtomicBool>)> {
        None
    }
}

/// A run going on: what it is told, its stop, and the person's hand on its tab.
struct Going {
    commands: Sender<RunCommand>,
    cancelled: Arc<AtomicBool>,
    hand: Hand,
}

/// The missions of a platform, and the runs going on in them.
pub struct Runs {
    host: Arc<Mutex<MissionHost>>,
    going: Arc<Mutex<HashMap<String, Going>>>,
    /// Each mission's conversation, which its runs go on from.
    chats: Mutex<HashMap<String, Chat>>,
    platform: Arc<dyn Platform>,
}

impl Runs {
    pub fn new(host: MissionHost, platform: Arc<dyn Platform>) -> Self {
        Self { host: Arc::new(Mutex::new(host)), going: Arc::default(), chats: Mutex::default(), platform }
    }

    /// The missions' host: to open a mission, take one up again, read it, and listen to it.
    pub fn host(&self) -> MutexGuard<'_, MissionHost> {
        lock(&self.host)
    }

    /// Whether a run of mission `id` goes on.
    pub fn running(&self, id: &str) -> bool {
        lock(&self.going).contains_key(id)
    }

    /// What the person's intent comes to for mission `id`, carried out: its changes recorded, the run going on told,
    /// a run begun or stopped. None for a mission the host does not hold.
    pub fn send(&self, id: &str, intent: Intent, vault: &mut dyn MissionVault) -> Option<Effects> {
        let mission = self.host().snapshot(id)?.clone();
        let effects = intend(&mission, intent, vault);
        for change in effects.changes.iter().cloned() {
            self.host().record(id, change);
        }
        // The hand is taken before the run hears anything, and given back once it has heard why.
        if effects.taken == Some(true) {
            self.hand(id, Hand::take);
        }
        for command in effects.commands.iter().cloned() {
            if !self.tell(id, command) {
                break;
            }
        }
        if effects.taken == Some(false) {
            self.hand(id, Hand::give_back);
        }
        if let Some(goal) = effects.begin.clone() {
            self.begin(id, goal, effects.answers);
        }
        if effects.stop {
            self.stop(id, t("Stopped."));
        }
        Some(effects)
    }

    /// Stops the run of mission `id`, which ends saying `message`. What the run says after it is not recorded.
    pub fn stop(&self, id: &str, message: &str) {
        let Some(going) = lock(&self.going).remove(id) else {
            return;
        };
        going.cancelled.store(true, Ordering::Release);
        self.host().record(id, Change::Stopped { message: message.into() });
    }

    /// Tells the run of mission `id`; false when none goes on.
    fn tell(&self, id: &str, command: RunCommand) -> bool {
        lock(&self.going).get(id).is_some_and(|going| going.commands.send(command).is_ok())
    }

    /// Does `what` with the person's hand on the tab of the run of mission `id`, when one goes on.
    fn hand(&self, id: &str, what: fn(&Hand)) {
        if let Some(going) = lock(&self.going).get(id) {
            what(&going.hand);
        }
    }

    /// Begins a run of mission `id` on `goal`. The run begins in its mission before it can say anything, so that what
    /// it says carries its number; how it ends is recorded when it ends, unless it was stopped. `answers`: `goal` is what the
    /// person picked on a card.
    fn begin(&self, id: &str, goal: String, answers: bool) {
        let chat = lock(&self.chats).entry(id.to_owned()).or_default().clone();
        chat.answer_next(answers);
        let cancelled = Arc::new(AtomicBool::new(false));
        let hand = Hand::default();
        let (commands, heard) = mpsc::channel();
        self.host().record(id, Change::Begun { goal: goal.clone() });
        lock(&self.going).insert(id.to_owned(), Going { commands, cancelled: cancelled.clone(), hand: hand.clone() });
        let teller = self.teller(id, cancelled.clone());
        let platform = self.platform.clone();
        let (host, going, mission) = (self.host.clone(), self.going.clone(), id.to_owned());
        let stop = cancelled.clone();
        // The pages the run looks at are the sources of its answer.
        let visited = Visited::default();
        let spawned = thread::Builder::new().name("sid-mission".into()).spawn(move || {
            let result = if stop.load(Ordering::Acquire) {
                Err(t("Stopped.").to_owned())
            } else {
                guarded(|| {
                    let job = platform.job(&goal, chat)?;
                    let lines = Lines {
                        teller: teller.clone(),
                        commands: heard,
                        cancelled: stop.clone(),
                        host: Box::new(Noting {
                            host: platform.host(&mission, Pace::new(stop.clone()).with_hand(Some(hand)), teller),
                            visited: visited.clone(),
                        }),
                        on_call: platform.on_call(),
                    };
                    conduct::conduct(job, &lines)
                })
            };
            end(&host, &going, &mission, &stop, result, &visited);
        });
        if let Err(error) = spawned {
            end(&self.host, &self.going, id, &cancelled, Err(error.to_string()), &Visited::default());
        }
    }

    /// Where the run of mission `id` tells what it does: recorded as the changes of the mission, under its number,
    /// until it is stopped.
    fn teller(&self, id: &str, cancelled: Arc<AtomicBool>) -> Teller {
        let host = self.host.clone();
        let keeps_vault = self.platform.keeps_vault();
        let id = id.to_owned();
        Teller::new(move |told| {
            if cancelled.load(Ordering::Acquire) || (matches!(told, Told::Proposals(_)) && !keeps_vault) {
                return;
            }
            let mut host = lock(&host);
            let leg = host.snapshot(&id).map_or(0, |mission| mission.leg);
            host.record(&id, told.change(leg));
        })
    }
}

/// How a run of mission `id` ended, recorded unless it was stopped, with the pages its answer stands on, and the run
/// let go of.
fn end(
    host: &Mutex<MissionHost>,
    going: &Mutex<HashMap<String, Going>>,
    id: &str,
    stop: &Arc<AtomicBool>,
    result: Result<String, String>,
    visited: &Visited,
) {
    if !stop.load(Ordering::Acquire) {
        let answered = result.is_ok();
        let sources = if answered { visited.sources() } else { Vec::new() };
        let text = result.unwrap_or_else(|error| error);
        lock(host).record(id, Change::Finished { answered, text, sources });
    }
    let mut going = lock(going);
    // A run begun after this one was stopped is that one's: it stays.
    if going.get(id).is_some_and(|run| Arc::ptr_eq(&run.cancelled, stop)) {
        going.remove(id);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
