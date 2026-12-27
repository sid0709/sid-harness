use super::*;

impl Agent {
    /// Takes up a run saved after one of its steps (`state.rs`), with the task read from its file
    /// again and the person's details. The run goes on under its own id, so its trace goes on in
    /// its own folder. The browser opens the page again; the model is told so, and that the
    /// actions it last planned may not have run, since the page may hold less of what it did than
    /// the run remembers.
    pub fn restore(&self, mut task: Task, profile: Profile, state: crate::state::RunState) -> String {
        state.task.apply(&mut task);
        if task.dom_mode() {
            task.survey = false;
        }
        let (url, finished, step) = (state.url.clone(), state.finished, state.step);
        let mut session = Session::new(task, profile);
        session.files = self.files.clone();
        session.restore(state);
        session.notes.push(format!(
            "The run was interrupted after step {step} (the app closed) and goes on from your notes and the table of what you filled in. The browser opened {} again. It may not hold what you left in it: a form you were filling may be empty, and what you last sent may or may not have gone through. Look at the page first, and do not trust your memory of it.",
            if url.is_empty() { "the page" } else { url.as_str() }
        ));
        if finished {
            session.extend();
        }
        let id = session.id.clone();
        self.trace_start(&session);
        self.sessions.lock().unwrap().insert(id.clone(), Arc::new(Mutex::new(session)));
        id
    }

    pub fn has(&self, id: &str) -> bool {
        self.sessions.lock().unwrap().contains_key(id)
    }

    /// Forgets a run.
    pub fn end(&self, id: &str) {
        self.sessions.lock().unwrap().remove(id);
    }

    /// The entries of the Key Vault the run typed a part of, each once, by name (`keys`).
    pub fn keys_typed(&self, id: &str) -> Vec<String> {
        let Some(session) = self.session(id) else { return Vec::new() };
        let s = session.lock().unwrap();
        let mut names: Vec<String> = Vec::new();
        for filled in &s.ledger {
            let Some(reference) = filled.value.strip_prefix("vault:") else { continue };
            if let Some((name, _)) = crate::keys::parse_reference(reference)
                && !names.iter().any(|known| known == name)
            {
                names.push(name.to_string());
            }
        }
        names
    }

    /// Lets a run that ended go on, with a whole step budget more. The next look is answered as
    /// usual; the person may have done part of the page by hand in between, and the model is
    /// told so.
    pub fn resume(&self, id: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        let note = if s.finished {
            format!(
                "You stopped the run ({}). The person has let it go on, so they may have changed the page since. Look at the screen as it is now and carry on from your notes; do not redo what they say is done.",
                model::clip_text(&s.stopped_for, memory::MAX_SUMMARY_CHARS)
            )
        } else {
            "The run was paused and the person let it go on. The actions you last planned may not have run. Judge by the screenshot, not by your memory of the plan.".to_string()
        };
        s.notes.push(note);
        s.forget_plan();
        s.extend();
        Ok(())
    }

    /// Tells a run that is going what its request asks for, when the request was read after the run began (`intake::apply_checks`): the next
    /// look has it in its prompt, the end of the run is checked against it, and the tools the request writes with are known (`offer_tool_grant`).
    /// What the task already has stays. A request is read in 15 to 35 seconds by a model that thinks, which is longer than a run that goes by
    /// tools should wait to begin.
    pub fn apply_checks(&self, id: &str, sheet: &crate::intake::Sheet) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        if s.finished {
            return Err(StepError::SessionOver);
        }
        crate::intake::apply_checks(sheet, &mut s.task);
        self.save_state(&s);
        Ok(())
    }

    /// Takes a message the person wrote while the run goes on. The model reads it with its next
    /// look, and a plan running without the model stops for it, so the model can change course.
    /// A plain yes or no while a question that asked leave is open answers that question: the
    /// person typed it where they type everything, and the leave is what it settles. Whether a message
    /// is a plain yes or no is for the decision model to say, in any language (`ask::read_permission`);
    /// with none wired in, a message is a message.
    pub fn say(&self, id: &str, text: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let text = text.trim();
        if text.is_empty() {
            session.lock().unwrap().touch();
            return Ok(());
        }
        let open = {
            let s = session.lock().unwrap();
            s.questions.iter().rev().find(|q| (q.allows.is_some() || q.vault.is_some() || !q.grants.is_empty()) && q.answer.is_none()).map(|q| q.id.clone())
        };
        let plain = self.reads_permission(&session, text);
        if let (Some(question), Some(yes)) = (&open, plain) {
            return self.apply_answer(&session, question, text, Some(yes));
        }
        self.take_in(&session, text, plain.is_some());
        Ok(())
    }

    /// As `say`, for words that settle no leave, whatever they are: the answer picked on a card about something else than an open question.
    pub(crate) fn say_beside(&self, id: &str, text: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        self.take_in(&session, text.trim(), false);
        Ok(())
    }

    /// `text` for the model's next look, `plain` being whether it is a yes or a no.
    fn take_in(&self, session: &Mutex<Session>, text: &str, plain: bool) {
        let mut s = session.lock().unwrap();
        s.touch();
        s.inbox.push(model::clip_text(text, MAX_MESSAGE_CHARS));
        // A message of the person's may change the plan of a task in milestones; a yes or a no, or the word that their
        // hand on the page is done, does not.
        if !s.awaiting.as_ref().is_some_and(|waiting| waiting.hand) && !plain {
            let (url, title) = (s.page_url.clone(), s.page_title.clone());
            self.start_replan(&mut s, format!("The person wrote: {:?}", model::clip_text(text, MAX_MESSAGE_CHARS)), false, &url, &title);
        }
        self.save_state(&s);
    }

    /// Takes the person's answer to a question the run asked (`Step::questions`). It reaches the
    /// model as a message, naming the question, so it redoes what the answer changes. An answer
    /// to a question the run did not ask is a plain message.
    pub fn answer(&self, id: &str, question_id: &str, text: &str) -> Result<(), StepError> {
        self.answer_decided(id, question_id, text, None)
    }

    /// As `answer`, with the person's decision as the app typed it when they pressed Allow or Don't allow (`allow`): taken as it
    /// is. Without one, a reply to a question that asks leave is read by the decision model (`ask::read_permission`), and no
    /// word of it is matched here.
    pub fn answer_decided(&self, id: &str, question_id: &str, text: &str, allow: Option<bool>) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let text = model::clip_text(text.trim(), MAX_MESSAGE_CHARS);
        if text.is_empty() {
            session.lock().unwrap().touch();
            return Ok(());
        }
        let asks_leave = {
            let s = session.lock().unwrap();
            s.questions.iter().find(|q| q.id == question_id).is_some_and(|q| q.allows.is_some() || q.vault.is_some() || !q.grants.is_empty())
        };
        let plain = match allow {
            Some(yes) => Some(yes),
            None if asks_leave => self.reads_permission(&session, &text),
            None => None,
        };
        self.apply_answer(&session, question_id, &text, plain)
    }

    /// Settles a question with the person's reply, `plain` being what their reply says to a question that asked leave.
    pub(super) fn apply_answer(&self, session: &Arc<Mutex<Session>>, question_id: &str, text: &str, plain: Option<bool>) -> Result<(), StepError> {
        let mut s = session.lock().unwrap();
        s.touch();
        let text = text.to_string();
        let message = match s.questions.iter_mut().find(|q| q.id == question_id) {
            Some(question) => {
                question.answer = Some(text.clone());
                // A plain yes or no to a question that asked leave settles what the run may do.
                if let Some(kind) = question.allows
                    && let Some(yes) = plain
                {
                    s.allow(kind, if yes { Allowance::Auto } else { Allowance::Never });
                    self.save_state(&s);
                    return Ok(());
                }
                if let Some(key) = question.vault.clone()
                    && let Some(yes) = plain
                {
                    s.allow_vault(&key, yes);
                    self.save_state(&s);
                    return Ok(());
                }
                // The question for the calls of some connected tools (`offer_tool_grant`): a plain yes or no settles them for the task.
                if !question.grants.is_empty()
                    && let Some(yes) = plain
                {
                    let ids = question.grants.clone();
                    s.settle_grants(&ids, yes);
                    self.log_event(&s, "grant", serde_json::json!({"outcome": if yes { "allowed" } else { "denied" }, "tools": ids}));
                    self.save_state(&s);
                    return Ok(());
                }
                if question.about.is_empty() {
                    format!("Answer to your question {:?}: {text}", question.text)
                } else {
                    format!(
                        "The person answered your question {:?}: {text}. It is their {:?}: enter it where the page asks for it. It is kept with their details for later runs.",
                        question.text, question.about
                    )
                }
            }
            None => text,
        };
        s.inbox.push(message);
        self.save_state(&s);
        Ok(())
    }

    /// Takes the person's answer to a question for a detail of theirs that they gave privately
    /// (`Question::private`): the app kept it as a private detail under `key`, named `label`, and the
    /// runner holds its value. The model is told to type it by that key and never reads it; the run may
    /// type it without asking again, since the person gave it for this.
    pub fn answer_private(&self, id: &str, question_id: &str, key: &str, label: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        let (key, label) = (key.trim(), label.trim());
        if key.is_empty() {
            return Ok(());
        }
        let label = if label.is_empty() { key } else { label };
        if s.profile.vault.field(key).is_none() {
            s.profile.vault.fields.push(crate::vault::Field::new(key, label, "", crate::vault::Policy::Fill, true));
        }
        s.vault_leave.insert(key.to_string(), true);
        let asked = s.questions.iter_mut().find(|q| q.id == question_id).map(|question| {
            question.answer = Some(format!("(given privately, as {label})"));
            question.text.clone()
        });
        s.inbox.push(match asked {
            Some(text) => format!(
                "The person answered your question {text:?} privately, as their detail {label:?}: type it with \"vault\": {key:?} where the page asks for it, and the harness enters it; you never see it. It is kept with their details for later runs."
            ),
            None => format!("The person gave their detail {label:?} privately: type it with \"vault\": {key:?} where the page asks for it."),
        });
        self.save_state(&s);
        Ok(())
    }

    /// Takes the person's word that they will not answer a question for a detail of theirs: the run does
    /// without it, does not ask for it again, and leaves the field for them; a stop for it then ends the
    /// run as before, saying what is left.
    pub fn decline(&self, id: &str, question_id: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        let asked = s.questions.iter_mut().find(|q| q.id == question_id && q.answer.is_none()).map(|question| {
            question.answer = Some("(not given)".to_string());
            question.text.clone()
        });
        if let Some(text) = asked {
            s.asked_before_stop = true;
            s.inbox.push(format!(
                "The person will not answer your question {text:?}: leave that field as it is and do everything else; when only it is left, stop with need_person, reason \"missing_detail\", naming it in \"problem\"."
            ));
            self.save_state(&s);
        }
        Ok(())
    }

    /// Tells a run that waits for the person's answer (`Step::awaiting`) that none came in time: its next
    /// look ends it for the person, as the model asked to when it had nothing else left.
    pub fn stop_waiting(&self, id: &str) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        if s.awaiting.is_some() {
            s.wait_over = true;
        }
        Ok(())
    }

    /// Whether a look leaves nothing to answer for a run that waits for the person's own hand on the page
    /// (`Step::hand`): the page as it was handed over, still changing under their hand (a code being typed), or
    /// moved on and settled too soon after the checker was last asked to ask it again (`gate::HAND_ASK_EVERY`). It
    /// keeps the look's screen as the one before, and writes no trace, saves no state and counts no step, so that the
    /// runner may look every few seconds while the person works. False when the run does not wait for a hand, when
    /// something came from the person or the wait is over, when the page left for another address, and when the look
    /// is one `step` must answer. While they type something private the checker is not asked at all (`by_hand.rs`).
    pub fn waiting_unchanged(&self, id: &str, obs: &Observation) -> bool {
        let Some(session) = self.session(id) else { return false };
        let mut s = session.lock().unwrap();
        if !s.inbox.is_empty() || s.wait_over {
            return false;
        }
        let dom = s.task.dom_mode();
        let Some(waiting) = s.awaiting.as_mut().filter(|waiting| waiting.hand) else { return false };
        if waiting.by_hand() {
            return by_hand::goes_on(waiting, obs);
        }
        if waiting.stop.reason == StopReason::Captcha
            && let Some(check) = crate::skill::verification::detect(obs)
        {
            return check.blocked();
        }
        let Some(base) = waiting.base.clone() else { return false };
        let Ok((sig, _, _)) = look_signature(obs, dom) else { return false };
        if observe::without_fragment(&obs.url) != waiting.url {
            return false;
        }
        let settled = waiting.last.as_deref().is_some_and(|last| change::unchanged(&sig, last));
        waiting.last = Some(sig.clone());
        if change::unchanged(&sig, &base) || !settled {
            return true;
        }
        !hand_may_ask(waiting)
    }

    /// Lets the run do one kind of action that cannot be taken back on its own, from now on, and
    /// tells the model so.
    pub fn allow(&self, id: &str, kind: Irreversible) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        s.allow(kind, Allowance::Auto);
        Ok(())
    }

    /// The yes answers the person gave since the last call, to questions that asked leave: the
    /// address of the page each was asked on, and the kind. The runner keeps them for the next
    /// run (`grants.rs`).
    pub fn take_grants(&self, id: &str) -> Vec<(String, String, Irreversible)> {
        match self.session(id) {
            Some(session) => std::mem::take(&mut session.lock().unwrap().granted),
            None => Vec::new(),
        }
    }

    /// Keeps the run from one kind of action that cannot be taken back: the person does it
    /// themselves, and the run ends ready for them when nothing else is left.
    pub fn forbid(&self, id: &str, kind: Irreversible) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        s.allow(kind, Allowance::Never);
        Ok(())
    }

}
