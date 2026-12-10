//! Compaction: when the history passes its budget, the oldest turns are folded away behind a
//! handoff summary a model wrote (`summary.rs`), or, when none could be had, behind one line each.
//!
//! The summary is a model call of several seconds. So it is begun ahead, on a thread of its own,
//! once the history is near the budget, from the turns the fold will take; when the fold comes the
//! step finds it written and does not wait. A fold with no summary ready writes one then and
//! there; and a model that cannot write one costs the run its detail, never the run.

use std::thread::JoinHandle;

use crate::ports::Error;
use crate::run::Agent;
use crate::session::Session;
use crate::summary::{self, Written};

/// A summary being written ahead: how many of the oldest turns it covers, the number of the last
/// of them (so a summary of turns that have since gone another way is not used), and the thread.
#[derive(Debug)]
pub struct Prepared {
    pub count: usize,
    pub through: u32,
    handle: JoinHandle<Result<Written, Error>>,
}

impl Agent {
    /// Folds the history when it passes its budget, and begins the summary of the next fold when
    /// it is near. Counts the turns folded for the trace.
    pub(crate) fn compact(&self, s: &mut Session, system_tokens: usize) {
        let config = &self.config;
        let count = s.memory.fold_count(config.keep_turns, config.history_tokens, config.history_headroom, system_tokens);
        if count == 0 {
            self.prepare_summary(s, system_tokens);
            return;
        }
        if config.summary_fold
            && let Some(folded) = self.fold_with_summary(s, count)
        {
            s.folded_now += folded;
            return;
        }
        // No summary: the oldest turns are kept as one line each.
        s.prepared = None;
        for _ in 0..count {
            s.memory.fold();
        }
        s.folded_now += count;
    }

    /// Folds `count` turns away behind a summary: the one written ahead when it is of the oldest
    /// turns still here, else one written now. The turns that came after the one written ahead
    /// was begun, and must go too, are kept as lines; the next summary takes them in. `None` when
    /// no model could write one.
    fn fold_with_summary(&self, s: &mut Session, count: usize) -> Option<usize> {
        let mut written: Option<(usize, Written)> = None;
        if let Some(prepared) = s.prepared.take() {
            let covers = prepared.count;
            let still_so = s.memory.oldest(covers).len() == covers && s.memory.oldest(covers).last().map(|turn| turn.number) == Some(prepared.through);
            match prepared.handle.join() {
                Ok(Ok(done)) if still_so => written = Some((covers, done)),
                // Written, and paid for, but of other turns than the ones here now.
                Ok(Ok(done)) => {
                    s.usage.add(done.usage);
                    s.pending_calls.push(done.call());
                }
                Ok(Err(why)) => eprintln!("The summary of the history could not be written ahead: {why}"),
                Err(_) => eprintln!("The summary of the history could not be written ahead: its thread stopped"),
            }
        }
        if written.is_none() {
            let turns = s.memory.oldest(count).to_vec();
            let model = self.writer();
            match summary::write(model.as_ref(), s.memory.summary(), s.memory.folded_lines(), s.memory.person(), &turns) {
                Ok(done) => written = Some((count, done)),
                Err(why) => {
                    eprintln!("The history could not be summarized, so it is kept as lines: {why}");
                    return None;
                }
            }
        }
        let (covers, done) = written?;
        s.usage.add(done.usage);
        s.pending_calls.push(done.call());
        let behind_summary = s.memory.fold_into_summary(covers, done.text);
        let rest = count.saturating_sub(behind_summary);
        for _ in 0..rest {
            s.memory.fold();
        }
        Some(behind_summary + rest)
    }

    /// Begins the summary of the turns the next fold will take, when the history is near its
    /// budget and none is being written.
    fn prepare_summary(&self, s: &mut Session, system_tokens: usize) {
        let config = &self.config;
        if !config.summary_fold || s.prepared.is_some() {
            return;
        }
        // The pages kept past earlier folds are paid for on top of the budget, as `fold_count` pays for them.
        let near = (config.history_tokens as f64 * config.summary_ahead) as usize + s.memory.kept_tokens();
        let count = s.memory.len().saturating_sub(config.keep_turns);
        if count == 0 || s.memory.budget_used(system_tokens) < near {
            return;
        }
        let turns = s.memory.oldest(count).to_vec();
        let Some(through) = turns.last().map(|turn| turn.number) else { return };
        let prior = s.memory.summary().map(str::to_string);
        let lines = s.memory.folded_lines().to_vec();
        let person = s.memory.person().to_vec();
        let model = self.writer();
        let handle = std::thread::spawn(move || summary::write(model.as_ref(), prior.as_deref(), &lines, &person, &turns));
        s.prepared = Some(Prepared { count, through, handle });
    }

    /// The model that writes summaries: the one named for it, else the one that drives the run.
    pub(crate) fn writer(&self) -> std::sync::Arc<dyn crate::ports::Model + Send + Sync> {
        self.summarizer.clone().unwrap_or_else(|| self.model.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::observe::Observation;
    use crate::ports::{Error, ErrorKind, Model, ModelRequest, ModelResponse, Usage};
    use crate::profile::Profile;
    use crate::run::{Agent, Config, Status};
    use crate::task::Task;
    use crate::testing::look;

    /// Drives the run with a fixed reply and writes summaries on request, keeping what each call
    /// was sent.
    struct Both {
        summaries: Mutex<u32>,
        fail_summaries: bool,
        calls: Mutex<Vec<(String, Vec<String>)>>,
    }

    impl Model for Both {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            self.calls.lock().unwrap().push((request.schema_name.clone(), request.messages.iter().map(|m| m.text.clone()).collect()));
            if request.schema_name == summary::SCHEMA_NAME {
                if self.fail_summaries {
                    return Err(Error::new(ErrorKind::Server, "no summaries today"));
                }
                let mut n = self.summaries.lock().unwrap();
                *n += 1;
                return Ok(ModelResponse { content: format!(r#"{{"summary":"SUMMARY {n}: Acme's form, name filled."}}"#), usage: Usage { input_tokens: 500, ..Default::default() }, ..Default::default() });
            }
            Ok(ModelResponse { content: r#"{"status":"working","message":"Filling.","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "both"
        }
    }

    struct Shared(Arc<Both>);

    impl Model for Shared {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            self.0.complete(request)
        }
        fn name(&self) -> &str {
            "shared"
        }
    }

    fn config() -> Config {
        let system = crate::prompt::system_prompt(&Task::new("apply"), &Profile::default(), &Config::default(), false).len() / 4;
        Config { history_tokens: system + 2400, keep_turns: 2, summary_ahead: 0.9, max_stale: 100, ..Config::default() }
    }

    fn run_steps(agent: &Agent, id: &str, steps: u32) {
        for step in 1..=steps {
            let mut obs: Observation = look(false, &[]);
            obs.title = format!("Page {step}");
            if step == 2 {
                agent.say(id, "use my work email").unwrap();
            }
            assert_eq!(agent.step(id, obs).unwrap().status, Status::Working);
        }
    }

    #[test]
    fn a_fold_leaves_a_summary_written_ahead_and_the_persons_words() {
        let both = Arc::new(Both { summaries: Mutex::new(0), fail_summaries: false, calls: Mutex::new(Vec::new()) });
        let dir = std::env::temp_dir().join(format!("harness-fold-{}", std::process::id()));
        let agent = Agent::new(config(), Box::new(Shared(both.clone()))).with_trace_dir(&dir);
        let id = agent.start(Task::new("apply"), Profile::default());
        run_steps(&agent, &id, 26);
        // One summary for the one fold, written ahead of it, not at it.
        assert_eq!(*both.summaries.lock().unwrap(), 1, "calls: {:?}", both.calls.lock().unwrap().iter().map(|(name, _)| name.clone()).collect::<Vec<_>>());
        let calls = both.calls.lock().unwrap();
        let (_, last) = calls.last().unwrap();
        let first = &last[1];
        assert!(first.starts_with("Earlier in this run") && first.contains("SUMMARY 1: Acme's form, name filled."), "{first}");
        assert!(!first.contains("- step 1:"), "the lines went into the summary: {first}");
        assert!(first.contains("word for word") && first.contains("- use my work email"), "{first}");
        drop(calls);
        // The summary is in the run's cost and in the trace.
        let report = agent.report(&id).unwrap();
        assert!(report.usage.input_tokens >= 500, "{:?}", report.usage);
        let traced: Vec<String> = std::fs::read_dir(dir.join(&id)).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".model.json")).filter_map(|p| std::fs::read_to_string(p).ok()).collect();
        assert!(traced.iter().any(|text| text.contains("\"kind\": \"summary\"")), "no summary call in the trace");
        let timeline = std::fs::read_to_string(dir.join(&id).join("timeline.txt")).unwrap();
        assert_eq!(timeline.lines().filter(|line| line.contains(" folded=")).count(), 1, "{timeline}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_model_that_cannot_summarize_costs_the_run_its_detail_and_not_the_run() {
        let both = Arc::new(Both { summaries: Mutex::new(0), fail_summaries: true, calls: Mutex::new(Vec::new()) });
        let agent = Agent::new(config(), Box::new(Shared(both.clone())));
        let id = agent.start(Task::new("apply"), Profile::default());
        run_steps(&agent, &id, 26);
        let calls = both.calls.lock().unwrap();
        let first = &calls.last().unwrap().1[1];
        assert!(first.starts_with("Earlier in this run") && first.contains("- step 1:") && !first.contains("SUMMARY"), "{first}");
        assert!(first.contains("- use my work email"), "the person's words stay all the same: {first}");
    }

    #[test]
    fn a_run_with_summaries_turned_off_asks_for_none() {
        let both = Arc::new(Both { summaries: Mutex::new(0), fail_summaries: false, calls: Mutex::new(Vec::new()) });
        let agent = Agent::new(Config { summary_fold: false, ..config() }, Box::new(Shared(both.clone())));
        let id = agent.start(Task::new("apply"), Profile::default());
        run_steps(&agent, &id, 26);
        assert_eq!(*both.summaries.lock().unwrap(), 0);
        assert!(both.calls.lock().unwrap().iter().all(|(name, _)| name != summary::SCHEMA_NAME));
    }

    #[test]
    fn another_model_may_write_the_summaries() {
        let driving = Arc::new(Both { summaries: Mutex::new(0), fail_summaries: false, calls: Mutex::new(Vec::new()) });
        let writing = Arc::new(Both { summaries: Mutex::new(0), fail_summaries: false, calls: Mutex::new(Vec::new()) });
        let agent = Agent::new(config(), Box::new(Shared(driving.clone()))).with_summarizer(Box::new(Shared(writing.clone())));
        let id = agent.start(Task::new("apply"), Profile::default());
        run_steps(&agent, &id, 26);
        assert!(driving.calls.lock().unwrap().iter().all(|(name, _)| name != summary::SCHEMA_NAME));
        assert_eq!(*writing.summaries.lock().unwrap(), 1);
    }
}
