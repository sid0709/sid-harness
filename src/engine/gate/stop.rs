use super::*;

impl Agent {
    /// Says whether a stop is sent back, with the note that tells the model why.
    pub(super) fn hold_stop(&self, s: &mut Session, obs: &Observation, reply: &Reply) -> Option<String> {
        if !matches!(reply.status, Status::NeedPerson | Status::Stuck) {
            return None;
        }
        let reason = reply.stop.as_ref().map(|stop| stop.reason);
        // The harness's own stops stand.
        if reason.is_some_and(StopReason::is_harness_own) {
            return None;
        }
        // An interactive check requires the person's hand. Retrying the
        // same stop or asking the model to finish other fields cannot clear it.
        if reason == Some(StopReason::Captcha)
            && (s.task.skill(crate::skill::CAPTCHA).is_some()
                || crate::skill::verification::detect(obs).is_some_and(|c| c.blocked() && s.task.skill(c.skill).is_some())
                || reply.stop.as_ref().is_some_and(|stop| {
                    let words = format!("{} {}", stop.problem, stop.action).to_lowercase();
                    (s.task.skill(crate::skill::HCAPTCHA).is_some() && words.contains("hcaptcha"))
                        || (s.task.skill(crate::skill::TURNSTILE).is_some() && (words.contains("turnstile") || words.contains("cloudflare")))
                }))
        {
            return None;
        }
        // A page that refused the click that sends it for another reason than an answer has said why the run ends: nothing left to
        // fill in changes that. The first time, one other cause is looked at before the stop stands (`refusal`).
        if reason.is_some_and(|reason| refusal::ends_for(reason) && s.task.may_stop_for(reason)) && s.refused_for_another_reason(obs) {
            return s.send_back_refused();
        }
        let named = reason.map(prompt::reason_name).unwrap_or_else(|| "no reason given".to_string());
        let passes = self.config.stop_passes;
        let auto = s.task.autonomy == Autonomy::Auto;
        // A stop asked on a page that did not move is sent back with another way to try, not to do the same again.
        let another = if s.stale > 0 { ANOTHER_WAY } else { "" };
        // In auto mode the person takes no part, and a reason the policy does not allow ends nothing while the run moves:
        // the stop is sent back, the step after it is planned by the stronger model when there is one, and the note hands
        // back as the run's own to do what the stop would have asked of the person. The run is not moving when the same
        // stop comes again on the screen of the stop sent back before it, with nothing done since but the pause; once the
        // stronger model has had its turn there (or there is none), that stop stands, as the model's own, with what it found.
        if auto
            && let Some(reason) = reason
            && !s.task.may_stop_for(reason)
        {
            let here = s.last_signature.as_deref().unwrap_or(&[]);
            let still = s.last_plan_sent_back && s.stop_back_at.as_deref().is_some_and(|at| crate::change::unchanged(here, at));
            if still && (self.escalation.is_none() || s.by_stronger) {
                return None;
            }
            s.stop_passes += 1;
            s.stop_back_at = s.last_signature.clone();
            s.escalate_next = self.escalation.is_some();
            let yours = reply.stop.as_ref().map(|stop| stop.action.trim()).filter(|action| !action.is_empty()).map(|action| format!(" What you would ask the person to do is yours to do now: {action:?}.")).unwrap_or_default();
            return Some(format!(
                "You asked to stop ({named}), but this task runs in auto mode: the person handed you every decision and takes no part.{yours} A choice the task needs (an option, a preference, an answer a form asks of the person) is yours: decide it with the answer most favorable to what they are trying to do, note it in \"assumed\", and keep going.{UNDOABLE_IS_YOURS}{AUTO_RUN_ENDS}{FACT_FROM_PAGE}{another}"
            ));
        }
        // The task's own policy: a reason the person did not allow a stop for is sent back, as long as the passes last.
        if let Some(reason) = reason
            && !s.task.may_stop_for(reason)
            && s.stop_passes < passes
        {
            s.stop_passes += 1;
            let last = if s.stop_passes >= passes { LAST_PASS } else { "" };
            return Some(format!(
                "You asked to stop ({named}), but under this task's rules that is not a reason to stop: the person wants the run to push on. Decide a choice yourself, choose what most people would choose, note it in \"assumed\", and keep going.{UNDOABLE_IS_YOURS}{FACT_FROM_PAGE} Stop only for the reasons the rules list.{another}{last}"
            ));
        }
        // A page the task cannot be done on has nothing for the run to finish, but "unavailable" is also what a model
        // reports when one requirement cannot be met as the request words it: it is asked once to do what the site does
        // offer and say what it could not, and the second such stop stands.
        if reason == Some(StopReason::Unavailable) {
            // The stop is earned: the decision model reads the screen and says whether the task is closed to the run for good. It
            // stands when it says so, and when it was sent back as often as `MAX_UNAVAILABLE_PASSES`; with no decision model to ask, it
            // is sent back once and the second stands.
            let judged = self.closed_for_good(s, obs, reply);
            let limit = if judged.is_some() { MAX_UNAVAILABLE_PASSES } else { 1 };
            if judged.is_some_and(|sure| sure >= crate::ask::CLOSED_FOR_GOOD_AT) || s.unavailable_told >= limit {
                return None;
            }
            s.unavailable_told += 1;
            // For a task in milestones, what the site has not got may change the plan: it is made again meanwhile.
            self.start_replan(s, format!("The agent asked to stop because the site has nothing for this ({}); it was sent back once to do what the site does offer.", reply.stop.as_ref().map(|stop| stop.problem.trim()).unwrap_or("")), false, &obs.url, &obs.title);
            return Some(format!(
                "You asked to stop because the task cannot be done here (unavailable). When the site offers part of what was asked, do that part and every other part it offers, then report done: a checker reads each requirement against the page and your answer, as the rules for \"done\" say. When it offers nothing toward it at all (it is closed, it is offline only, it is the wrong site for it), report the stop again and put what you found in \"answer\".{another}"
            ));
        }
        if s.nothing_left_to_fill(obs) {
            return None;
        }
        if let Some(note) = self.hold_for_fields(s, obs, reply, &named) {
            s.stop_passes += 1;
            return Some(note);
        }
        // A stop for a human check the screen does not show is sent back once, to press the
        // button that sends the page.
        if reason == Some(StopReason::Captcha)
            && s.captcha_passes == 0
            && self.config.captcha_confirm > 0.0
            && let Some(sure) = self.human_check_on_screen(s, obs)
            && sure < self.config.captcha_confirm
        {
            s.captcha_passes += 1;
            s.stop_passes += 1;
            return Some(format!(
                "You asked to stop for a human check (captcha), but a checker read the screen and is only {:.0}% sure there is one for the person to pass. A badge, logo or notice saying the page is protected is not a check: nothing on it needs their hand. Go on: press the button that sends the page (or goes on to the next step). Stop with need_person for the check only when the page then shows one to tick or solve, or will not go on until it is passed.",
                sure * 100.0
            ));
        }
        // The page's own list of fields (read from the whole page, not from the screen) was
        // already told to the model on an earlier look: nothing is left to find by going through
        // the page again.
        if s.fields_told && obs.required.iter().any(|f| !f.optional) {
            return None;
        }
        if passes == 0 || s.stop_passes >= passes {
            return None;
        }
        // The first stop always goes back once; later ones only while some of the page has not
        // been seen.
        if s.stop_passes > 0 && s.cover.gaps().is_empty() {
            return None;
        }
        s.stop_passes += 1;
        Some(format!(
            "You asked to stop for the person ({named}), but the person is asked last. Before anyone is asked, go through the whole page from its top: fill every field you can from the person's details, optional ones too wherever those details answer them, and do every other action that does not need the person. The note under the screenshot says which parts of the page you have not looked at; look at them. Say in your \"analysis\" what you checked. Report need_person again only when nothing fillable is left.{FACT_FROM_PAGE}{another}"
        ))
    }

    /// Sends a stop back while the model read fields as empty on its last survey that the
    /// decision model judges the run's to fill rather than the person's, naming them; and not
    /// again once a pass filled none of them. Nothing is asked when no field was read as empty,
    /// or no decision model checks the run.
    pub(super) fn hold_for_fields(&self, s: &mut Session, obs: &Observation, reply: &Reply, named: &str) -> Option<String> {
        let names: Vec<String> = s.empty_fields_on(&obs.url).iter().map(|n| n.to_string()).collect();
        if names.is_empty() || !self.checks_on(s) {
            return None;
        }
        let theirs = self.ask_person_fields(s, reply.stop.as_ref(), &names)?;
        let (own, left): (Vec<String>, Vec<String>) = names.into_iter().partition(|name| theirs.get(name).copied().unwrap_or(0.0) >= self.config.person_field);
        if left.is_empty() {
            return None;
        }
        let url = without_fragment(&obs.url).to_string();
        // The last pass filled none of them: the stop stands.
        if s.field_hold.url == url && left.len() >= s.field_hold.left.len() {
            return None;
        }
        s.field_hold = FieldHold { url, left: left.clone() };
        let after = if own.is_empty() { "what needs them".to_string() } else { quoted(&own) };
        Some(format!(
            "You asked to stop for the person ({named}), but you read these fields as still empty: {}. Fill each of them now from the person's details, with the answer most people give where the details say nothing, and do every other action that does not need the person, all in one plan; the person will do {after} after. Report need_person again only when nothing fillable is left.",
            quoted(&left)
        ))
    }

    /// Asks the decision model, for each field read as empty, whether only the person can fill
    /// it: the thing the model stops for, or of the same kind. Answers with the probability for
    /// each name; nothing when the checker could not answer.
    fn ask_person_fields(&self, s: &mut Session, stop: Option<&StopInfo>, names: &[String]) -> Option<BTreeMap<String, f64>> {
        let decider = self.decider_for(s)?;
        let (problem, todo) = stop.map(|st| (st.problem.trim().to_string(), st.action.trim().to_string())).unwrap_or_default();
        let listed: Vec<String> = names.iter().enumerate().map(|(i, name)| format!("{} {name:?}", i + 1)).collect();
        let questions: BTreeMap<String, Question> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                (
                    format!("{ASK_PERSON_FIELD_PREFIX}{}", i + 1),
                    Question::yes_no(format!(
                        "Can only the person fill field {}, {name:?}, by hand: is it what the helper stops for, or of the same kind (an identity or account number only they know, a code sent to them, a document only they have, a check that they are a person)? Answer no if the person's details, or the answer most people give, can fill it: a name, a demographic question, a yes or no about their situation, a number, a choice from a list.",
                        i + 1
                    )),
                )
            })
            .collect();
        let state = vec![Part::Text(format!(
            "A helper is doing a task on a web page for a person, and wants to stop and ask the person to act. The problem it reports: {} What it asks the person to do: {} These fields of the page are still empty: {}.",
            or_none(&problem),
            or_none(&todo),
            listed.join("; ")
        ))];
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state, questions, rule: "person_fields" });
        s.pending_calls.push(ModelCall::decision(&format!("fields only the person can fill: {}", listed.join(", ")), answered.as_ref(), started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        Some(names.iter().enumerate().filter_map(|(i, name)| verdicts.yes(&format!("{ASK_PERSON_FIELD_PREFIX}{}", i + 1)).map(|p| (name.clone(), p))).collect())
    }

    /// Asks the decision model whether the screen shows a check the person must pass by hand,
    /// and how sure it is; nothing when it could not answer, so the model's word stands.
    fn human_check_on_screen(&self, s: &mut Session, obs: &Observation) -> Option<f64> {
        if !self.checks_on(s) {
            return None;
        }
        let decider = self.decider_for(s)?;
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_HUMAN_CHECK.to_string(),
            Question::yes_no("Does this screen show a check that the person must pass by hand before the page goes on: a box to tick to prove they are a person, a picture or puzzle challenge, or a challenge dialog over the page? Answer no for a small badge, logo or notice, usually in a corner, saying the page is protected by such a service, and for a form that shows only its fields and the button that sends it."),
        );
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state: page_state(obs, s.task.dom_mode(), s.task.hybrid()), questions, rule: "human_check" });
        s.pending_calls.push(ModelCall::decision("a check the person must pass by hand is on screen", answered.as_ref(), started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        verdicts.yes(ASK_HUMAN_CHECK)
    }

}
