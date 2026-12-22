//! The knobs of the loop.

use std::time::Duration;

use serde::Serialize;

use crate::verify::Thresholds;

/// The knobs of the loop.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// The most actions one reply may plan.
    pub max_actions: usize,
    /// The most actions that go out without a check of the screen between them.
    pub unchecked_actions: usize,
    /// How many steps in a row the screen may stay the same before the run ends as stuck.
    pub max_stale: u32,
    /// How many model steps in a row may end with the same action failing before the
    /// run ends as stuck. 0 turns the check off.
    pub max_failed_steps: u32,
    /// The most actions that run before the screen is checked, when a decision model is wired
    /// in (`Agent::with_decider`). 0 turns the checks off.
    pub chunk_actions: usize,
    /// What a checked screen must show for the plan to go on, and when to wait for the page
    /// instead.
    pub checkpoint: Thresholds,
    /// How long one wait for a loading page is.
    pub load_wait: Duration,
    /// How many times the run may flip a tick, or type the same text, on one control before the
    /// model is told it goes round in circles, and before the run ends for it (`progress.rs`);
    /// 0 turns either off.
    pub repeat_warn: u32,
    pub repeat_stop: u32,
    /// How many looks in a row may show a page the decision model says is still loading (or blank) before the
    /// model is told so (`Agent::page_loading`); each is waited out with no model call, for `hollow_wait_ms`
    /// times the number of the wait, at most `hollow_wait_max_ms`.
    pub hollow_waits: u32,
    pub hollow_wait_ms: u64,
    pub hollow_wait_max_ms: u64,
    /// The longest a look waits for the reviews of the last plan's zones that are still running;
    /// what has not come back by then is picked up at the look after.
    pub review_wait: Duration,
    /// How many of the newest turns keep their screenshots in the history.
    pub keep_images: usize,
    /// How many of the newest turns stay in full when the history is compacted.
    pub keep_turns: usize,
    /// The token budget the history is compacted to stay under.
    pub history_tokens: usize,
    /// How far below the budget a compaction folds, as a fraction of it. A fold that stopped just
    /// under the budget would be followed by another at the next step, and each fold changes the
    /// start of the prompt and with it what the provider has cached.
    pub history_headroom: f64,
    /// Whether a fold has a model write a handoff summary of what it folds away (`summary.rs`),
    /// instead of keeping one line a turn.
    pub summary_fold: bool,
    /// The share of the budget at which the summary of the turns a fold will take is begun, on
    /// a thread of its own, so it is ready when the fold comes.
    pub summary_ahead: f64,
    /// How many times a "done" the screen does not confirm is sent back to the model before the
    /// run is reported as one that could not confirm; negative accepts every "done".
    pub done_passes: i32,
    /// How sure the checker must be that the screen shows the task done (a probability).
    pub done_confirm: f64,
    /// How many times a stop for the person is sent back, to finish everything that does not
    /// need them first; 0 accepts every stop at once.
    pub stop_passes: u32,
    /// How sure the decision model must be that a field the model read as empty is one only the
    /// person can fill (a probability) for a stop to stand with it empty.
    pub person_field: f64,
    /// How sure the decision model must be that a check the person must pass by hand is on
    /// screen for a stop with reason captcha to stand; below it the stop is sent back once, to
    /// press the button that sends the page first. 0 takes the model's word.
    pub captcha_confirm: f64,
    /// Whether the screen is checked on a thread of its own while the next batch of a plan runs,
    /// when that batch does nothing that cannot be taken back (`verify::defer_check`). Off, every
    /// check is waited for before the next batch goes out.
    pub defer_checks: bool,
    /// Whether a page the person has had filled before, seen again in the same state, is planned from the plan
    /// that carried it on (`plans.rs`) and not by the driving model. Off, every page is planned by the model.
    pub replay: bool,
    /// Whether the run waits for the person to answer a question for a detail of theirs (`Question::about`)
    /// instead of ending for it, and holds the click that would leave the page it was asked on: on when someone
    /// is there to answer (the app's chat, `--answer-wait`); off for the bench and the command line, where a
    /// stop for a missing detail ends the run as it always did.
    pub answer_waits: bool,
    /// The time given for the whole task, when it has one (the bench passes its limit, `--budget`; the app's missions have none unless
    /// the person sets one). The model is told when part of it is used (`budget_converge_at`, `budget_last_at`, as shares of it), and
    /// at `budget_end_at` the run ends with the model's best-supported answer, so that no answer it had is lost to a clock it could not see.
    pub budget: Option<Duration>,
    pub budget_converge_at: f64,
    pub budget_last_at: f64,
    pub budget_end_at: f64,
    /// The most a run may spend on its model calls, in dollars, when it has a limit (`limits.rs`): the model is told once
    /// `spend_last_at` of it is spent, and when all of it is, the run ends with the model's best-supported answer. It always leaves
    /// room for the steps the run may take (`Persistence::max_steps`) at what its driving model costs: whoever has a dear model
    /// drive chose its price, and what the limit is for is what a run spends beside it.
    pub cost_limit: Option<f64>,
    /// The most tokens a run may use, sent and answered, when it has a limit; it ends as `cost_limit` ends it.
    pub token_limit: Option<u64>,
    pub spend_last_at: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            max_actions: 64,
            unchecked_actions: 6,
            max_stale: 6,
            max_failed_steps: 3,
            chunk_actions: 6,
            checkpoint: Thresholds::default(),
            load_wait: Duration::from_secs(1),
            repeat_warn: 3,
            repeat_stop: 5,
            hollow_waits: 6,
            hollow_wait_ms: 500,
            hollow_wait_max_ms: 3_000,
            review_wait: Duration::from_secs(6),
            keep_images: 0,
            keep_turns: 8,
            history_tokens: 30_000,
            history_headroom: 0.5,
            summary_fold: true,
            summary_ahead: 0.85,
            done_passes: 2,
            done_confirm: 0.7,
            stop_passes: 2,
            person_field: 0.5,
            captcha_confirm: 0.7,
            defer_checks: true,
            replay: true,
            answer_waits: false,
            budget: None,
            budget_converge_at: 0.5,
            budget_last_at: 0.8,
            budget_end_at: 0.92,
            cost_limit: None,
            token_limit: None,
            spend_last_at: 0.8,
        }
    }
}

impl Config {
    /// The most actions one reply may plan: `max_actions` when the screen is checked between
    /// batches, else no more than go out without a check.
    pub fn plan_limit(&self, checks: bool) -> usize {
        if checks { self.max_actions } else { self.max_actions.min(self.unchecked_actions) }
    }
}
