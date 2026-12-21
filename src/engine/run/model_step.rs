use super::*;

use super::look::{LookOutcome, PreparedLook};
use super::reply::AnsweredLook;

/// How many looks in a row at a DOM-mode page with no map (after it was waited for) the run is told of before it ends for it.
const UNMAPPED_LOOKS: u32 = 3;

impl Agent {
    pub(super) fn step_locked(&self, s: &mut Session, mut obs: Observation) -> Result<Step, StepError> {
        let prepared = match self.prepare_look(s, &mut obs)? {
            LookOutcome::Reply(step) => return Ok(*step),
            LookOutcome::Ready(look) => look,
        };
        let PreparedLook { sig, results, stale, failure, streak, mut uneasy, hollow_told, undrawn_told, undrawn_seen } = prepared;
        let number = s.step + 1;
        // Whether the checker is wired in at all. The prompt and the schema follow this for the
        // whole run, so a check that fails along the way does not change the cached prompt.
        let checks = self.checks_available();

        let mut notes = s.notes.clone();
        if s.parts > 1 && s.sent == s.planned && s.notes.is_empty() && !s.resumed_unchecked {
            notes.push(format!("Your plan ran in {} parts. After each part but the last, a checker confirmed the screen showed what you expected.", s.parts));
        }
        let reach = s.cover.line(&obs.viewport);
        if !reach.is_empty() {
            notes.push(reach);
        }
        if !obs.survey.is_empty() {
            for note in [s.settled_note(), s.fields_note(&obs)] {
                if !note.is_empty() {
                    notes.push(note);
                }
            }
        }
        // What the page itself says is required and still holds no answer, as the browser read it
        // from the page: the page's red marks stay after a fix, and the map shows no value for
        // a list the page draws, so this is the list to work from.
        self.read_lists(s, &mut obs);
        let empty_required = obs.required_empty();
        let empty_optional = obs.optional_empty();
        if !empty_optional.is_empty() && obs.required.iter().any(|f| !f.optional) {
            notes.push(format!(
                "Optional fields of this form that are still empty: {}. For each one, look in the person's details: when they hold an answer for it, fill it now; leave the others empty.",
                empty_optional.iter().map(|label| format!("{label:?}")).collect::<Vec<_>>().join(", ")
            ));
        }
        let shown = obs.drawn_shown();
        if !shown.is_empty() {
            notes.push(format!(
                "What the lists this page draws show now (the map has no value for them): {}.",
                shown.iter().map(|(label, text)| format!("{label:?} shows {text:?}")).collect::<Vec<_>>().join("; ")
            ));
        }
        if obs.required.iter().any(|f| !f.optional) {
            // From the second look that carries the list on, a stop is not sent back to find it.
            s.fields_told = s.fields_told_next;
            s.fields_told_next = true;
            notes.push(if empty_required.is_empty() {
                "Every field the page marks as required holds an answer.".to_string()
            } else {
                format!(
                    "Fields the page marks as required that hold no answer now (read from the page, whatever its red marks say): {}.",
                    empty_required.iter().map(|label| format!("{label:?}")).collect::<Vec<_>>().join(", ")
                )
            });
        }
        // In DOM mode the model reads the page map and no picture; a page the browser could not
        // map is one this mode cannot read, and the run says so rather than guessing. In hybrid
        // mode a picture of the screen joins the map at every look, as a person sees a page: what
        // the map has no node for (the rows of a list the page draws over itself) is read off the
        // picture by the browser and comes in the map as `seen` lines. A sign that the map was not
        // enough (an action that missed what it aimed at, a drag, a check the checker could not
        // tell twice, no map at all) says in a note what to look at closely.
        let dom = s.task.dom_mode();
        let hybrid = s.task.hybrid();
        // Pages a read_pages read out of sight come below the page in view, and are kept so an
        // answer's lines can be looked up in them. A document read as text (a PDF) is words, not
        // a map: it is kept and told in every mode, as a note where there is no map to put it under.
        if dom {
            s.keep_read(&obs.pages_read);
        } else {
            let documents: Vec<observe::ReadPage> = obs.pages_read.iter().filter(|page| page.page.is_none() || (s.task.browser.session && s.task.browser.read_pages)).cloned().collect();
            s.keep_read(&documents);
            let told = read_text(&documents, None);
            if !told.is_empty() {
                notes.push(told);
            }
        }
        let mut read = if dom { read_text(&obs.pages_read, None) } else { String::new() };
        let view_map = if dom { obs.page.as_ref().map(|page| page.text(&obs.viewport)) } else { None };
        let map = view_map.as_deref().map(|view| prompt::MapText { view, read: &read });
        let unmapped = obs.page.as_ref().is_none_or(|page| page.mapped() == 0);
        if hybrid {
            // An action that failed (not one that was skipped, held or reached no control) is a sign the map and the screen disagree.
            if let Some(missed) = obs.results.iter().find(|r| !r.ok && !r.skipped && !r.held && !r.unreached) {
                s.picture_due = Some(format!("an action failed ({})", missed.error));
            }
            let failure = obs.results.iter().find(|r| !r.ok).map(|r| r.error.clone());
            if let Some(error) = failure.as_ref().filter(|error| s.last_error.as_ref() == Some(*error)) {
                s.picture_due = Some(format!("the same action failed twice in a row ({error})"));
            }
            s.last_error = failure;
            if unmapped {
                s.picture_due = Some("the browser sent no map for this page".to_string());
            }
            if hollow_told {
                s.picture_due = Some("the page has looked unfinished since the waits began".to_string());
            }
            if undrawn_told.is_some() || undrawn_seen.is_some() {
                s.picture_due = Some("the browser reports that the page drew nothing".to_string());
            }
            // Controls in view that the map could read nothing from: what they show is only in the
            // picture, which comes when one first comes into view and after the run acts on one.
            let unreadable = obs.page.as_ref().map(|page| page.unreadable_in_view(&obs.viewport)).unwrap_or_default();
            if !unreadable.is_empty() {
                let acted_on = obs.results.iter().filter_map(|result| s.by_id.get(&result.id)).filter_map(|action| action.target.as_ref()).any(|target| unreadable.iter().any(|(identity, _)| *identity == target.identity()));
                let fresh = unreadable.iter().any(|(identity, _)| !s.unreadable_seen.contains(identity));
                if acted_on || fresh {
                    s.unreadable_seen.extend(unreadable.iter().map(|(identity, _)| identity.clone()));
                    let numbers = unreadable.iter().take(4).map(|(_, id)| format!("[{id}]")).collect::<Vec<_>>().join(", ");
                    s.picture_due.get_or_insert_with(|| format!("the map cannot read {numbers}: what they show is only in the picture"));
                }
            }
        }
        if hollow_told {
            uneasy = true;
            notes.push(format!(
                "The page looked unfinished (still loading, or blank) to the checker for {} looks over several seconds, though it was waited for. It may be slow or broken. Do not go back to an address you left, or reload, unless the screen shows the page is broken: loading it again clears what the page had.",
                s.hollow_waits
            ));
        }
        if let Some(load) = undrawn_told.as_ref() {
            uneasy = true;
            let again = if s.loaded_again.as_deref() == Some(obs.url.as_str()) { ", and it was loaded once more" } else { "" };
            notes.push(format!(
                "The browser reports that this page drew no text or picture in all the time it was given{again}: {}. A page that drew nothing says nothing: it does not show that what you came for is gone, closed, expired or unavailable, so neither say so nor act as if it were, and count nothing as done because of it. It could not be loaded: leave it, go on with the rest of the task if there is a rest, and say in your report that this page could not be loaded.",
                load.why
            ));
        }
        if let Some(load) = undrawn_seen.as_ref() {
            uneasy = true;
            notes.push(format!("The browser reports that this page's own document drew no text or picture ({}), though the screen seems to show something, which may live in a frame. Go by the picture.", load.why));
        }
        // An error the site reports of itself, which no field owns, is the site failing and not a wrong answer. It is looked for when the
        // run is held up, not by reading the page's words: a button that sends or goes on was pressed and the screen did not change.
        if s.site_error_seen.as_deref().is_some_and(|seen| seen != obs.url) {
            s.site_error_seen = None;
        }
        let pressed = obs.results.iter().filter_map(|r| s.by_id.get(&r.id)).any(|a| a.commit != crate::action::Commit::None);
        if pressed && stale > 0 && self.shows_site_error(s, &obs) {
            uneasy = true;
            if s.site_error_seen.as_deref() == Some(obs.url.as_str()) {
                notes.push("The same site error came back after the button was pressed again. Reload the page (navigate to its own address) and look at which answers it kept before you fill anything again.".to_string());
            } else {
                notes.push("The page reports an error that no field owns. That is the site failing, not an answer of yours being wrong, so do not look for a field to correct. Press the same button once more.".to_string());
            }
            s.site_error_seen = Some(obs.url.clone());
        }
        // A DOM-mode page the browser sent no map for is shown by its picture, when there is one: the model can read it there.
        let picture = (hybrid || (dom && unmapped)) && !obs.screenshot.is_empty();
        if let Some(why) = s.picture_due.take()
            && picture
        {
            uneasy = true;
            notes.push(format!("Look at the picture of the screen closely this time, since {why}."));
        }
        if dom && unmapped && (!hybrid || !picture) {
            // A page with no map is waited for first (`look`), and then told to the model, which has other ways to what it came for: the
            // address read out of sight, another page, a search. A run was ended at the first look of a store page that had not drawn itself
            // yet, with two of its prices unread. It ends only when the looks at pages with no map go on.
            s.unmapped_looks += 1;
            if s.unmapped_looks > UNMAPPED_LOOKS {
                return Ok(self.end_run(
                    s,
                    &obs,
                    stale,
                    Status::Stuck,
                    "The page could not be read in DOM mode: the browser sent no page map for it.".to_string(),
                    StopInfo {
                        reason: StopReason::PageProblem,
                        problem: "This page cannot be read in DOM mode.".to_string(),
                        action: "Run the task in image mode, or do this page yourself and let the run go on.".to_string(),
                    },
                ));
            }
            uneasy = true;
            let shown = if picture { " Its picture comes with this look: read it there." } else { "" };
            notes.push(format!(
                "The browser sent no map for this page, so it cannot be read as text.{shown} Do not stop for it: open its address again, read it out of sight (read_pages), take what you came for from another page, or search for it."
            ));
        } else {
            s.unmapped_looks = 0;
        }
        // The milestones as they stand and the saved sign-ins that fit this page come with this look alone, beside the table
        // of what was filled in and what the last check of a "done" found of the request: none of them is kept in the history.
        let shown_now = format!(
            "{}{}{}{}",
            s.milestones.text(s.replan.is_some()),
            prompt::signin_lines(&s.profile.vault, &obs.url),
            crate::ledger::table(&s.ledger),
            crate::gate::requirements_text(s, self.config.done_confirm)
        );
        let mut text = prompt::observation_text(number, s.step_limit, &obs, &results, &notes, &s.inbox, &s.memo, stale, map, &shown_now);
        // What the history keeps of this step once it is answered: the same, without its map.
        let mut kept_view = prompt::kept_text(number, s.step_limit, &obs, &results, &notes, &s.inbox, "", stale, map);
        // What the person wrote since the last answer is kept word for word past any fold.
        let person = s.inbox.clone();
        // A survey's screens go to the model with their numbers written on them; DOM mode sends
        // none, and hybrid mode the picture of the look.
        let images = if dom && !picture {
            Vec::new()
        } else if obs.survey.is_empty() {
            vec![obs.screenshot.clone()]
        } else {
            mark::badged_images(&obs)
        };
        let mut system = prompt::system_prompt(&s.task, &s.profile, &self.config, checks);
        system.push_str(&crate::tools::catalog_prompt(&s.task.tools));
        // Fold the oldest turns before building the prompt when the history passes budget.
        let system_tokens = system.len() / 4;
        self.compact(s, system_tokens);
        let schema = model::reply_schema_with_browser(s.task.survey, checks, dom, hybrid, &s.profile.vault, s.task.tabs, !s.task.milestones.is_empty(), !s.task.skills.is_empty(), s.task.browser);
        let schema = crate::tools::with_tool_schema(schema, &s.task.tools);
        // The prompt may still be too long for the model; one overflow folds the history to its
        // most recent turn and the step is tried once more.
        let mut compacted_for_overflow = false;
        // How many times the answers of the connected tools were cut for the same reason, after that.
        let mut shrunk = 0;
        // And how many times the pages read out of sight were told less (`observation::READ_LESS`).
        let mut read_less = 0;
        let mut calls: Vec<ModelCall> = Vec::new();
        // A page the person has had filled before, seen again in the same state: the plan that carried it on is made
        // again with this page's numbers, and the driving model is not asked (`plans.rs`). Not when there is
        // something to tell the model that went wrong (the notes the harness kept from the last step, a plan
        // that was cut, an error the site reported, a picture to look at closely, a page still empty); the
        // lines that only say what the page holds (its required fields) are no reason.
        let calm = s.notes.is_empty() && s.withheld.is_empty() && !uneasy;
        let replay = if calm { self.replay_answer(s, &obs, stale) } else { None };
        let replay_origin = replay.as_ref().map(|(_, origin)| origin.clone());
        let replay_origin_used = replay_origin.is_some();
        // Whether this step is the stronger model's to plan. It had its turn even when it failed and the driving model
        // answered for it (`gate::hold_stop` lets a stop that comes again with nothing done since stand only after it).
        let meant_stronger = self.escalation.is_some() && s.escalate_next && !replay_origin_used;
        // The stronger model also stands in for a driving model that failed, so that a run does not end on the one model that
        // did not answer while it has another to ask: whether it was asked for this step, how the driving model failed when it
        // did first, and whether it was the stronger model that answered.
        let mut stronger_tried = false;
        let mut driving_error: Option<Error> = None;
        let mut stronger_answered = false;
        // A human check that the run solves itself is planned by the CAPTCHA model when one is chosen:
        // it reads the picture and handles the box or the pictures, and the driving model goes on after.
        let captcha = self.captcha.as_ref().filter(|_| self.human_check_to_solve(s, &obs));
        let mut captcha_failed = false;
        let answer = if let Some((replayed, _)) = replay {
            replayed
        } else { loop {
            let mut messages = vec![Message { role: Role::System, text: system.clone(), cache: true, ..Default::default() }];
            messages.extend(s.memory.history(self.config.keep_images));
            // The prompt grows only at its end, so the provider caches up to the end of the history. One that
            // finds a cached prefix only where an earlier request marked one (the recorded runs read the system
            // prompt back and none of the history, though every message before the last look was the same
            // words as the call before) is given that place too: the end of the history the call before sent,
            // a turn back.
            let end = messages.len() - 1;
            messages[end].cache = true;
            if end >= 3 {
                messages[end - 2].cache = true;
            }
            messages.push(Message { role: Role::User, text: text.clone(), images: images.clone(), cache: false });
            let history_tokens = s.memory.budget_used(system.len() / 4);
            let driving = |made: &[recover::Call]| made.iter().map(|call| ModelCall::driving(call, history_tokens, self.config.history_tokens)).collect::<Vec<_>>();
            let escalated = self.escalation.is_some() && s.escalate_next;
            stronger_tried |= escalated;
            // A driving model that failed (a request nothing answers, a reply that never fits) leaves the step to the
            // stronger model, once, in place of ending a run that has another model to ask.
            let stands_in = !escalated && !stronger_tried && self.escalation.is_some();
            let using_captcha = captcha.is_some() && !captcha_failed && !escalated;
            let planner: &(dyn Model + Send + Sync) = match (captcha, using_captcha, &self.escalation, escalated) {
                (Some(captcha), true, _, _) => captcha.as_ref(),
                (_, _, Some(stronger), true) => stronger.as_ref(),
                _ => self.model.as_ref(),
            };
            match recover::ask(planner, messages, REPLY_SCHEMA_NAME, schema.clone()) {
                Ok(answer) => {
                    stronger_answered = escalated;
                    calls.extend(driving(&answer.calls));
                    break answer;
                }
                // A CAPTCHA model that failed (no answer, a reply that never fits) leaves the step to the
                // driving model, so a check is never left unsolved for a route that could not be reached.
                Err(recover::AskError::Model { calls: made, .. }) if using_captcha => {
                    calls.extend(driving(&made));
                    captcha_failed = true;
                    continue;
                }
                Err(recover::AskError::Reply { usage, calls: made, .. }) if using_captcha => {
                    s.usage.add(usage);
                    calls.extend(driving(&made));
                    captcha_failed = true;
                    continue;
                }
                // The stronger model failed (a provider that does not know it, a reply that does not fit): the
                // driving model plans the step, as it would have. Not when the driving model failed first: the step has
                // no model left then.
                Err(recover::AskError::Model { calls: made, .. } | recover::AskError::Reply { calls: made, .. }) if escalated && driving_error.is_none() => {
                    calls.extend(driving(&made));
                    s.escalate_next = false;
                    continue;
                }
                Err(recover::AskError::Model { error, calls: made }) if error.kind == ErrorKind::ContextWindow && !compacted_for_overflow && !s.memory.is_empty() => {
                    calls.extend(driving(&made));
                    compacted_for_overflow = true;
                    s.folded_now += s.memory.fold_to(1);
                    continue;
                }
                // Still too long, and an answer of a connected tool is long: it is the one thing cut, and only now that the provider has said so.
                // The answers are given whole (`tools::resolve_tool`); a run is not ended for one that no model could take in.
                Err(recover::AskError::Model { error, calls: made }) if error.kind == ErrorKind::ContextWindow && shrunk < crate::tools::OVERFLOW_KEEP.len() && crate::tools::has_long_answer(&notes, crate::tools::OVERFLOW_KEEP[shrunk]) => {
                    calls.extend(driving(&made));
                    crate::tools::shrink_notes(&mut notes, crate::tools::OVERFLOW_KEEP[shrunk]);
                    shrunk += 1;
                    let map = view_map.as_deref().map(|view| prompt::MapText { view, read: &read });
                    text = prompt::observation_text(number, s.step_limit, &obs, &results, &notes, &s.inbox, &s.memo, stale, map, &shown_now);
                    kept_view = prompt::kept_text(number, s.step_limit, &obs, &results, &notes, &s.inbox, "", stale, map);
                    continue;
                }
                // Still too long, with pages read out of sight in it: they are told whole, and it is the provider that says they do not fit, so
                // they are told less, and the model reads in them that they were cut.
                Err(recover::AskError::Model { error, calls: made }) if error.kind == ErrorKind::ContextWindow && dom && !obs.pages_read.is_empty() && read_less < observation::READ_LESS.len() => {
                    calls.extend(driving(&made));
                    read = read_text(&obs.pages_read, Some(observation::READ_LESS[read_less]));
                    read_less += 1;
                    let map = view_map.as_deref().map(|view| prompt::MapText { view, read: &read });
                    text = prompt::observation_text(number, s.step_limit, &obs, &results, &notes, &s.inbox, &s.memo, stale, map, &shown_now);
                    kept_view = prompt::kept_text(number, s.step_limit, &obs, &results, &notes, &s.inbox, "", stale, map);
                    continue;
                }
                Err(recover::AskError::Model { error, calls: made }) if stands_in => {
                    calls.extend(driving(&made));
                    driving_error = Some(error);
                    s.escalate_next = true;
                    continue;
                }
                Err(recover::AskError::Reply { why, usage, calls: made }) if stands_in => {
                    s.usage.add(usage);
                    calls.extend(driving(&made));
                    driving_error = Some(Error::new(ErrorKind::Other, format!("reply: {why}")));
                    s.escalate_next = true;
                    continue;
                }
                Err(recover::AskError::Model { error, calls: made }) => {
                    calls.extend(driving(&made));
                    // Both models failed: the person is told how each did. The next step starts with the driving model.
                    s.escalate_next = false;
                    let error = match driving_error.take() {
                        Some(first) => Error::new(first.kind, format!("{}; the stronger model that took over failed too: {}", first.message, error.message)),
                        None => error,
                    };
                    self.fail(s, &obs, stale, error.to_string(), calls);
                    return Err(StepError::Model(error));
                }
                Err(recover::AskError::Reply { why, usage, calls: made }) => {
                    s.usage.add(usage);
                    calls.extend(driving(&made));
                    s.escalate_next = false;
                    let why = match driving_error.take() {
                        Some(first) => format!("{why} (the driving model failed first: {first})"),
                        None => why,
                    };
                    self.fail(s, &obs, stale, why.clone(), calls);
                    return Err(StepError::Reply(why));
                }
            }
        } };
        s.usage.add(answer.usage);
        // The stronger model plans the one step, and the driving model goes on.
        s.by_stronger = meant_stronger || stronger_answered;
        s.escalate_next = false;
        // The provider's own count of the request teaches the budget what a token is worth here.
        if let Some(reported) = answer.calls.iter().find_map(|call| call.response.as_ref().ok().map(|response| response.usage.input_tokens)) {
            let sent = s.memory.estimate(system_tokens) + text.len() / 4 + images.len() * memory::APPROX_IMAGE_TOKENS;
            s.memory.calibrate(sent, reported);
        }
        let observed_map = view_map.as_deref().map(|view| prompt::MapText { view, read: &read }).map(|map| map.joined());
        Ok(self.apply_model_reply(s, &obs, AnsweredLook {
            sig, stale, failure, streak, number, checks, hybrid, images, kept_view,
            person, replay_origin, replay_origin_used, answer, calls, observed_map,
        }))
    }
}
