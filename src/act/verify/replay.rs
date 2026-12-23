use super::*;

impl Agent {
    /// The day, as `2026-10-28`.
    fn today() -> String {
        crate::trace::rfc3339(std::time::SystemTime::now())[..10].to_string()
    }

    /// Counts a kept plan against: it did not hold, and this run does not make the page from it again.
    pub(crate) fn plan_failed(&self, s: &mut Session, origin: crate::plans::PlanOrigin) {
        s.replay_blocked.insert(origin.key.clone());
        s.plans_learned.push(crate::plans::Plan { site: origin.site, key: origin.key, fail: 1, at: Self::today(), ..Default::default() });
    }

    /// Follows the plans the run carried out on a page to what they did to it. A plan sent whole joins the plans of
    /// the page, and one whose last action was the click that goes on closes them; when the page then changes to
    /// one that went right, the plans carried it on and are kept (and counted for, when they were kept ones), and
    /// when it went wrong they are not, and the kept ones are counted against. The run's own look decides, not the
    /// checker, which after such a click is often unsure for a page that is still loading.
    pub(crate) fn settle_plan_origin(&self, s: &mut Session, page: Option<&crate::page::PageMap>) {
        if s.plan.is_empty()
            && let Some(origin) = s.plan_origin.take()
        {
            if s.sent_actions.last().is_some_and(|action| action.commit == Commit::Next) {
                s.chain_closed = true;
            }
            s.plan_chain.push(origin);
        }
        if !s.chain_closed {
            return;
        }
        let Some(page) = page else { return };
        let first = s.plan_chain.first().map(|origin| origin.page_id.clone()).unwrap_or_default();
        let now = crate::plans::page_id(page);
        // A page with nothing to tell it by is one still loading, and the page the plans were made for is not left yet.
        if now.is_empty() || now == first {
            return;
        }
        let chain = std::mem::take(&mut s.plan_chain);
        s.chain_closed = false;
        let went_wrong = crate::plans::went_wrong(page);
        for origin in chain {
            if !went_wrong {
                s.plans_learned.push(crate::plans::Plan { site: origin.site, key: origin.key, reply: origin.reply, identities: origin.identities, ok: 1, fail: 0, at: Self::today() });
            } else if origin.replayed {
                self.plan_failed(s, origin);
            }
        }
    }

    /// A new plan is made: the chain of plans that ended with the click that goes on, on a page that is still the
    /// same page, did not carry it on (the kept ones among them are counted against); the chain of another page is
    /// not this page's.
    pub(crate) fn start_plan_chain(&self, s: &mut Session, page: Option<&crate::page::PageMap>) {
        let now = page.map(crate::plans::page_id).unwrap_or_default();
        if s.chain_closed {
            for origin in std::mem::take(&mut s.plan_chain) {
                if origin.replayed {
                    self.plan_failed(s, origin);
                }
            }
            s.chain_closed = false;
        } else if s.plan_chain.first().is_some_and(|origin| origin.page_id != now) {
            s.plan_chain.clear();
        }
    }

    /// A page this person has had filled before, seen again in the same state: the plan the model made for it, made
    /// again with this page's numbers (`plans.rs`), to be taken for the model's answer. Nothing when the run is in
    /// the middle of something the model has to look at (a plan kept, the person writing, an action that failed, a
    /// page that did not change), when the page was not met before, or when its plan does not hold now.
    pub(crate) fn replay_answer(&self, s: &mut Session, obs: &Observation, stale: u32) -> Option<(crate::recover::Answer, crate::plans::PlanOrigin)> {
        if !self.config.replay || !s.task.dom_mode() || s.task.plans.plans.is_empty() || stale > 0 {
            return None;
        }
        if !s.plan.is_empty() || !s.inbox.is_empty() || s.pending_check.is_some() || obs.results.iter().any(|result| !result.ok) {
            return None;
        }
        let page = obs.page.as_ref()?;
        let site = crate::recipes::site_of(&obs.url);
        let key = crate::plans::page_key(page);
        if s.replay_blocked.contains(&key) {
            return None;
        }
        let plan = s.task.plans.find(&site, &key)?.clone();
        let (content, origin) = crate::plans::replay_of(&plan, page, &s.profile, &s.task.resources)?;
        let reply = crate::model::parse_reply(&content).ok()?;
        Some((crate::recover::Answer { reply, content, usage: Default::default(), attempts: 0, calls: Vec::new() }, origin))
    }

    /// Lets the plan go on while the screen is checked. A check that only the decision model can make
    /// takes about a second, and the next batch waited for it. When that batch does nothing that cannot
    /// be taken back (no click that commits, no upload) and puts nothing into a control (no typing, no key, which
    /// would go where the keyboard is, and a check that failed would have been the click that was to put it there),
    /// it goes out at once and the check is made on a
    /// thread of its own, taken in at the next look (`settle_check`): a "no" ends the plan there and the
    /// model is told the batch after it ran first. A click that commits, an upload, or typing, still waits for
    /// every check before it. `None` when the check is to be waited for: the screen did not change,
    /// the page is loading or the checker was unsure before, the person wrote, or the next batch is not one
    /// to send ahead.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn defer_check(&self, s: &mut Session, obs: &Observation, results: &[ActionResult], decider: &Arc<dyn Decider + Send + Sync>, expect: &str, asked: &Asked, stale: u32) -> Option<Outcome> {
        if !self.config.defer_checks || !s.task.dom_mode() || stale > 0 || s.pending_check.is_some() || s.unsure_checks > 0 || s.load_waits > 0 || !s.inbox.is_empty() {
            return None;
        }
        let next = s.plan.first()?;
        if next.actions.is_empty() || next.actions.iter().any(|a| a.commit != Commit::None || matches!(a.kind, Kind::Upload { .. } | Kind::Type { .. } | Kind::Key { .. })) {
            return None;
        }
        let decider = Arc::clone(decider);
        let thresholds = self.config.checkpoint;
        let screenshot = obs.screenshot.clone();
        let evidence = evidence_with(prompt::evidence_text(obs, results), &asked.reading);
        let map = obs.page.as_ref().map(|page| page.text(&obs.viewport));
        let words = asked.words.clone();
        let second = s.task.hybrid();
        let started = std::time::SystemTime::now();
        let handle = std::thread::spawn(move || ask_screen(decider.as_ref(), &thresholds, &screenshot, map.as_deref(), &evidence, &words, second, 0));
        s.pending_check = Some(PendingCheck { expect: expect.to_string(), started, handle, past_click: false });
        Some(Outcome::Continue)
    }

    /// Takes in the check that was made while the batch after it ran (`defer_check`), judged as it would
    /// have been had that batch waited for it. A "no" gives up the rest of the plan, and the model is told
    /// that the batch after it ran before the answer came; a check that could not be made does the same. A check that could not
    /// tell holds nothing back: the next batch is checked on its own, with its own wait.
    pub(crate) fn settle_check(&self, s: &mut Session) {
        let Some(PendingCheck { expect, started, handle, past_click }) = s.pending_check.take() else { return };
        let looked = handle.join().unwrap_or_else(|_| Err(Error::new(ErrorKind::Server, "the check stopped")));
        s.pending_calls.push(ModelCall::decision(&format!("expected: {expect}"), looked.as_ref().map(|(_, verdicts, _)| verdicts), started));
        let (verdict, verdicts, pictured) = match looked {
            Ok(looked) => looked,
            Err(err) => {
                // A checker that fails is not worth asking again at once.
                s.checker_failed();
                s.last_check = Some(CheckTrace { expect, outcome: Outcome::Look(String::new()).name().to_string(), error: err.to_string(), ..Default::default() });
                self.log_event(s, "checkpoint", serde_json::json!({"outcome": "model", "reason": "the checker could not be asked", "deferred": true, "error": err.to_string()}));
                self.abandon(s, "The screen could not be checked, so the rest of your plan did not run.");
                return;
            }
        };
        s.checker.answered();
        s.usage.add(verdicts.usage);
        let outcome = judge(verdict, &self.config.checkpoint, 0);
        s.last_check = Some(CheckTrace {
            expect: format!("{expect} (checked while the next batch ran)"),
            matches: verdict.matches,
            contradicted: verdict.contradicted,
            blocked: verdict.blocked,
            loading: verdict.loading,
            outcome: outcome.name().to_string(),
            reason: match &outcome {
                Outcome::Look(reason) | Outcome::Unsure(reason) => reason.clone(),
                _ => String::new(),
            },
            model: verdicts.model.clone(),
            latency_ms: verdicts.latency.as_millis() as i64,
            error: String::new(),
        });
        self.log_event(
            s,
            "checkpoint",
            serde_json::json!({
                "outcome": outcome.name(),
                "reason": match &outcome { Outcome::Look(reason) | Outcome::Unsure(reason) => reason.clone(), _ => String::new() },
                "deferred": true,
                "picture": pictured,
                "check": crate::ask::clip(&expect, 200),
            }),
        );
        match outcome {
            Outcome::Continue if past_click => s.page_took_pressed(),
            Outcome::Continue | Outcome::Wait => {}
            Outcome::Look(reason) => self.abandon(
                s,
                &format!("The checker did not confirm the screen showed what you expected ({expect}): {reason}. The next batch of your plan ran while it was being checked, so read the screen as it is now."),
            ),
            // Nothing contradicts it: the plan goes on, and the next check is waited for.
            Outcome::Unsure(_) => s.unsure_checks += 1,
        }
    }

    /// Puts back, at the front of the plan, what the browser held when the page changed its structure
    /// under a batch (the results marked `held`): the batch they belonged to is not done, so what was
    /// counted of them is taken back, its check waits for them, and the plan goes on at this look
    /// (`resume_unchecked`) whatever else happens first (a page still loading is waited for, the person
    /// writes): they are not lost.
    pub(crate) fn requeue_held(&self, s: &mut Session, held: &[ActionResult]) {
        let actions: Vec<Action> = held.iter().filter_map(|result| s.by_id.get(&result.id).cloned()).collect();
        if actions.is_empty() {
            return;
        }
        let ids: std::collections::BTreeSet<&str> = actions.iter().map(|action| action.id.as_str()).collect();
        s.sent = s.sent.saturating_sub(crate::act::fill::count(&actions));
        s.parts = s.parts.saturating_sub(1);
        s.sent_actions.retain(|sent| !ids.contains(sent.id.as_str()));
        // The batch was cut before a click that waits for a control, or it was not: the plan goes on
        // after what is held the way it would have after the batch.
        let go_on = s.continuation;
        let expect = std::mem::take(&mut s.verify);
        s.plan.insert(0, Batch { actions, expect, go_on });
        s.continuation = true;
        s.resumed_unchecked = true;
    }

    /// Goes on with the rest of the plan with no model call and no check in between, at a look that
    /// follows a batch the page changed under (`requeue_held`) or one cut before a click that waits for
    /// its control: the controls of the next batch are bound to this look (`send_batch`). `None` when
    /// something stands in the way (an action failed, the person wrote, a control cannot be found, a
    /// click that commits would follow a failure): the model looks, told which.
    pub(crate) fn resume_unchecked(&self, s: &mut Session, obs: &Observation, results: &[ActionResult]) -> Option<Step> {
        if !s.continuation || s.plan.is_empty() {
            s.continuation = false;
            return None;
        }
        s.continuation = false;
        let failed = failed_results(s, &obs.results);
        if !failed.is_empty() {
            self.abandon(s, &format!("The last actions failed: {failed}."));
            return None;
        }
        // The plan went on without a check because the browser was to prove what it did: where it could not, the model looks.
        if std::mem::take(&mut s.proof_needed) {
            let unproven = unproven_results(s, &obs.results);
            if !unproven.is_empty() {
                self.abandon(s, &format!("The browser could not read back from the page that these took: {unproven}."));
                return None;
            }
        }
        if !s.inbox.is_empty() {
            self.abandon(s, "The person wrote to you meanwhile, so the rest of your plan did not run; read their message below.");
            return None;
        }
        let plan = std::mem::take(&mut s.plan);
        if let Some(reason) = commit_after_failure(&plan, results) {
            s.plan = plan;
            self.abandon(s, &reason);
            return None;
        }
        s.carried = results.to_vec();
        s.resumed_unchecked = true;
        let (actions, dropped) = self.send_batch(s, plan, Vec::new());
        if actions.is_empty() {
            return None;
        }
        s.last_plan_read_only = actions.iter().all(|a| a.kind.screen_independent());
        Some(Step { status: Status::Working, message: s.message.clone(), actions, number: s.step, usage: s.usage, dropped, ..Default::default() })
    }
}
