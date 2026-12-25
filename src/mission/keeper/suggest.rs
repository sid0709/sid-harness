//! The keeper of a platform that can ask the person before something is remembered (the app's docs/agent-asks.md §6): the
//! Memory Vault's writer after a run, in the way the person chose, and their word on what it suggests. A platform that
//! cannot ask calls `run_ended` as before, and a file whose person is to be asked then stays as it is.

use super::{Change, Keeper, MemoryLine, MissionSnapshot, spawn, writer};
use crate::{
    diary,
    memories::{
        self, Keeping,
        suggested::{self, NotKept, Run, Suggestion},
    },
    mission::{Suggested, SuggestedMemory},
    tools::clock::local_now,
};

impl Keeper {
    /// A run of the mission `mission` ended, with `snapshot` as it then stood: what lasts of what the person said in it is
    /// suggested to them, kept by itself, or not looked for, as they chose. On a thread of its own; `done` is handed each
    /// change to record in the mission. Nothing when the person said nothing, or there is no model.
    pub fn suggest_after_run(&self, mission: &str, snapshot: &MissionSnapshot, done: impl Fn(Change) + Send + 'static) {
        let said = writer::words_of_run(snapshot);
        if !said.iter().any(|said| said.person) || self.models.is_none() {
            return;
        }
        let (keeper, mission) = (self.clone(), mission.to_string());
        spawn("sid-memory", move || match keeper.suggest(&mission, &said) {
            Ok(changes) => changes.into_iter().for_each(done),
            Err(error) => eprintln!("Nothing was suggested for the Memory Vault after the run: {error}"),
        });
    }

    /// `suggest_after_run`, now: what the person asked to have remembered or forgotten, which is done, and then what is
    /// suggested or told.
    pub fn suggest(&self, mission: &str, said: &[writer::Said]) -> Result<Vec<Change>, String> {
        let now = local_now();
        suggested::let_go(&self.folder, diary::millis(now))?;
        match memories::load(&self.folder).keeping() {
            Keeping::Off => return Ok(Vec::new()),
            Keeping::ByItself => return Ok(self.remember(said)?.into_iter().collect()),
            Keeping::Ask if !said.iter().any(|said| said.person) => return Ok(Vec::new()),
            Keeping::Ask => {}
        }
        let (Some(model), Some((clients, models))) = (self.model(), &self.models) else {
            return Err("there is no model to find what to remember with".into());
        };
        let decider = clients.decider(&models.decider);
        let run = Run { said, chat: mission, today: &diary::day_of(now), now_ms: diary::millis(now) };
        let mut weighed = suggested::weigh(&self.folder, model.as_ref(), decider.as_ref(), &run)?;
        let done = writer::Outcome { changes: std::mem::take(&mut weighed.done), ..writer::Outcome::default() };
        let remembered = (!done.changes.is_empty()).then(|| Change::Remembered { memories: MemoryLine::of(&done) });
        let suggested = Suggested::of(weighed).map(|suggested| Change::Suggested { suggested });
        Ok(remembered.into_iter().chain(suggested).collect())
    }

    /// What becomes of what the person says, as they chose.
    pub fn keeping(&self) -> Keeping {
        memories::load(&self.folder).keeping()
    }

    pub fn set_keeping(&self, way: Keeping) -> Result<(), String> {
        memories::change(&self.folder, |kept| kept.set_keeping(way))
    }

    /// Everything that waits for the person's yes in this profile, from whichever mission, the newest first.
    pub fn suggestions(&self) -> Vec<SuggestedMemory> {
        let waiting = memories::load(&self.folder).waiting(diary::millis(local_now()));
        waiting.into_iter().map(SuggestedMemory::from).collect()
    }

    /// The person's word on a suggestion, with the words they wrote in its place if they changed it (`text`). It needs no
    /// mission. What was answered names its mission, where a view that stands still asks (`Change::SuggestionClosed`).
    pub fn answer_suggestion(&self, suggestion: &str, keep: bool, text: Option<&str>) -> Result<Suggestion, NotKept> {
        let now = local_now();
        let answered = suggested::answer(&self.folder, suggestion, keep, text, &diary::day_of(now), diary::millis(now));
        if let Err(NotKept::File(error)) = &answered {
            eprintln!("The Memory Vault could not be changed: {error}");
        }
        answered
    }

    /// The person wants no more suggestions: nothing new is kept from now on, and those they were `shown` are turned down.
    pub fn stop_suggesting(&self, shown: &[String]) -> Result<(), NotKept> {
        suggested::stop(&self.folder, shown, diary::millis(local_now())).map_err(|error| {
            eprintln!("The Memory Vault could not be changed: {error}");
            NotKept::File(error)
        })
    }
}
