//! A run that can be taken up again: the state it saves after every step, and the state read back.
//!
//! A long application takes minutes, and the app can close under it: a crash, a restart, the
//! person's laptop shutting. What the run knows is in its history, its notes, the table of what it
//! filled in and what it was told; the page itself is the browser's, and is opened again. So a step
//! saves `state.json` into the run's trace folder, whole or not at all, and the runner can start from
//! it (`Agent::restore`) with the same run id, so the trace goes on in the same folder.
//!
//! The first fields (`id` to `saved_at`) are what the app reads to offer a resume; they are part of
//! the contract in `docs/vault-plan.md`. A plan that was running is not saved: the model is told
//! the actions it last planned may not have run, and looks again.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ledger::Filled;
use crate::memory::Memory;
use crate::ports::Usage;
use crate::run::{Question, Status, StopInfo};
use crate::session::Session;
use crate::task::{Allowance, Irreversible, Milestone, Mode, StopReason, Task};

/// The version of the file, to refuse one written by another shape.
pub const VERSION: u32 = 1;

/// What the run holds, to take it up again.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunState {
    pub version: u32,
    pub id: String,
    pub goal: String,
    /// The steps the model has taken.
    pub step: u32,
    /// Whether the run ended.
    pub finished: bool,
    /// The page the run was on, and its title.
    pub url: String,
    pub title: String,
    /// RFC 3339.
    pub saved_at: String,

    /// Counts the entries of the trace, so a resumed run goes on numbering them.
    pub seq: u32,
    pub step_limit: u32,
    pub task: TaskState,
    pub memo: String,
    pub message: String,
    pub memory: Memory,
    pub ledger: Vec<Filled>,
    pub questions: Vec<Question>,
    pub assumed: Vec<String>,
    pub learned: Vec<String>,
    pub usage: Usage,
    pub done_passes: u32,
    pub stop_passes: u32,
    pub captcha_passes: u32,
    /// Legacy retry count in older saved sessions. No longer used to defer a handoff.
    #[serde(default)]
    pub captcha_tries: u32,
    pub asked_for: Vec<Irreversible>,
    pub held_reserved: Option<Irreversible>,
    /// What the person wrote that the model has not read yet.
    pub inbox: Vec<String>,
    pub notes: Vec<String>,
    pub stopped_for: String,
    pub last_status: Status,
    pub last_stop: Option<StopInfo>,
    /// The ids of the saved answers the run recalled.
    #[serde(default)]
    pub recalled: Vec<String>,
    /// The names of the skills the run read (`skill`), in order, so that a run taken up again keeps the count.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills_read: Vec<String>,
    /// The parts of the instruction the history of the run holds, which are not told again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides_given: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_events: Vec<crate::resource::ResourceEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_verified_milestone: Option<u32>,
    /// What the person said to the questions that asked leave to enter a vault detail, by key,
    /// and the keys already asked about.
    #[serde(default)]
    pub vault_leave: BTreeMap<String, bool>,
    #[serde(default)]
    pub vault_asked: Vec<String>,
    /// The turns folded away so far.
    #[serde(default)]
    pub folds_total: usize,
    /// The milestones as the run left them (`milestones.rs`). A state written before there were any reads as none, and
    /// the run takes the plan as the task has it.
    #[serde(default, skip_serializing_if = "crate::milestones::Milestones::is_empty")]
    pub milestones: crate::milestones::Milestones,
}

/// The parts of the task that the run itself learned or was told while it began, which a task
/// file read again does not hold: what the request was understood to mean.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskState {
    pub start_url: Option<String>,
    pub done_when: String,
    /// The requirements the intake wrote (`Task::requirements`). A state written before there were any reads as none, and
    /// none is written when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requirements: Vec<String>,
    pub approach: Vec<String>,
    pub watch_out: Vec<String>,
    /// The stages the intake wrote (`Task::milestones`). A state written before there were any reads as none, and none is
    /// written when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<Milestone>,
    pub site_notes: Vec<String>,
    pub web_results: Vec<String>,
    /// The searches written for the request and what they pointed to (`queries.rs`), kept so that a
    /// run taken up again is told the same. A state written before there were any reads as none, and
    /// none is written when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search_queries: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leads: Vec<String>,
    /// The conversation the run was told when it began, kept so that a run taken up again is told
    /// the same words. A state written before there was one reads as none.
    #[serde(default)]
    pub conversation: String,
    /// The language the person wanted answers in (`Task::language`); a state written before there was one reads as none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
    /// The skills the run began with (`Task::skills`), kept so that a run taken up again is told the same words and offered the same
    /// actions. A state written before there were skills reads as none, and none is written when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<crate::skill::Skill>,
    pub show_screen: bool,
    pub allowances: BTreeMap<Irreversible, Allowance>,
    pub stop_for: Vec<StopReason>,
    pub max_steps: u32,
    pub mode: Mode,
    pub survey: bool,
}

impl TaskState {
    pub fn of(task: &Task) -> Self {
        TaskState {
            start_url: task.start_url.clone(),
            done_when: task.done_when.clone(),
            requirements: task.requirements.clone(),
            approach: task.approach.clone(),
            watch_out: task.watch_out.clone(),
            milestones: task.milestones.clone(),
            site_notes: task.site_notes.clone(),
            web_results: task.web_results.clone(),
            search_queries: task.search_queries.clone(),
            leads: task.leads.clone(),
            conversation: task.conversation.clone(),
            language: task.language.clone(),
            skills: task.skills.clone(),
            show_screen: task.show_screen,
            allowances: task.allowances.clone(),
            stop_for: task.persistence.stop_for.iter().copied().collect(),
            max_steps: task.persistence.max_steps,
            mode: task.mode,
            survey: task.survey,
        }
    }

    /// Puts these on a task read from its file again. The goal and the files stay the file's.
    pub fn apply(&self, task: &mut Task) {
        task.start_url = self.start_url.clone();
        task.done_when = self.done_when.clone();
        task.requirements = self.requirements.clone();
        task.approach = self.approach.clone();
        task.watch_out = self.watch_out.clone();
        task.milestones = self.milestones.clone();
        task.site_notes = self.site_notes.clone();
        task.web_results = self.web_results.clone();
        task.search_queries = self.search_queries.clone();
        task.leads = self.leads.clone();
        task.conversation = self.conversation.clone();
        task.language = self.language.clone();
        task.skills = self.skills.clone();
        task.show_screen = self.show_screen;
        task.allowances = self.allowances.clone();
        task.persistence.stop_for = self.stop_for.iter().copied().collect();
        task.persistence.max_steps = self.max_steps;
        task.mode = self.mode;
        task.survey = self.survey;
    }
}

impl RunState {
    /// What a session holds, with the page it is on.
    pub fn of(s: &Session, url: &str, title: &str) -> Self {
        RunState {
            version: VERSION,
            id: s.id.clone(),
            goal: s.task.goal.lines().next().unwrap_or("").trim().to_string(),
            step: s.step,
            finished: s.finished,
            url: url.to_string(),
            title: title.to_string(),
            saved_at: crate::trace::rfc3339(std::time::SystemTime::now()),
            seq: s.seq,
            step_limit: s.step_limit,
            task: TaskState::of(&s.task),
            memo: s.memo.clone(),
            message: s.message.clone(),
            memory: s.memory.clone(),
            ledger: s.ledger.clone(),
            questions: s.questions.clone(),
            assumed: s.assumed.clone(),
            learned: s.learned.clone(),
            usage: s.usage,
            done_passes: s.done_passes,
            stop_passes: s.stop_passes,
            captcha_passes: s.captcha_passes,
            captcha_tries: s.captcha_tries,
            asked_for: s.asked_for.iter().copied().collect(),
            held_reserved: s.held_reserved,
            inbox: s.inbox.clone(),
            notes: s.notes.clone(),
            stopped_for: s.stopped_for.clone(),
            last_status: s.last_status,
            last_stop: s.last_stop.clone(),
            recalled: s.recalled.clone(),
            skills_read: s.skills_read.clone(),
            guides_given: s.guides_given.clone(),
            resource_events: s.resource_events.clone(),
            tool_verified_milestone: s.tool_verified_milestone,
            vault_leave: s.vault_leave.clone(),
            vault_asked: s.vault_asked.iter().cloned().collect(),
            folds_total: s.folds_total,
            milestones: s.milestones.clone(),
        }
    }

    /// Reads a state file.
    pub fn load(path: &Path) -> Result<RunState, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let state: RunState = serde_json::from_str(&text).map_err(|e| format!("{} is not a run state: {e}", path.display()))?;
        if state.version != VERSION {
            return Err(format!("{} is of version {}, and this build reads version {VERSION}", path.display(), state.version));
        }
        Ok(state)
    }
}

/// The state file of a run, given its folder or the folder that holds it: the run folder
/// itself, or the one folder under it that has a `state.json` (the app keeps a run's task and
/// events in `runs/<stamp>/` and the harness's trace of it in a folder of its own beneath).
pub fn find(folder: &Path) -> Result<std::path::PathBuf, String> {
    let direct = folder.join("state.json");
    if direct.is_file() {
        return Ok(direct);
    }
    let mut found: Vec<std::path::PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| format!("cannot read {}: {e}", folder.display()))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path().join("state.json"))
        .filter(|path| path.is_file())
        .collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(format!("{} holds no state.json: that run cannot be taken up again", folder.display())),
        n => Err(format!("{} holds {n} runs with a state.json; name the one", folder.display())),
    }
}

impl Session {
    /// Takes up the state of a run: the history, the notes, what was filled in, the counts. The
    /// plan is not: the model is told its last actions may not have run.
    pub(crate) fn restore(&mut self, state: RunState) {
        self.id = state.id;
        self.seq = state.seq;
        self.step = state.step;
        self.step_limit = state.step_limit;
        self.memo = state.memo;
        self.message = state.message;
        self.memory = state.memory;
        self.ledger = state.ledger;
        self.questions = state.questions;
        self.assumed = state.assumed;
        self.learned = state.learned;
        self.usage = state.usage;
        self.done_passes = state.done_passes;
        self.stop_passes = state.stop_passes;
        self.captcha_passes = state.captcha_passes;
        self.captcha_tries = state.captcha_tries;
        self.asked_for = state.asked_for.into_iter().collect();
        self.held_reserved = state.held_reserved;
        self.inbox = state.inbox;
        self.notes = state.notes;
        self.stopped_for = state.stopped_for;
        self.last_status = state.last_status;
        self.last_stop = state.last_stop;
        self.recalled = state.recalled;
        self.skills_read = state.skills_read;
        self.guides_given = state.guides_given;
        self.resource_events = state.resource_events;
        self.tool_verified_milestone = state.tool_verified_milestone;
        self.vault_leave = state.vault_leave;
        self.vault_asked = state.vault_asked.into_iter().collect();
        self.folds_total = state.folds_total;
        if !state.milestones.is_empty() {
            self.milestones = state.milestones;
        }
        self.finished = state.finished;
        self.forget_plan();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observe::ActionResult;
    use crate::profile::Profile;
    use crate::run::{Agent, Config};
    use crate::testing::{Recording, look};

    const FILL: &str = r#"{"status":"working","message":"Filling.","memo":"name first, then the résumé","actions":[{"kind":"click","x":10,"y":20,"label":"First name"},{"kind":"type","text":"Jane"}]}"#;

    #[test]
    fn a_run_saved_after_a_step_is_taken_up_again_where_it_was() {
        let dir = std::env::temp_dir().join(format!("harness-state-{}", std::process::id()));
        let (model, _) = Recording::new(FILL);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_trace_dir(&dir);
        let mut task = Task::new("apply for the job");
        task.done_when = "the page says thank you".to_string();
        task.approach = vec!["fill the page, then send".to_string()];
        let id = agent.start(task, Profile::default());
        agent.step(&id, look(false, &[])).unwrap();
        let mut second = look(false, &[]);
        second.title = "Apply".into();
        second.url = "https://jobs.test/apply".into();
        second.results = vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }, ActionResult { id: "s1a2".into(), ok: true, ..Default::default() }];
        agent.step(&id, second).unwrap();
        agent.say(&id, "use my work email").unwrap();

        // What the app reads to offer the resume: the folder it keeps the run in holds one run.
        assert_eq!(find(&dir).unwrap(), dir.join(&id).join("state.json"));
        let state = RunState::load(&find(&dir.join(&id)).unwrap()).unwrap();
        assert_eq!((state.id.as_str(), state.step, state.finished, state.url.as_str(), state.title.as_str()), (id.as_str(), 2, false, "https://jobs.test/apply", "Apply"));
        assert_eq!(state.goal, "apply for the job");
        assert!(state.saved_at.ends_with('Z'));
        // Two runs under one folder are not guessed between; a folder with none is said to have none.
        std::fs::create_dir_all(dir.join("other")).unwrap();
        std::fs::copy(dir.join(&id).join("state.json"), dir.join("other").join("state.json")).unwrap();
        assert!(find(&dir).unwrap_err().contains("2 runs"));
        std::fs::remove_dir_all(dir.join("other")).unwrap();
        assert!(find(&dir.join(&id).join("nowhere")).is_err());

        // A new process: a new agent, the same folder, the task read again.
        let (model, calls) = Recording::new(FILL);
        let resumed = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_trace_dir(&dir);
        let again = resumed.restore(Task::new("apply for the job"), Profile::default(), state);
        assert_eq!(again, id, "the run goes on under its own id");
        let mut third = look(false, &[]);
        third.title = "Apply".into();
        third.url = "https://jobs.test/apply".into();
        resumed.step(&again, third).unwrap();
        let calls = calls.lock().unwrap();
        let sent = &calls[0];
        let told = &sent.last().unwrap().text;
        assert!(told.starts_with("Step 3 of at most 150."), "{told}");
        assert!(told.contains("The run was interrupted after step 2") && told.contains("https://jobs.test/apply"), "{told}");
        assert!(told.contains("- First name: Jane"), "what was filled in is remembered: {told}");
        assert!(told.contains("name first, then the résumé"), "{told}");
        assert!(told.contains("The person wrote to you while you worked") && told.contains("use my work email"), "{told}");
        // Its earlier steps are in the history, and the system prompt has what the intake read.
        assert!(sent.iter().any(|message| message.text.starts_with("Step 1 of at most 150.")) && sent.iter().any(|message| message.text.starts_with("Step 2 of at most 150.")));
        assert!(sent[0].text.contains("the page says thank you") && sent[0].text.contains("fill the page, then send"));
        // The trace goes on in the same folder, numbering on.
        assert!(dir.join(&id).join("003.json").is_file() || dir.join(&id).join("004.json").is_file());
        let after = RunState::load(&find(&dir.join(&id)).unwrap()).unwrap();
        assert_eq!(after.step, 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_run_that_had_ended_goes_on_with_a_budget_more() {
        let dir = std::env::temp_dir().join(format!("harness-state-ended-{}", std::process::id()));
        let (model, _) = Recording::new(r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_trace_dir(&dir);
        let mut task = Task::new("go on");
        task.persistence.max_steps = 1;
        let id = agent.start(task.clone(), Profile::default());
        agent.step(&id, look(false, &[])).unwrap();
        assert_eq!(agent.step(&id, look(false, &[])).unwrap().status, Status::Stuck);
        let state = RunState::load(&find(&dir.join(&id)).unwrap()).unwrap();
        assert!(state.finished);
        let (model, _) = Recording::new(r#"{"status":"working","message":"","actions":[{"kind":"wait","ms":100}]}"#);
        let resumed = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_trace_dir(&dir);
        let again = resumed.restore(task, Profile::default(), state);
        assert_eq!(resumed.step(&again, look(false, &[])).unwrap().status, Status::Working);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_state_of_another_version_is_refused() {
        let dir = std::env::temp_dir().join(format!("harness-state-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (model, _) = Recording::new(FILL);
        let agent = Agent::new(Config::default(), model).with_trace_dir(&dir);
        let id = agent.start(Task::new("x"), Profile::default());
        agent.step(&id, look(false, &[])).unwrap();
        let path = dir.join(&id).join("state.json");
        let text = std::fs::read_to_string(&path).unwrap().replace("\"version\":1", "\"version\":99");
        std::fs::write(&path, text).unwrap();
        assert!(RunState::load(&path).unwrap_err().contains("version 99"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_conversation_a_run_was_told_is_kept_for_its_resume_and_a_state_from_before_has_none() {
        let mut task = Task::new("x");
        task.conversation = "Person: read my mail\nAgent (apps): From Roberto.".to_string();
        let mut value = serde_json::to_value(TaskState::of(&task)).unwrap();
        let kept: TaskState = serde_json::from_value(value.clone()).unwrap();
        let mut again = Task::new("x");
        kept.apply(&mut again);
        assert_eq!(again.conversation, task.conversation);
        // A state written before a conversation could be told has no such field.
        value.as_object_mut().unwrap().remove("conversation");
        let old: TaskState = serde_json::from_value(value).unwrap();
        assert_eq!(old.conversation, "");
    }
}
