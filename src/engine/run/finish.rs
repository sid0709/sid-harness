use super::planners::{Failure, Planner};
use super::*;

impl Agent {
    /// Answers a look without calling the model (a plan going on, a wait for a page to fill): the
    /// step is recorded in the trace as made by `source`, and the look is kept for the next.
    pub(crate) fn step_without_model(&self, s: &mut Session, obs: &Observation, stale: u32, step: Step, source: &str) -> Step {
        let mut entry = entry_for(s, obs, stale);
        entry.step = s.step;
        entry.source = source.to_string();
        entry.check = s.last_check.take();
        entry.status = step.status;
        entry.message = step.message.clone();
        entry.dropped = step.dropped.clone();
        entry.usage = s.usage;
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &step.actions, Vec::new());
        s.remember_look(obs, obs.page.as_ref().filter(|_| s.task.dom_mode()).map(|page| page.text(&obs.viewport)));
        step
    }

    /// Refuses a look the harness cannot read, and says so in the trace.
    pub(super) fn refuse(&self, s: &mut Session, obs: &Observation, why: String) -> StepError {
        let mut entry = entry_for(s, obs, 0);
        entry.error = format!("bad observation: {why}");
        self.record(s, entry, &obs.screenshot, &[], obs.page.as_ref(), &[], Vec::new());
        StepError::BadObservation(why)
    }

    /// Records a step the model did not answer: the calls made and why it failed.
    pub(super) fn fail(&self, s: &mut Session, obs: &Observation, stale: u32, error: String, calls: Vec<ModelCall>) {
        let mut entry = entry_for(s, obs, stale);
        entry.error = error;
        entry.usage = s.usage;
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &[], calls);
    }

    /// Ends the run with no actions: the person is told why and what they can do, and the trace
    /// why the harness gave up. The model has its last word first (`closing_answer`).
    pub(super) fn end_run(&self, s: &mut Session, obs: &Observation, stale: u32, status: Status, message: String, stop: StopInfo) -> Step {
        let (closing, calls) = self.closing_answer(s, obs, stale, &message);
        s.finished = true;
        s.stopped_for = message.clone();
        let mut entry = entry_for(s, obs, stale);
        entry.status = status;
        entry.message = message.clone();
        entry.stop = Some(stop.clone());
        entry.answer = closing.clone();
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &[], calls);
        // Without a last word (the model could not be asked, or gave none), what the run found so far is its memo: a
        // finding it already had (a name confirmed, a figure read) is not lost with it.
        // An answer the model gave that the end check sent back is not lost to the clock: it is the best-supported one there is.
        let held = s.held_answer.clone().filter(|held| !held.trim().is_empty());
        let answer = closing.or(held).or_else(|| {
            let found = s.memo.trim();
            (!found.is_empty()).then(|| format!("What the run found so far, from its notes: {found}"))
        });
        Step { status, message, stop: Some(stop), number: s.step, usage: s.usage, answer, ..Default::default() }
    }

    /// Ends a run that waited for the person's answer to a question for a detail of theirs, when none came
    /// in time: as the model asked to when it had nothing else left, a stop for the missing detail with what
    /// it found so far. No model call: the model gave its last word when it stopped. The question stays
    /// open in the report, and an answer the person gives later goes on with the task.
    pub(super) fn end_waiting(&self, s: &mut Session, obs: &Observation, waiting: Awaiting) -> Step {
        s.awaiting = None;
        s.wait_over = false;
        s.finished = true;
        s.stopped_for = waiting.message.clone();
        let mut entry = entry_for(s, obs, s.stale);
        entry.source = trace::SOURCE_ANSWER.to_string();
        entry.status = Status::NeedPerson;
        entry.message = waiting.message.clone();
        entry.stop = Some(waiting.stop.clone());
        entry.answer = waiting.answer.clone();
        self.record(s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &[], Vec::new());
        Step { status: Status::NeedPerson, message: waiting.message, stop: Some(waiting.stop), number: s.step, usage: s.usage, answer: waiting.answer, ..Default::default() }
    }

    /// Whether the person's own hand the run waits for has done its work, from this look: the page left for another
    /// address, or its screen moved from the one handed over and settled, and the checker no longer sees it waiting
    /// for them (or there is no checker to ask). The first look of a wait is the screen handed over; a page the checker
    /// still sees waiting becomes the screen the wait compares with.
    pub(super) fn hand_done(&self, s: &mut Session, obs: &Observation, sig: &[u8], waiting: &mut Awaiting) -> bool {
        if waiting.stop.reason == StopReason::Captcha
            && let Some(check) = crate::skill::verification::detect(obs)
        {
            return !check.blocked();
        }
        // A wait the harness opened the page for (`sign_in.rs`) takes that page's address at its first look.
        if waiting.url.is_empty() {
            waiting.url = observe::without_fragment(&obs.url).to_string();
        }
        let Some(base) = waiting.base.clone() else {
            waiting.base = Some(sig.to_vec());
            waiting.last = Some(sig.to_vec());
            return false;
        };
        let settled = waiting.last.as_deref().is_some_and(|last| change::unchanged(sig, last));
        waiting.last = Some(sig.to_vec());
        if observe::without_fragment(&obs.url) != waiting.url {
            return true;
        }
        if change::unchanged(sig, &base) || !settled || !hand_may_ask(waiting) {
            return false;
        }
        waiting.asked += 1;
        waiting.asked_at = Some(Instant::now());
        match self.still_needed(s, obs, &waiting.stop) {
            Some(still) if still >= crate::gate::HAND_STILL_AT => {
                waiting.base = Some(sig.to_vec());
                false
            }
            _ => true,
        }
    }

    /// The run's last word, when the harness ends it (a page that stopped changing, a loop, the step limit): the model
    /// is asked once, with this look and a note that nothing it plans will be done, for its answer to the request from
    /// what the run found, the best-supported one with what is not confirmed when nothing settles it. A run ended so
    /// used to give its memo for an answer, which is notes on the way, not an answer. The run's status stays the
    /// harness's. Nothing comes
    /// back when the model could not be asked, or gave no answer; the calls go to the trace either way.
    pub(super) fn closing_answer(&self, s: &mut Session, obs: &Observation, stale: u32, why: &str) -> (Option<String>, Vec<ModelCall>) {
        let checks = self.checks_available();
        let dom = s.task.dom_mode();
        let hybrid = s.task.hybrid();
        let read = if dom { read_text(&obs.pages_read, None) } else { String::new() };
        let view_map = if dom { obs.page.as_ref().map(|page| page.text(&obs.viewport)) } else { None };
        let map = view_map.as_deref().map(|view| prompt::MapText { view, read: &read });
        let mut notes = s.notes.clone();
        notes.push(format!(
            "The run is ending now: {why} No action you plan will be carried out. This is your last reply: give the person your answer to their request from what the run has found (this page, the pages read out of sight, your notes). When it answers the request, write it in \"answer\" with the lines it was read from in \"source\". When nothing settles it, write in \"answer\" the best-supported answer you have, and say what is not confirmed. Plan no actions."
        ));
        let shown_now = format!("{}{}{}", s.milestones.text(false), crate::ledger::table(&s.ledger), s.refusal_line(obs));
        let text = prompt::observation_text(s.step + 1, s.step_limit, obs, &obs.results, &notes, &s.inbox, &s.memo, stale, map, &shown_now);
        let images = if !obs.screenshot.is_empty() && (!dom || hybrid) { vec![obs.screenshot.clone()] } else { Vec::new() };
        let system = prompt::system_prompt(&s.task, &s.profile, &self.config, checks) + &prompt::own_part(&s.task);
        let mut messages = vec![Message { role: Role::System, text: system.clone(), cache: true, ..Default::default() }];
        messages.extend(s.memory.history(self.config.keep_images));
        let end = messages.len() - 1;
        messages[end].cache = true;
        messages.push(Message { role: Role::User, text, images, cache: false });
        let schema = model::reply_schema_full(s.task.survey, checks, dom, hybrid, &s.profile.vault, s.task.tabs, !s.task.milestones.is_empty(), !s.task.skills.is_empty());
        let history_tokens = s.memory.budget_used(system.len() / 4);
        let driving = |made: &[recover::Call]| made.iter().map(|call| ModelCall::driving(call, history_tokens, self.config.history_tokens)).collect::<Vec<_>>();
        // The models are asked in the order of a step: the last word is not lost to a driving model that is down.
        let mut made = Vec::new();
        for planner in self.planners(s, false) {
            let answer = recover::ask(self.planner_model(planner), messages.clone(), REPLY_SCHEMA_NAME, schema.clone());
            if planner == Planner::Driving {
                self.driver_told(s, answer.is_ok());
            }
            match answer {
                Ok(answer) => {
                    s.usage.add(answer.usage);
                    made.extend(driving(&answer.calls));
                    let said = answer.reply.answer.as_deref().map(lookup::tidy).filter(|said| !said.is_empty());
                    return (said, made);
                }
                Err(error) => {
                    let (_, usage, calls) = Failure::of(error);
                    s.usage.add(usage);
                    made.extend(driving(&calls));
                }
            }
        }
        (None, made)
    }
}
