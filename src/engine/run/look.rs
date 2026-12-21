use super::*;

pub(super) struct PreparedLook {
    pub(super) sig: change::Signature,
    pub(super) results: Vec<ActionResult>,
    pub(super) stale: u32,
    pub(super) failure: Option<FailedAttempt>,
    pub(super) streak: u32,
    pub(super) uneasy: bool,
    pub(super) hollow_told: bool,
    pub(super) undrawn_told: Option<observe::PageLoad>,
    pub(super) undrawn_seen: Option<observe::PageLoad>,
}

pub(super) enum LookOutcome {
    Reply(Box<Step>),
    Ready(PreparedLook),
}

impl Agent {
    pub(super) fn prepare_look(&self, s: &mut Session, obs: &mut Observation) -> Result<LookOutcome, StepError> {
        s.touch();
        if s.finished {
            return Err(StepError::SessionOver);
        }
        s.seq += 1;
        s.step_started = SystemTime::now();
        if !obs.viewport.has_size() {
            return Err(self.refuse(s, obs, "the viewport has no size".to_string()));
        }
        let (sig, width, height) = match look_signature(obs, s.task.dom_mode()) {
            Ok(read) => read,
            Err(why) => return Err(self.refuse(s, obs, why)),
        };
        // The model measures coordinates in the image it is shown. If the image is not the size
        // the viewport says, every point it gives would land somewhere else on the page.
        if width.abs_diff(obs.viewport.width) > change::SIZE_TOLERANCE || height.abs_diff(obs.viewport.height) > change::SIZE_TOLERANCE {
            let why = format!("the screenshot is {width}x{height} pixels but the viewport says {}x{}", obs.viewport.width, obs.viewport.height);
            return Err(self.refuse(s, obs, why));
        }
        s.viewport = obs.viewport;
        if crate::recipes::site_of(&s.home).is_empty() {
            s.home = obs.url.clone();
        }
        // The controls that have twins on the page are told from them in the map the model reads,
        // and the map is kept to find again what a plan names.
        if let Some(page) = obs.page.as_mut() {
            page.annotate();
        }
        s.page = obs.page.clone();
        s.see_page(&obs.url);
        let tab = obs.tab_here();
        if s.last_tab != tab {
            s.last_tab = tab;
            s.last_signature = None;
            s.stale = 0;
        }
        // The map of each tab the run looks at is kept, to look an answer's lines up in a tab it has left.
        s.see_tab(obs);
        s.keep_page_seen(obs);
        // The plan the run carried out is followed to what it did to the page (`plans.rs`).
        self.settle_plan_origin(s, obs.page.as_ref());
        s.cover.see(&obs.url, &obs.viewport);
        s.forget_settled_if_stale(obs);
        s.check_settled(obs.viewport.scroll_y, obs.viewport.height, &sig);
        s.see_survey(obs);
        // The actions the browser held back because the page changed its structure under the batch
        // did not fail, and did not run: they are taken apart from what the others did.
        let held: Vec<ActionResult> = {
            let (held, ran): (Vec<ActionResult>, Vec<ActionResult>) = std::mem::take(&mut obs.results).into_iter().partition(|result| result.held);
            obs.results = ran;
            held
        };
        // They are not lost to whatever comes first: the plan keeps them at its front.
        self.requeue_held(s, &held);
        // The photos of the zones the plan just filled are reviewed on the side, and the reviews
        // that ended are taken in: what they found wrong is told to the model.
        for shot in review::accept_zone_shots(obs) {
            self.start_review(s, shot);
        }
        self.collect_reviews(s);
        // The check of the batch before, made while this one ran, is taken in: a "no" ends the plan here.
        self.settle_check(s);
        // So is the check of what the model said it saw on its last look, made against that page's text: what it found is a note.
        self.settle_audit(s);
        // So is the check of the milestone the model last said was done: one the page does not show done is "now" again.
        if let Some(note) = self.settle_stage(s, crate::milestones::STAGE_LOOK_WAIT, false) {
            self.abandon(s, "The milestone you reported done is not shown done on the page, so the rest of your plan did not run.");
            s.notes.push(note);
        }
        // And a new plan of the milestones, once it has come: waited for, at most 6 s, at the look after a stage failed.
        self.settle_replan(s);
        // A click that reached no control: the model is told where it clicked and how to aim, and
        // the field goes to the survey that follows.
        let unreached = focus::unreached_notes(&obs.results, &s.by_id);
        s.notes.extend(unreached);
        s.note_unreached_fields(&obs.results);
        // A paste is found on the page by the harness itself: where it begins and ends, and whether all of it shows (`act::pasted`).
        let pasted = crate::act::pasted::check(&mut obs.results, &s.by_id, obs.page.as_ref());
        s.notes.extend(pasted);
        // What happened to every action sent since the model last looked, which may be several
        // batches of one plan. Whether the click that sends the page went through, and whether
        // the page then refused it, is read before anything else is decided.
        let results: Vec<ActionResult> = s.carried.iter().cloned().chain(obs.results.iter().cloned()).collect();
        s.record_action_resources(&obs.results);
        s.note_commit_results(&obs.results);
        s.ask_session_writes(&obs.results);
        s.keep_script_answers(&obs.results);
        s.note_recipes(&obs.results, &crate::recipes::site_of(&obs.url), &trace::rfc3339(SystemTime::now())[..10]);
        s.note_filled(&obs.results, obs);
        self.note_refused_send(s, obs);
        // A skill that found no login for its site: the person is asked to sign in, and none of the site's pages is opened to
        // check (`sign_in.rs`).
        if let Some(skill) = crate::skillset::sign_in::heard_in(&obs.results)
            && let Some(step) = self.ask_sign_in(s, obs, skill)
        {
            return Ok(LookOutcome::Reply(Box::new(step)));
        }
        // A control the run keeps changing: told to the model once, with the screen, and the run
        // ends when it goes on.
        for trip in s.note_progress(&obs.results, self.config.repeat_warn, self.config.repeat_stop) {
            match trip {
                progress::Trip::Warn { label, times, history } => {
                    s.notes.push(progress::warning(&label, times, &history));
                    if s.task.hybrid() {
                        s.picture_due = Some(format!("{label} was changed {times} times"));
                    }
                    // The next step is planned by the stronger model, when there is one.
                    s.escalate_next = self.escalation.is_some();
                }
                progress::Trip::Stop { label, times, history } => {
                    return Ok(LookOutcome::Reply(Box::new(self.end_run(
                        s,
                        obs,
                        0,
                        Status::Stuck,
                        format!("The run changed {label} {times} times and it would not settle ({history})."),
                        StopInfo {
                            reason: StopReason::NoProgress,
                            problem: format!("The run kept changing {label} and the page would not settle on it: {history}."),
                            action: "Set that control yourself on the page, then let the run go on.".to_string(),
                        },
                    ))));
                }
            }
        }
        // A run that waits for the person's answer to a question for a detail of theirs goes on only when
        // something came from them: the answer, or any message, which the model reads with this look. When the
        // runner says nothing came in time, the run ends as the model asked to when it had nothing else left.
        // A run that waits for the person's own hand on the page goes on once the page moved on from what was handed over
        // (`hand_done`), or a message came; the model is told the person worked on the page meanwhile.
        if let Some(mut waiting) = s.awaiting.clone() {
            if !s.inbox.is_empty() {
                s.awaiting = None;
                s.wait_over = false;
                if waiting.hand {
                    s.notes.push(handed_note(&waiting.stop));
                    s.forget_plan();
                }
            } else if s.wait_over {
                return Ok(LookOutcome::Reply(Box::new(self.end_waiting(s, obs, waiting))));
            } else if waiting.hand {
                if !self.hand_done(s, obs, &sig, &mut waiting) {
                    let step = Step { status: Status::Working, message: s.message.clone(), number: s.step, usage: s.usage, hand: Some(waiting.stop.clone()), ..Default::default() };
                    s.awaiting = Some(waiting);
                    return Ok(LookOutcome::Reply(Box::new(self.step_without_model(s, obs, s.stale, step, trace::SOURCE_ANSWER))));
                }
                s.awaiting = None;
                s.notes.push(handed_note(&waiting.stop));
                s.forget_plan();
            } else {
                let step = Step { status: Status::Working, message: s.message.clone(), number: s.step, usage: s.usage, awaiting: Some(waiting.question), ..Default::default() };
                return Ok(LookOutcome::Reply(Box::new(self.step_without_model(s, obs, s.stale, step, trace::SOURCE_ANSWER))));
            }
        }
        // The time given for the task, when it has one: the model is told as it runs down, and at the end the run gives the best-supported
        // answer it has, not none.
        if let Some(budget) = self.config.budget.filter(|budget| !budget.is_zero()) {
            let used = s.created.elapsed().unwrap_or_default().as_secs_f64() / budget.as_secs_f64();
            if used >= self.config.budget_end_at {
                self.log_event(s, "deadline", serde_json::json!({"used": used, "ended": true}));
                return Ok(LookOutcome::Reply(Box::new(self.end_run(
                    s,
                    obs,
                    0,
                    Status::Stuck,
                    format!("The time given for this task ({} s) was used up.", budget.as_secs()),
                    StopInfo {
                        reason: StopReason::TimeLimit,
                        problem: format!("The {} seconds given for this task ran out, so the run stopped with the best answer it had.", budget.as_secs()),
                        action: "Let the run go on with more time, or finish the rest yourself.".to_string(),
                    },
                ))));
            }
            if used >= self.config.budget_last_at && !s.time_told_last {
                s.time_told_last = true;
                self.log_event(s, "deadline", serde_json::json!({"used": used, "told": "last"}));
                s.notes.push(format!(
                    "Little time is left for this task (about {:.0} s of {} s). Finish now: read the answer from what you already have, report \"done\" with it, and say in the answer what you could not confirm. An answer given in time is worth more than a better one that comes too late.",
                    (budget.as_secs_f64() * (1.0 - used)).max(0.0),
                    budget.as_secs()
                ));
            } else if used >= self.config.budget_converge_at && !s.time_told_half {
                s.time_told_half = true;
                self.log_event(s, "deadline", serde_json::json!({"used": used, "told": "half"}));
                s.notes.push(format!(
                    "About half of the {} s given for this task is used. Begin to converge: stop widening the search for what is already supported, pick the strongest candidate, and check it.",
                    budget.as_secs()
                ));
            }
        }
        if s.at_step_limit() {
            return Ok(LookOutcome::Reply(Box::new(self.end_run(
                s,
                obs,
                0,
                Status::Stuck,
                format!("The run reached its limit of {} steps.", s.step_limit),
                StopInfo {
                    reason: StopReason::StepLimit,
                    problem: format!("This task took more than {} steps, so the run stopped.", s.step_limit),
                    action: "Finish the rest yourself, or let the run go on with more steps.".to_string(),
                },
            ))));
        }
        if let Some(step) = self.verification_step(s, obs) {
            return Ok(LookOutcome::Reply(Box::new(step)));
        }
        // A page that has drawn nothing never gets here while it can still come: the browser holds the look until it draws (`PageLoad`).
        // The browser knows that of its own work, so nothing on the page is counted, and the finished page that a count once held
        // for six waits has drawn, and is not held. One that comes here undrawn came to nothing, or to something the browser's
        // word does not cover: the decision model looks at the picture. A blank one is loaded once more with no model call, when the
        // browser had finished with it; then the model is told, with the browser's reason.
        //
        // A page that is still loading is waited for here, not shown to the model, which took such a page for one that had no form to
        // show and went back to the address it came from. The decision model says whether it is (`Agent::page_loading`), looking at the
        // page as a person would: nothing on it is counted (a count of the words and controls outside a page's header called a finished
        // search page, whose form sits in its header, a page still loading, and waited for it six times). It is asked at the looks the
        // model is to answer; a look a check of the plan waits to judge is judged by that check, which asks it too. A page that stays so is
        // told to the model, with a picture, once the waits run out. A page it cannot be asked about is the model's to look at.
        let mut hollow_told = false;
        // Whether a note of this look says something went wrong that the model is to read before anything else (a page that looks
        // unfinished, an error the site reports, a picture to look at closely): a step with such a note is never answered by a replay.
        let uneasy = false;
        // The browser's own blank page (before the run has gone anywhere) is not a page that is loading: nothing comes by waiting, and
        // the model is shown it at once, to go to an address.
        let blank = obs.url.is_empty() || obs.url.starts_with("about:");
        if let Some(load) = obs.load.as_ref().filter(|load| load.held_ms > 0 || !load.drawn) {
            self.log_stream(
                s,
                crate::ask::STREAM_LOADS,
                serde_json::json!({"tab": obs.tab_here(), "url": obs.url, "drawn": load.drawn, "heldMs": load.held_ms, "open": load.open, "idle": load.idle, "stalled": load.stalled, "why": load.why, "stages": load.stages}),
            );
        }
        let undrawn = obs.load.clone().filter(|load| !load.drawn && !blank && s.seen_drawn.as_deref() != Some(obs.url.as_str()));
        let mut undrawn_told = None;
        let mut undrawn_seen = None;
        let no_map = crate::page::PageMap::default();
        // In DOM mode (with no picture of the screen) a page with no map at all is a page the browser has not drawn yet (a store page that builds itself after it loads: a run
        // was ended for one, with the page drawn a moment later): it is waited for like a page the decision model says is loading, whatever
        // it says, since a run in this mode can do nothing with a page it cannot read. The waits are the ones of a page that is loading; when
        // they run out the model is told (`model_step`).
        let unmapped = s.task.dom_mode() && !s.task.hybrid() && !blank && obs.page.as_ref().is_none_or(|page| page.mapped() == 0);
        if let Some(page) = obs.page.as_ref().or((undrawn.is_some() || unmapped).then_some(&no_map)) {
            let asked = !blank && s.inbox.is_empty() && (s.verify.is_empty() || undrawn.is_some());
            // A look after a step that did nothing to the page (a connected tool, a wait, a read of it or of pages out of sight, a script
            // with no tab, or nothing), of the tab and address last found loaded, is not asked again: nothing began to load it. A run
            // that worked through a tool asked it 29 times of a page that never moved, each time before the model's call; one that
            // waited seventeen times on a settled page asked it seventeen times (2026-12-10).
            let here = (obs.tab_here(), obs.url.clone());
            let left_alone = results.iter().all(|result| {
                s.by_id.get(&result.id).is_some_and(|action| matches!(action.kind, Kind::Wait { .. } | Kind::Read | Kind::ReadPages { .. } | Kind::Search { .. } | Kind::ReadDocument { .. } | Kind::Eval { .. }))
            });
            let quiet = left_alone && undrawn.is_none() && s.loaded_look.as_ref() == Some(&here);
            let local = asked && s.task.dom_mode() && undrawn.is_none() && self.checks_on(s);
            let shell = local && s.hollow_waits < 4 && forms::shell(page);
            let loading = if unmapped || shell {
                Some(true)
            } else if quiet || (local && forms::ready(obs, page)) {
                Some(false)
            } else if asked {
                self.page_loading(s, obs, page)
            } else {
                None
            };
            s.loaded_look = (loading == Some(false)).then_some(here);
            if let Some(load) = undrawn.as_ref().filter(|_| loading != Some(false)) {
                // A page that came to nothing is loaded once more, when the decision model sees it blank and the browser had nothing left
                // to do for it. By its address, as a person would: a page that came from a form is not sent again.
                if loading == Some(true) && load.stalled && s.loaded_again.as_deref() != Some(obs.url.as_str()) {
                    s.loaded_again = Some(obs.url.clone());
                    // What this look says (that a page opened this tab, say) is for the look the model answers.
                    s.notes.extend(obs.notes.iter().cloned());
                    s.carried = results.clone();
                    s.last_plan_read_only = false;
                    s.last_plan_sent_back = false;
                    let again = Action::new(format!("s{}h0", s.step), Kind::Navigate { url: obs.url.clone() });
                    let step = Step { status: Status::Working, message: s.message.clone(), actions: vec![again], number: s.step, usage: s.usage, ..Default::default() };
                    return Ok(LookOutcome::Reply(Box::new(self.step_without_model(s, obs, s.stale, step, trace::SOURCE_LOAD))));
                }
                undrawn_told = Some(load.clone());
            } else if loading != Some(true) {
                if let Some(load) = undrawn.as_ref() {
                    s.seen_drawn = Some(obs.url.clone());
                    undrawn_seen = Some(load.clone());
                }
                s.hollow_waits = 0;
                s.hollow_told = false;
            } else if s.hollow_waits < self.config.hollow_waits {
                s.hollow_waits += 1;
                let ms = (self.config.hollow_wait_ms * s.hollow_waits as u64).min(self.config.hollow_wait_max_ms);
                let ms = if shell { ms.min(250) } else { ms };
                self.log_stream(s, crate::ask::STREAM_STALLS, serde_json::json!({"kind": "loading_wait", "local":shell, "ms": ms, "wait": s.hollow_waits}));
                s.carried = results.clone();
                s.last_plan_read_only = false;
                s.last_plan_sent_back = false;
                let wait = Action::new(format!("s{}h{}", s.step, s.hollow_waits), Kind::Wait { ms });
                let step = Step { status: Status::Working, message: s.message.clone(), actions: vec![wait], number: s.step, usage: s.usage, ..Default::default() };
                return Ok(LookOutcome::Reply(Box::new(self.step_without_model(s, obs, s.stale, step, trace::SOURCE_LOAD))));
            } else {
                hollow_told = true;
                s.hollow_told = true;
            }
        }
        // A page that did not move after actions is evidence the model needs, and a run that
        // never moves is not worth more model calls. A survey scrolls the page and comes back:
        // the same screen again is expected, not a stall; so is the page after actions that
        // only read it.
        // The state of this look's picture, in a log of its own: whether it may be live (the page visible, focused, ticking), and whether it is
        // the same as the picture before after actions that should have changed it.
        self.log_stream(
            s,
            crate::ask::STREAM_FRAMES,
            serde_json::json!({
                "tab": obs.tab_here(),
                "tabs": obs.tabs.len(),
                "pictureBytes": obs.screenshot.len() * 3 / 4,
                "frame": obs.frame,
                "sameAsPrev": s.step > 0 && change::unchanged(&sig, s.last_signature.as_deref().unwrap_or(&[])),
                "actionsBetween": obs.results.len(),
                "screenIndependent": s.last_plan_read_only, "staleBefore": s.stale,
            }),
        );
        let mut stale = 0;
        if s.step > 0 && obs.survey.is_empty() && !s.last_plan_read_only && change::unchanged(&sig, s.last_signature.as_deref().unwrap_or(&[])) {
            // The look after a reply the gate sent back (a pause in place of its plan) is the harness's, not a step of
            // the run's: it keeps the count as it was. A run of 2026-10-29 asked to stop four times, was sent back each
            // time with a pause, and was ended for a page that did not change, with no answer.
            stale = if s.last_plan_sent_back { s.stale } else { s.stale + 1 };
        }
        if stale >= self.config.max_stale {
            return Ok(LookOutcome::Reply(Box::new(self.end_run(
                s,
                obs,
                stale,
                Status::Stuck,
                format!("The page did not change for {stale} steps in a row."),
                StopInfo {
                    reason: StopReason::NoChange,
                    problem: "The page stopped responding to the run's clicks and typing.".to_string(),
                    action: "Check the page for anything in the way, then let the run go on.".to_string(),
                },
            ))));
        }
        // The person wrote: a plan running without the model stops here, so the model can change
        // course with their words in front of it.
        if !s.inbox.is_empty() && !s.verify.is_empty() {
            self.abandon(s, "The person wrote to you meanwhile, so the rest of your plan did not run; read their message below.");
        }
        // What the browser held back goes on here, found again on this look, with no model call: the
        // batch it belonged to is not done, and its check is not asked of it yet.
        if s.continuation
            && let Some(step) = self.resume_unchecked(s, obs, &results)
        {
            s.stale = 0;
            s.last_signature = Some(sig.clone());
            return Ok(LookOutcome::Reply(Box::new(self.step_without_model(s, obs, 0, step, trace::SOURCE_HELD))));
        }
        // The model's plan may go on without it: when the checker confirms the screen after a
        // batch, the next batch goes out here and the model is not asked.
        if let Some(step) = self.continue_plan(s, obs, &results, &sig, stale) {
            return Ok(LookOutcome::Reply(Box::new(self.step_without_model(s, obs, stale, step, trace::SOURCE_CHECK))));
        }
        // A plan refused whole, the same way, step after step, is a loop the model cannot see out
        // of: the page changes a little each time (a list opens, a cursor moves), so the
        // unchanged-screen count above never trips. The run ends before the model plans it again.
        // A page that goes back to how it looked two looks before, look after look, is a loop the model cannot see from
        // inside it: each step reads sensibly (open the list, close the list). It is told once this has happened a few
        // times, and the run ends when it goes on.
        if s.step > 0 && obs.survey.is_empty() && !s.last_plan_read_only && stale == 0 {
            let earlier = &s.recent_signatures;
            let n = earlier.len();
            if n >= 2 && change::unchanged(&sig, &earlier[n - 2]) && !change::unchanged(&sig, &earlier[n - 1]) {
                s.returns += 1;
            } else if !earlier.iter().any(|before| change::unchanged(&sig, before)) {
                s.returns = 0;
                s.returns_told = false;
            }
        }
        let repetitions = s.track_evals(&obs.results);
        if self.config.repeat_stop > 0 && repetitions >= self.config.repeat_stop {
            return Ok(LookOutcome::Reply(Box::new(self.end_run(s, obs, stale, Status::Stuck,
                format!("The same script returned the same result {repetitions} times."), StopInfo {
                    reason: StopReason::NoProgress,
                    problem: "Repeated scripts returned identical results.".into(),
                    action: "Inspect the script result before retrying.".into(),
                }))));
        }
        // The same tool call asked for again and again gets the same answer each time: a loop the model cannot see out of.
        if self.config.repeat_stop > 0 && s.tool_repeats >= self.config.repeat_stop {
            let times = s.tool_repeats;
            return Ok(LookOutcome::Reply(Box::new(self.end_run(
                s,
                obs,
                stale,
                Status::Stuck,
                format!("The same tool call was asked for {times} times in a row."),
                StopInfo {
                    reason: StopReason::NoProgress,
                    problem: format!("The run asked a connected tool the same thing {times} times and got the same answer each time."),
                    action: "Look at what the tool answered, then tell the run what to ask instead, or do that part yourself.".to_string(),
                },
            ))));
        }
        // A tool withdrawn after it failed, asked for again and again in spite of the notes that say what to do instead: the run is
        // ended before it asks a sixth time (`tools::health`).
        if self.config.repeat_stop > 0 && s.tool_health.refused >= self.config.repeat_stop {
            let times = s.tool_health.refused;
            return Ok(LookOutcome::Reply(Box::new(self.end_run(
                s,
                obs,
                stale,
                Status::Stuck,
                format!("A tool that was withdrawn was asked for {times} times."),
                StopInfo {
                    reason: StopReason::NoProgress,
                    problem: format!("The run asked {times} times for a connected tool that had failed and was withdrawn, and was told each time to reach the same end through the site's pages."),
                    action: "Do that part on the site's pages yourself, or tell the run to go on without the tool, then let the run go on.".to_string(),
                },
            ))));
        }
        if self.config.repeat_stop > 0 && s.returns >= self.config.repeat_stop {
            let times = s.returns;
            return Ok(LookOutcome::Reply(Box::new(self.end_run(
                s,
                obs,
                stale,
                Status::Stuck,
                format!("The page went back to how it looked two looks before {times} times."),
                StopInfo {
                    reason: StopReason::NoProgress,
                    problem: format!("The run went back and forth between the same screens {times} times: what it did in one step was undone in the next."),
                    action: "Do that part on the page yourself, then let the run go on.".to_string(),
                },
            ))));
        }
        if self.config.repeat_warn > 0 && s.returns >= self.config.repeat_warn && !s.returns_told {
            s.returns_told = true;
            s.notes.push(progress::going_back(s.returns));
            // The next step is planned by the stronger model, when there is one.
            s.escalate_next = self.escalation.is_some();
        }
        let failure = failed_attempt(s, obs, &results);
        let streak = if failure.is_none() {
            0
        } else if failure == s.last_failure {
            s.failed_streak + 1
        } else {
            1
        };
        if let Some(failure) = &failure
            && self.config.max_failed_steps > 0 && streak >= self.config.max_failed_steps
        {
            let error = &failure.error;
            return Ok(LookOutcome::Reply(Box::new(self.end_run(
                s,
                obs,
                stale,
                Status::Stuck,
                format!("The same action failed {streak} steps in a row: {error}"),
                StopInfo {
                    reason: StopReason::RepeatedFailure,
                    problem: format!("The run tried the same step {streak} times and the page would not take it: {error}"),
                    action: "Do that part on the page yourself, then let the run go on.".to_string(),
                },
            ))));
        }
        if streak > 0 {
            s.notes.push("An action failed. Use the live result and current view to change approach. Retry that action only after a relevant change. If this part remains blocked, continue any independent work and record the problem in the requested destination before ending when that is possible.".to_owned());
            if streak >= 2 {
                s.escalate_next = self.escalation.is_some();
            }
        }
        Ok(LookOutcome::Ready(PreparedLook {
            sig, results, stale, failure, streak, uneasy, hollow_told, undrawn_told, undrawn_seen,
        }))
    }
}
