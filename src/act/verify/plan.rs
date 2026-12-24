use super::*;
use crate::act::fill;

impl Agent {
    /// Whether a checker is wired in at all: a decision model, and batches of a size. The prompt
    /// and the reply schema follow this for the whole run.
    pub(crate) fn checks_available(&self) -> bool {
        self.decider.is_some() && self.config.chunk_actions > 0
    }

    /// Whether this run's screen is checked between batches: a checker is wired in, and its checks do not rest after
    /// one that could not be made (`Session::checker_failed`).
    pub(crate) fn checks_on(&self, s: &Session) -> bool {
        self.checks_available() && !s.checker.rests(s.step)
    }

    /// Stores a new plan and returns the first batch to send. A batch the model put no check on
    /// ends the plan there: the model looks next. Without a checker a plan is cut to the few
    /// actions that are safe to send without looking.
    pub(crate) fn take_plan(&self, s: &mut Session, mut actions: Vec<Action>, mut dropped: Vec<String>) -> (Vec<Action>, Vec<String>) {
        // The calls that are to follow this plan stay.
        let calls = std::mem::take(&mut s.after_plan);
        s.forget_plan();
        s.after_plan = calls;
        s.load_waits = 0;
        s.reviewed.clear();
        s.planned = fill::count(&actions);
        s.by_id = actions.iter().map(|a| (a.id.clone(), a.clone())).collect();
        if actions.is_empty() {
            return (actions, dropped);
        }
        if actions.len() <= crate::model::MAX_READ_PAGES && actions.iter().all(|a|
            matches!(a.kind, Kind::Read) && a.check.is_empty() && a.commit == Commit::None) {
            s.plan_fresh = true;
            return self.send_batch(s, vec![Batch { actions, ..Default::default() }], dropped);
        }
        if !self.checks_on(s) {
            let limit = self.config.unchecked_actions;
            // A click that commits something does not go out behind actions nobody checks: with no
            // checker there is no one to see that the typing before it went in, so the model looks
            // first and plans the click.
            let commit_at = actions.iter().skip(1).position(|a| a.commit != Commit::None && a.entry.is_none()).map(|at| at + 1);
            if let Some(at) = commit_at {
                dropped.push(format!("{} not sent: a click that commits does not go out behind actions that have no check", prompt::count(fill::count(&actions[at..]), "action")));
                actions.truncate(at);
            }
            if limit > 0 && fill::count(&actions) > limit {
                dropped.push(format!("{} actions were not sent: only {limit} run without a check", fill::count(&actions) - limit));
                actions.truncate(fill::end_of(&actions, limit));
            }
            if fill::count(&actions) < s.planned {
                s.drop_calls(crate::tools::NOT_WHOLE);
            }
            if commit_at.is_some() {
                s.notes.push(format!(
                    "You planned {} actions: {} ran. The click that commits did not: it does not go out behind actions nobody checked, so look at the screen and plan it again.",
                    s.planned,
                    fill::count(&actions)
                ));
            }
            s.plan_fresh = true;
            return self.send_batch(s, vec![Batch { actions, ..Default::default() }], dropped);
        }
        let batches = action::split_plan_for_checks(actions, self.config.chunk_actions, true);
        s.plan_fresh = true;
        self.send_batch(s, batches, dropped)
    }

    /// Sends the first of the batches and keeps the rest only if the screen can be checked after
    /// it. The controls the batch names are first found on the map of the look it runs on (`anchor.rs`):
    /// the plan was made on a map that may have been redrawn since. One that cannot be found ends the
    /// batch before it, and the plan: the model is told which and looks.
    pub(crate) fn send_batch(&self, s: &mut Session, batches: Vec<Batch>, mut dropped: Vec<String>) -> (Vec<Action>, Vec<String>) {
        let mut batches = batches.into_iter();
        let Some(mut first) = batches.next() else { return (Vec::new(), dropped) };
        let mut rest: Vec<Batch> = batches.collect();
        let mut unbound: Option<String> = None;
        // The kind of the refusal and the control it was about, to tell the same refusal coming again from another one.
        let mut unbound_key = String::new();
        s.continuation = false;
        s.proof_needed = false;
        // A plan just made runs on the map it was made from: its numbers are exact there.
        let fresh = std::mem::take(&mut s.plan_fresh);
        loop {
            // With no map to bind to, a click named by words has no control to be sent to: it is not sent.
            let bound = match s.page.clone() {
                Some(page) if fresh => anchor::bind_exact(&mut first.actions, &page, &s.viewport),
                Some(page) => anchor::bind(&mut first.actions, &page, &s.viewport),
                None => match first.actions.iter().position(|action| action.deferred && action.entry.is_none()) {
                    Some(at) => Err(anchor::Unbound { at, why: "the look carried no page map to find the control on".to_string(), code: anchor::UnboundCode::NoMap, subject: String::new(), waits: false }),
                    None => Ok(()),
                },
            };
            if let Err(failed) = bound {
                let cut = first.actions.split_off(failed.at);
                if failed.waits && !first.actions.is_empty() {
                    // A click named by the model's words, for a control that the map does not have yet: what
                    // comes before it may bring it. The batch is cut there, and the rest, with the check the
                    // whole was to be judged by, goes on at the next look.
                    rest.insert(0, Batch { actions: cut, expect: std::mem::take(&mut first.expect), go_on: first.go_on });
                    first.go_on = true;
                } else {
                    for action in cut.iter().chain(rest.iter().flat_map(|batch| batch.actions.iter())) {
                        s.withheld.push(format!("{} ({}) not sent: {}", action.id, memory::describe(action), failed.why));
                    }
                    // The batch is not whole, so what it was to show at its end is not asked of it.
                    first.expect.clear();
                    rest.clear();
                    unbound_key = format!("{:?}|{}", failed.code, failed.subject);
                    unbound = Some(failed.why);
                }
            }
            // A click that would flip a box away from what the plan expects of it is not sent.
            if let Some(page) = &s.page {
                dropped.extend(anchor::drop_flips(&mut first.actions, page));
            }
            // A batch that held nothing but such clicks leaves the plan to its next one.
            if first.actions.is_empty() && unbound.is_none() && !rest.is_empty() {
                first = rest.remove(0);
                continue;
            }
            break;
        }
        let anchored = s.page.is_some();
        for (i, action) in first.actions.iter_mut().enumerate() {
            // The browser stops a batch when the page changes its structure under an action, so that
            // the ones after it are found again, not run on controls that were redrawn: only where
            // there is a map to find them on. A fill finds its controls on the page as it is.
            action.hold_on_change = i > 0 && anchored && action.entry.is_none();
            // A click that commits is given time to start its work before the page is waited for; a box ticked in a
            // fill that agrees to something sends nothing.
            action.commits = action.commit != Commit::None && action.entry.is_none();
            // Keys go out as the hand's platform presses them (`keys`).
            if let Kind::Key { keys } = &mut action.kind {
                *keys = crate::act::keys::for_hand(keys);
            }
            s.by_id.insert(action.id.clone(), action.clone());
        }
        s.sent += fill::count(&first.actions);
        s.parts += 1;
        if let Some(why) = &unbound {
            s.drop_calls(crate::tools::NOT_WHOLE);
            s.notes.push(format!("You planned {} actions: {} ran. {why}, so the rest of your plan did not run. Look at the page and plan it again.", s.planned, s.sent));
            // The same refusal, plan after plan, is a loop the model cannot see out of: it plans the same action
            // again. Said for what it is, with the ways out.
            let kind = std::mem::take(&mut unbound_key);
            if s.unbound_why == kind {
                s.unbound_times += 1;
            } else {
                s.unbound_why = kind;
                s.unbound_times = 1;
            }
            if s.unbound_times >= 2 {
                s.notes.push(format!(
                    "This is the {} time in a row that a plan of yours was cut short for the same reason. Planning the same action again will be refused the same way. Do something else: name the control by its label (a click with its \"label\", and \"in\" for the part of the page it is in), act on another control, or, when nothing else can be done, say what is in the way.",
                    ordinal(s.unbound_times)
                ));
            }
        } else if !first.actions.is_empty() {
            s.unbound_times = 0;
            s.unbound_why.clear();
        }
        // The reviews of the zones ask only about what went out: a field the plan types into
        // later is not one the photo of this batch can show.
        s.sent_actions.extend(first.actions.iter().cloned());
        s.expect = review::expectations_of(&s.sent_actions, s.plan_scroll_y);
        // A batch of actions the browser proves itself (a scroll it measured, a file control it read back, a dropdown that
        // shows its option) needs no check of the model's: the rest of the plan goes on at the next look, if every proof
        // that was to come came (`resume_unchecked`). Without this a scroll, an upload or a pick that the model put no
        // check on cost a whole look of the driving model, and the rest of its plan was lost.
        if !rest.is_empty() && first.expect.is_empty() && !first.go_on && action::batch_proves_itself(&first.actions) {
            first.go_on = true;
            s.proof_needed = first.actions.iter().any(Action::needs_proof);
        }
        // A batch the plan goes on after, with no check in between (it was cut before a click that waits
        // for a control), leaves the rest of the plan for the next look.
        s.continuation = first.go_on && !rest.is_empty();
        if s.continuation {
            s.resumed_unchecked = true;
        }
        if !rest.is_empty() && first.expect.is_empty() && !first.go_on {
            s.drop_calls(crate::tools::NOT_WHOLE);
            let skipped: usize = rest.iter().map(|batch| fill::count(&batch.actions)).sum();
            dropped.push(format!("{skipped} planned actions were not sent: the batch before them had no check, so the model looks first"));
            s.notes.push(format!(
                "You planned {} actions: {} ran. The rest did not run because the actions before them had no check; look at the screen and plan again.",
                s.planned, s.sent
            ));
            rest.clear();
        }
        s.plan = rest;
        s.verify = first.expect;
        (first.actions, dropped)
    }

    /// Drops the rest of the plan and tells the model why on its next look. Every action withheld
    /// is recorded, so a run's trace shows what never went out and why.
    pub(crate) fn abandon(&self, s: &mut Session, reason: &str) {
        // A kept plan that did not hold is counted against, and the page is not made from it again in this run.
        if let Some(origin) = s.plan_origin.take()
            && origin.replayed
        {
            self.plan_failed(s, origin);
        }
        s.drop_calls(crate::tools::NOT_WHOLE);
        let left = s.planned.saturating_sub(s.sent);
        for action in s.plan.iter().flat_map(|batch| batch.actions.iter()) {
            s.withheld.push(format!("{} ({}) not sent: {reason}", action.id, memory::describe(action)));
        }
        // A plan that did not go as expected is over.
        s.plan.clear();
        s.verify.clear();
        s.continuation = false;
        if s.planned == 0 {
            return;
        }
        s.notes.push(format!("You planned {} actions: {} ran, {left} did not. {reason}", s.planned, s.sent));
    }

    /// Keeps the rest of the plan for the model to resume or replace, and tells it what is kept.
    pub(crate) fn suspend(&self, s: &mut Session, reason: &str) {
        s.drop_calls(crate::tools::NOT_WHOLE);
        s.verify.clear();
        let kept: Vec<String> = s.plan.iter().flat_map(|batch| fill::phrases(&batch.actions, |action| format!("{} {}", action.id, memory::describe(action)))).collect();
        if kept.is_empty() {
            s.notes.push(format!("You planned {} actions: all ran. {reason}", s.planned));
            return;
        }
        s.notes.push(format!(
            "You planned {} actions: {} ran. {reason} The rest of your plan is kept, not run: {}. If the screen shows your plan still holds, answer with the single action {{\"act\": \"resume\"}} and they run as planned; otherwise plan afresh and they are dropped.",
            s.planned,
            s.sent,
            kept.join("; ")
        ));
    }

    /// Runs the next batch of the model's plan if the screen shows what the model expected,
    /// without calling the model. `None` means the model must look instead. `results` are the
    /// results of every action sent since the model last looked. Exact ordinary field batches and navigation
    /// can be proved locally. A screen the checker cannot confirm holds the plan back only
    /// where the next batch cannot be taken back.
    pub(crate) fn continue_plan(&self, s: &mut Session, obs: &Observation, results: &[ActionResult], sig: &Signature, stale: u32) -> Option<Step> {
        if s.verify.is_empty() || !self.checks_on(s) {
            return None;
        }
        let decider = self.decider_for(s)?;
        let expect = s.verify.clone();
        let failed = failed_results(s, &obs.results);
        if !failed.is_empty() {
            self.abandon(s, &format!("The last actions failed: {failed}."));
            return None;
        }
        let asked = say_check(&expect, obs);
        // A check in the harness's short form is asked even when the screen did not change: a focus ring or a few
        // typed characters move too few pixels to count.
        let short_form = Check::parse(&expect).is_some() || Check::parse_combined(&expect).is_some();
        let mut pictured = false;
        let mut deferred = false;
        let local_fields = fields::exact(s, obs, &expect);
        let outcome = if local_fields {
            s.last_check = Some(CheckTrace { expect: expect.clone(), matches: 1.0, outcome: Outcome::Continue.name().into(),
                reason: "the page confirmed every field value exactly".into(), ..Default::default() });
            Outcome::Continue
        } else if verified_navigation(s, obs, &expect) && !next_cannot_be_taken_back(&s.plan) {
            s.last_check = Some(CheckTrace { expect: expect.clone(), matches: 1.0, outcome: Outcome::Continue.name().to_string(), reason: "the browser confirmed the loaded page's exact address".into(), ..Default::default() });
            Outcome::Continue
        } else if asked.unaskable {
            // What a password box holds is shown by no map and no screen: nothing is asked.
            s.last_check = Some(CheckTrace { expect: expect.clone(), matches: 1.0, outcome: Outcome::Continue.name().to_string(), reason: "a password box shows nothing to be asked about".to_string(), ..Default::default() });
            Outcome::Continue
        } else if let Some(now) = self.defer_check(s, obs, results, &decider, &expect, &asked, stale) {
            deferred = true;
            now
        } else {
            // A page that is loading may look the same for a moment; anything else that did not
            // move is not what the model expected. Typing and keys are the exception: a few
            // characters in a field move too few pixels to register as a change, so the checker
            // is asked instead.
            if !short_form && stale > 0 && s.load_waits == 0 && !changed_little(s, &obs.results) {
                self.abandon(s, "The screen did not change after them, so it is not what you expected.");
                return None;
            }
            let started = std::time::SystemTime::now();
            let evidence = evidence_with(prompt::evidence_text(obs, results), &asked.reading);
            let map = if s.task.dom_mode() { obs.page.as_ref().map(|page| page.text(&obs.viewport)) } else { None };
            let looked = ask_screen(decider.as_ref(), &self.config.checkpoint, &obs.screenshot, map.as_deref(), &evidence, &asked.words, s.task.hybrid(), s.load_waits);
            s.pending_calls.push(ModelCall::decision(&format!("expected: {}", asked.words), looked.as_ref().map(|(_, verdicts, _)| verdicts), started));
            let (verdict, verdicts, seen) = match looked {
                Ok(looked) => looked,
                Err(err) => {
                    // A checker that fails is not worth asking again at once: its checks rest, and the model looks instead.
                    s.checker_failed();
                    s.last_check = Some(CheckTrace { expect, outcome: Outcome::Look(String::new()).name().to_string(), error: err.to_string(), ..Default::default() });
                    self.log_event(s, "checkpoint", serde_json::json!({"outcome": "model", "reason": "the checker could not be asked", "error": err.to_string()}));
                    self.abandon(s, "The screen could not be checked, so the rest of your plan did not run.");
                    return None;
                }
            };
            pictured = seen;
            s.checker.answered();
            s.usage.add(verdicts.usage);
            let outcome = judge(verdict, &self.config.checkpoint, s.load_waits);
            s.last_check = Some(CheckTrace {
                expect: expect.clone(),
                matches: verdict.matches,
                contradicted: verdict.contradicted,
                blocked: verdict.blocked,
                loading: verdict.loading,
                outcome: outcome.name().to_string(),
                reason: match &outcome {
                    Outcome::Look(reason) | Outcome::Unsure(reason) => reason.clone(),
                    Outcome::Continue if seen => "the page map did not settle it; the screen shows it".to_string(),
                    _ => String::new(),
                },
                model: verdicts.model.clone(),
                latency_ms: verdicts.latency.as_millis() as i64,
                error: String::new(),
            });
            outcome
        };
        self.log_event(
            s,
            "checkpoint",
            serde_json::json!({
                "outcome": outcome.name(),
                "reason": match &outcome { Outcome::Look(reason) | Outcome::Unsure(reason) => reason.clone(), _ => String::new() },
                "localFields": local_fields,
                "deferred": deferred,
                "picture": pictured,
                "check": crate::ask::clip(&asked.words, 200),
            }),
        );
        // A screen the checker could not confirm, with no contradiction in it, is no reason to stop a plan whose next
        // batch can be taken back; it is counted, so the next check is made with the next batch held for it.
        let goes_on = match &outcome {
            Outcome::Continue => true,
            Outcome::Unsure(_) => !s.plan.is_empty() && !next_cannot_be_taken_back(&s.plan),
            _ => false,
        };
        match outcome {
            _ if goes_on => {
                if matches!(outcome, Outcome::Unsure(_)) {
                    s.unsure_checks += 1;
                    if s.unsure_checks >= 2 && s.task.hybrid() {
                        s.picture_due = Some("the checker could not tell twice what the page showed".to_string());
                    }
                } else {
                    s.unsure_checks = 0;
                }
                s.carried = results.to_vec();
                s.stale = 0;
                s.last_signature = Some(sig.clone());
                s.load_waits = 0;
                s.verify.clear();
                if pictured && matches!(outcome, Outcome::Continue) {
                    s.notes.push(format!(
                        "The page map did not settle whether {}, but the screen shows it: this control does not show its state in the map. Trust the screen for it, not the map.",
                        asked.words
                    ));
                }
                if s.plan.is_empty() {
                    return None;
                }
                // The click that commits something goes out on a page that took what came before it:
                // not after an action that failed, whatever the screen was checked to show.
                if let Some(reason) = commit_after_failure(&s.plan, results) {
                    self.abandon(s, &reason);
                    return None;
                }
                let plan = std::mem::take(&mut s.plan);
                let (actions, dropped) = self.send_batch(s, plan, Vec::new());
                if actions.is_empty() {
                    // The next batch names a control the page no longer has: the model looks, told which.
                    return None;
                }
                let survey = self.survey_next(s, false);
                s.last_plan_read_only = !actions.is_empty() && actions.iter().all(|a| a.kind.screen_independent());
                Some(Step { status: Status::Working, message: s.message.clone(), actions, number: s.step, usage: s.usage, dropped, survey, ..Default::default() })
            }
            Outcome::Continue => None,
            Outcome::Wait => {
                s.load_waits += 1;
                s.stale = stale;
                s.last_signature = Some(sig.clone());
                s.carried = results.to_vec();
                let wait = Action::new(format!("s{}w{}", s.step, s.load_waits), Kind::Wait { ms: self.config.load_wait.as_millis() as u64 });
                s.last_plan_read_only = false;
                Some(Step { status: Status::Working, message: s.message.clone(), actions: vec![wait], number: s.step, usage: s.usage, ..Default::default() })
            }
            Outcome::Look(reason) => {
                let mut text = format!("The checker did not confirm the screen showed what you expected ({expect}): {reason}.");
                if expect.starts_with(action::COMBINED_CHECK_PREFIX) {
                    // One of several fields failed its check, and the checker cannot say which:
                    // the model reads the screen and puts every wrong or empty field right in one
                    // answer, not one field per look.
                    text.push_str(" Look at every field on this screen now, and plan every one that is wrong or empty together in one answer.");
                }
                self.abandon(s, &text);
                None
            }
            Outcome::Unsure(reason) => {
                // Unconfirmed, and a click that cannot be taken back (or an upload) is next: the model looks, with the
                // rest of its plan kept to resume. Twice unsure in hybrid mode, the next look brings a picture.
                s.unsure_checks += 1;
                if s.unsure_checks >= 2 && s.task.hybrid() {
                    s.picture_due = Some("the checker could not tell twice what the page showed".to_string());
                }
                self.suspend(s, &format!("The checker could not tell whether the screen showed what you expected ({expect}): {reason}."));
                None
            }
        }
    }
}

fn verified_navigation(s: &Session, obs: &Observation, expect: &str) -> bool {
    let Some(Check { test: crate::act::check::Test::Url(expected), .. }) = Check::parse(expect) else {
        return false;
    };
    expected == obs.url && obs.load.as_ref().is_some_and(|load| load.drawn)
        && obs.results.iter().any(|result| result.ok && s.by_id.get(&result.id)
            .is_some_and(|action| matches!(&action.kind, Kind::Navigate { url } if *url == obs.url)))
}
