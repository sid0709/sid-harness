use super::*;

impl Agent {
    /// For each quote of an answer's source that has candidate lines (`evidence::locate`), how sure the decision model is that one of
    /// them says what the quote says (the same fact or figure, allowing for a shortened or reworded form, but not another). One call for
    /// all the quotes. The places of the quotes that were not put to it, and all of them when it cannot be asked, are missing from the
    /// answer.
    pub(crate) fn source_supported(&self, s: &Session, quotes: &[String], found: &[Vec<crate::evidence::Located>]) -> BTreeMap<usize, f64> {
        let mut sure = BTreeMap::new();
        let Some(decider) = self.decider_for(s) else { return sure };
        let mut listing = String::new();
        let mut questions = BTreeMap::new();
        for (j, quote) in quotes.iter().enumerate() {
            if found.get(j).is_none_or(|lines| lines.is_empty()) {
                continue;
            }
            listing.push_str(&format!("Quote {}: {quote:?}\n", j + 1));
            for line in &found[j] {
                listing.push_str(&format!("  - on {}: {}\n", line.url, line.line));
            }
            questions.insert(
                format!("{ASK_SUPPORTS_PREFIX}{j}"),
                Question::yes_no(format!("Does a page line listed under quote {} say what the quote says: the same fact or figure, allowing for a shortened or reworded form, but not a different one?", j + 1)),
            );
        }
        if questions.is_empty() {
            return sure;
        }
        let state = vec![Part::Text(format!("Lines a helper quoted as the source of its answer, each with the lines of the pages it saw that share words with it (a line is shown with the lines beside it on the page):\n{listing}"))];
        if let Ok(verdicts) = decider.decide(Decision { state, questions, rule: "supports" }) {
            for j in 0..quotes.len() {
                if let Some(p) = verdicts.yes(&format!("{ASK_SUPPORTS_PREFIX}{j}")) {
                    sure.insert(j, p);
                }
            }
        }
        sure
    }

    /// How sure the decision model is that the task is closed to the run for good on this page (the service is closed or offline, the
    /// page or item is gone, access is refused, this is the wrong site), as against a page that still offers something to try toward it.
    /// `None` when it cannot be asked.
    pub(crate) fn closed_for_good(&self, s: &Session, obs: &crate::observe::Observation, reply: &crate::model::Reply) -> Option<f64> {
        let decider = self.decider_for(s)?;
        let mut options = BTreeMap::new();
        options.insert(
            OPTION_CLOSED.to_string(),
            "closed: the page makes clear the task cannot be done here at all (the service is closed or offline, the page or the item is gone, access is refused for good, or this is the wrong site)".to_string(),
        );
        options.insert(
            OPTION_OFFERS.to_string(),
            "offers: the page still offers something to try toward the task (other dates or options, a search or a filter, controls not yet used, another route on the same site, or part of what was asked)".to_string(),
        );
        let mut questions = BTreeMap::new();
        questions.insert(ASK_CLOSED.to_string(), Question::choice("Is the task closed to the helper on this page for good, or does the page still offer something to try?", options));
        let problem = reply.stop.as_ref().map(|stop| stop.problem.trim().to_string()).unwrap_or_default();
        let mut state = vec![Part::Text(format!("A helper doing this task in a web browser: {:?}. It asks to stop because the task cannot be done here: {problem:?}.", s.task.goal))];
        state.extend(crate::gate::page_state(obs, s.task.dom_mode(), s.task.hybrid()));
        let verdicts = decider.decide(Decision { state, questions, rule: "unavailable" }).ok()?;
        let answer = verdicts.answers.get(ASK_CLOSED)?;
        let chosen = answer.choice.as_deref()?;
        let sure = answer.probabilities.get(chosen).copied().unwrap_or(1.0);
        Some(if chosen == OPTION_CLOSED { sure } else { 1.0 - sure })
    }

    /// Whether the page shows an error the site reports of itself (a failed request, an error code, "something went wrong"), as
    /// against a message that an answer of the person's is missing or wrong, as the decision model reads it. `false` when it cannot
    /// be asked.
    pub(crate) fn shows_site_error(&self, s: &Session, obs: &crate::observe::Observation) -> bool {
        let Some(decider) = self.decider_for(s) else { return false };
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_SITE_ERROR.to_string(),
            Question::yes_no("Does the page show an error that the site itself reports: a failed request, an error code, \"something went wrong\", \"try again later\"? A message that an answer is missing or wrong (a field marked invalid, text beside a field asking for something) is not one."),
        );
        match decider.decide(Decision { state: crate::gate::page_state(obs, s.task.dom_mode(), s.task.hybrid()), questions, rule: "site_error" }) {
            Ok(verdicts) => verdicts.yes(ASK_SITE_ERROR).is_some_and(|p| p >= SITE_ERROR_AT),
            Err(_) => false,
        }
    }

    /// Whether the decision model reads a question the model is about to ask the person as one already asked (`s.questions`): the
    /// same thing worded anew, or the same detail of theirs. `false` when nothing was asked yet, and when it cannot be asked: a
    /// question is then asked, not swallowed.
    pub(crate) fn asked_before(&self, s: &Session, text: &str, about: &str) -> bool {
        if s.questions.is_empty() {
            return false;
        }
        // The same words as a question already asked need no decision model.
        if s.questions.iter().any(|q| q.text == text) {
            return true;
        }
        let Some(decider) = self.decider_for(s) else { return false };
        let listing: String = s.questions.iter().map(|q| if q.about.is_empty() { format!("- {}\n", q.text) } else { format!("- {} (their {})\n", q.text, q.about) }).collect();
        let now = if about.is_empty() { text.to_string() } else { format!("{text} (their {about})") };
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_SAME.to_string(),
            Question::yes_no(format!("Is the new question asking for the same thing as one of the questions already asked: the same fact, choice or detail of the person, even in other words? Another question that merely shares a few words is not the same. The new question: {now}")),
        );
        let state = vec![Part::Text(format!("Questions a helper already asked a person:\n{listing}"))];
        match decider.decide(Decision { state, questions, rule: "same_question" }) {
            Ok(verdicts) => verdicts.yes(ASK_SAME).is_some_and(|p| p >= SAME_AT),
            Err(_) => false,
        }
    }

    /// Keeps what the model says it assumed on a step. The model writes a choice again, worded anew, each time it plans the field: a run of
    /// 2026-10-29 listed 20 lines for 11 choices, the phone type four times, and the person reads the list to put right what the run got
    /// wrong. During the run the lines are kept as they come (up to `MAX_ASSUMED`); when the run ends, the decision model says once which
    /// lines answer the same question of the form, and a line about a question already kept takes its place, as its latest word. With none
    /// wired in, every line is kept.
    pub(crate) fn note_assumed(&self, s: &mut Session, lines: &[String], ending: bool) {
        let fresh: Vec<String> = lines.iter().map(|line| line.trim().to_string()).filter(|line| !line.is_empty()).collect();
        if !ending {
            for line in fresh {
                if s.assumed.len() < crate::report::MAX_ASSUMED {
                    s.assumed.push(line);
                }
            }
            return;
        }
        let all: Vec<String> = std::mem::take(&mut s.assumed).into_iter().chain(fresh).collect();
        let same = match (all.len() > 1).then(|| self.decider_for(s)).flatten() {
            Some(decider) => same_lines(decider.as_ref(), &[], &all),
            None => vec![None; all.len()],
        };
        // Where each line sits among the kept ones, once it has taken a place or been added.
        let mut at: Vec<Option<usize>> = Vec::new();
        for (j, line) in all.iter().enumerate() {
            let place = same[j].and_then(|k| at.get(k).copied().flatten());
            match place {
                Some(p) => {
                    s.assumed[p] = line.clone();
                    at.push(Some(p));
                }
                None if s.assumed.len() < crate::report::MAX_ASSUMED => {
                    s.assumed.push(line.clone());
                    at.push(Some(s.assumed.len() - 1));
                }
                None => at.push(None),
            }
        }
    }

    /// What the page made of a draft written from a web search (`lookup::Draft`), as the decision model reads it: each line the draft was read
    /// from is looked for among the page's nodes (`evidence::locate`, a search for the lines that may be the one) and the decision model says
    /// whether a line found says what the quote says (`source_supported`); then, once, whether the lines the page bears out carry everything the
    /// answer states (every figure, name and fact in it). No word of the page is compared with a word of the draft. `None` when it cannot be
    /// asked: the draft is then a lead for the model to check, as when the page differs.
    pub(crate) fn confirm_draft(&self, s: &Session, draft: &crate::lookup::Draft, obs: &crate::observe::Observation, page: &PageMap) -> Option<crate::lookup::Confirmation> {
        let decider = self.decider_for(s)?;
        let seen = vec![crate::evidence::Seen { url: obs.url.clone(), pages: crate::evidence::Pages::Map(page), here: true }];
        let found: Vec<Vec<crate::evidence::Located>> = draft.source.iter().map(|line| crate::evidence::locate(line, &seen)).collect();
        let sure = self.source_supported(s, &draft.source, &found);
        let mut out = crate::lookup::Confirmation::default();
        for (j, line) in draft.source.iter().enumerate() {
            let borne_out = sure.get(&j).is_some_and(|p| *p >= SUPPORTS_AT);
            match found[j].first().and_then(|first| first.node).filter(|_| borne_out) {
                Some(node) => out.held.push((node, line.clone())),
                None => out.missing.push(line.clone()),
            }
        }
        if out.held.is_empty() {
            return Some(out);
        }
        let mut questions = BTreeMap::new();
        questions.insert(
            ASK_COVERS.to_string(),
            Question::yes_no("Do the lines found on the page carry everything the answer states: every figure, name and fact in it? A heading or label the page may not have drawn yet does not matter; a figure or fact that none of the lines holds does."),
        );
        let listing: String = out.held.iter().map(|(_, line)| format!("- {line}\n")).collect();
        let state = vec![Part::Text(format!("An answer a helper drafted from a web search: {:?}\n\nThe lines found on the page it was to be confirmed on:\n{listing}", draft.answer))];
        let covered = decider.decide(Decision { state, questions, rule: "draft_covers" }).ok()?.yes(ASK_COVERS).is_some_and(|p| p >= COVERS_AT);
        out.unsupported = !covered;
        Some(out)
    }

    /// Whether the page the look shows is still loading, or blank, as the decision model reads it (`ask_loading`): nothing on the page is
    /// counted. `None` when it cannot be asked, or is not to be (no checker, one that failed this run): the model looks, and a page that
    /// cannot be judged is never held back. What it costs is put on the look it is asked at, as the checkpoints' calls are.
    pub(crate) fn page_loading(&self, s: &mut Session, obs: &crate::observe::Observation, page: &PageMap) -> Option<bool> {
        if !self.checks_on(s) {
            return None;
        }
        let decider = self.decider_for(s)?;
        let started = std::time::SystemTime::now();
        let map = page.text_within(&obs.viewport, LOADING_TEXT_BYTES);
        let picture = if s.task.hybrid() { obs.screenshot.as_str() } else { "" };
        let asked = ask_loading(decider.as_ref(), &map, picture, obs.load.as_ref());
        s.pending_calls.push(crate::trace::ModelCall::decision("is the page still loading", asked.as_ref().map(|(_, verdicts)| verdicts), started));
        let (loading, verdicts) = asked.ok()?;
        s.usage.add(verdicts.usage);
        Some(loading >= LOADING_AT)
    }

    /// Starts the check of what the model says it saw on this look against the text of the page, and against what the connected tools returned
    /// (`ask_audit`), on a thread of its own, so that it costs the run no time: what it finds is told to the model at its next look
    /// (`settle_audit`). The model confirms things (a person is the author, a figure is on the page) on the strength of a surname or a similar
    /// title, and builds on them; nobody had read what it wrote against the page. What a tool returned counts as what the page shows
    /// (`gate::completion`): `returned` is what the tools returned at this look, whole, and the lines the run keeps of the ones before it are
    /// added. Without them a run that reads a site through its tools, with a page that has nothing on it, was told three looks in five that
    /// what it reported could not be found there, and to read the page again. While the page stands by a refusal, what the model gives as its
    /// cause is read in the same call (`gate::refusal::cause`). Nothing for a look with no page map, a statement with no words, a run with no
    /// decision model, or a run that ends. Of a page that is as it was when the audit last read it, only the lines that have something of
    /// what the model says are given (`audit_lines`): nineteen looks at one page of 65 KB, taken while the run worked with its files, had it
    /// read nineteen times.
    pub(crate) fn start_audit(&self, s: &mut Session, obs: &crate::observe::Observation, reply: &crate::model::Reply, earlier: &str, returned: &[String]) {
        let said = reply.observation.trim();
        let cause = CauseCheck::of(s.refusal_here(obs), &reply.message, said, &s.memo);
        if (said.is_empty() && cause.is_none()) || !s.task.dom_mode() || !self.checks_on(s) {
            return;
        }
        let Some(page) = obs.page.as_ref() else { return };
        let Some(decider) = self.decider_for(s) else { return };
        // One still under way is of the look before: it is taken in first. What it found the model did not know when it answered: nothing is sent or ended on that answer (`gate::gate`).
        s.audit_doubt |= self.settle_audit(s, true);
        let whole = page.text_within(&obs.viewport, AUDIT_TEXT_BYTES);
        let read_before = s.audited_map.as_deref() == Some(whole.as_str());
        let map = if read_before { audit_lines(&whole, said) } else { whole.clone() };
        s.audited_map = Some(whole);
        let before_this_look = s.tool_evidence.len().saturating_sub(returned.len());
        let tools = tools_text(&s.tool_evidence[..before_this_look], returned);
        let (words, before) = (said.to_string(), earlier.to_string());
        let started = std::time::SystemTime::now();
        let handle = std::thread::spawn(move || ask_audit(decider.as_ref(), &map, &before, &tools, &words, cause.as_ref()));
        s.pending_audit = Some(PendingAudit { said: said.to_string(), started, handle });
    }

    /// Takes in the audit made while the last plan ran (`start_audit`), once it is done; one that is not is left for the next look, or
    /// waited for a moment when something is about to be decided (`wait`: a click that commits, the end of the run, the next audit).
    /// Whether it found something wrong, which is a note then. What it holds is told to the model as a note
    /// at this look: a report that takes two things that differ in the text for one, or that the page does not bear out. A cause for a refusal that
    /// the page does not state is kept with the refusal, which tells it (`gate::refusal::cause`). An audit that is late, or that could not be made,
    /// says nothing: an unsure check never blocks.
    pub(crate) fn settle_audit(&self, s: &mut Session, wait: bool) -> bool {
        let Some(PendingAudit { said, started, handle }) = s.pending_audit.take() else { return false };
        let deadline = Instant::now() + std::time::Duration::from_millis(if wait { AUDIT_WAIT_MS } else { AUDIT_GRACE_MS });
        while !handle.is_finished() && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if !handle.is_finished() && !wait {
            s.pending_audit = Some(PendingAudit { said, started, handle });
            return false;
        }
        if !handle.is_finished() {
            self.log_event(s, "audit", json!({"outcome": "late"}));
            return false;
        }
        let asked = handle.join().unwrap_or_else(|_| Err(Error::new(crate::ports::ErrorKind::Server, "the audit stopped")));
        s.pending_calls.push(crate::trace::ModelCall::decision("audit of what the model said it saw", asked.as_ref().map(|audited| &audited.verdicts), started));
        let Audited { supported, conflated, cause, verdicts } = match asked {
            Ok(audited) => audited,
            Err(error) => {
                self.log_event(s, "audit", json!({"outcome": "failed", "error": error.to_string()}));
                return false;
            }
        };
        s.usage.add(verdicts.usage);
        let quote = clip(&said, AUDIT_QUOTE_CHARS);
        let found = if conflated >= AUDIT_CONFLATED_AT {
            s.notes.push(format!(
                "A check of your last observation against the page text found it treating two different things as one: {quote:?}. Compare the names (first names or initials), titles, years and numbers on the page with your notes before you build on it: the same surname or a similar title is not the same person or paper."
            ));
            "conflated"
        } else if supported.is_some_and(|sure| sure < AUDIT_SUPPORTED_BELOW) {
            s.notes.push(format!(
                "A check of your last observation against the page text could not find what you wrote there: {quote:?}. Read the page text again for the exact names, figures and dates before you build on it."
            ));
            "unsupported"
        } else {
            "held"
        };
        self.log_event(s, "audit", json!({"outcome": found, "supported": supported, "conflated": conflated, "said": quote, "guess": cause}));
        if let Some(claim) = cause {
            s.note_guess(claim);
        }
        found != "held"
    }

    /// Whether a message of the person's is a plain yes or a plain no, read by the decision model (`read_permission`). `None` for
    /// anything else, and when no decision model is wired in or it cannot be asked.
    pub(crate) fn reads_permission(&self, session: &std::sync::Mutex<Session>, text: &str) -> Option<bool> {
        let decider = {
            let s = session.lock().unwrap();
            self.decider_for(&s)
        }?;
        read_permission(decider.as_ref(), text)
    }

    /// The decision model for the look the session is at, with every question put to it written to the run's
    /// `checks.jsonl`. `None` when no decision model is wired in. Taken again at each use, so the lines carry the step
    /// that asked, and handed to a thread that asks beside the run.
    pub(crate) fn decider_for(&self, s: &Session) -> Option<Arc<dyn Decider + Send + Sync>> {
        Some(self.logged(s, self.decider.clone()?))
    }

    /// `inner`, with every question put to it at this look written to the run's `checks.jsonl`.
    pub(super) fn logged(&self, s: &Session, inner: Arc<dyn Decider + Send + Sync>) -> Arc<dyn Decider + Send + Sync> {
        let log = self.trace.clone().map(|tracer| AskLog { tracer, id: s.id.clone(), seq: s.seq, step: s.step });
        Arc::new(Logged::new(inner, log))
    }

    /// Writes a decision of the harness that changed the run's path to `events.jsonl`: a `code` and what it was about.
    pub(crate) fn log_event(&self, s: &Session, code: &str, detail: Value) {
        let Some(tracer) = &self.trace else { return };
        let mut line = json!({"id": s.id, "seq": s.seq, "step": s.step, "code": code});
        if let (Some(into), Value::Object(from)) = (line.as_object_mut(), detail) {
            for (key, value) in from {
                into.insert(key, value);
            }
        }
        let _ = tracer.append(&s.id, STREAM_EVENTS, &line);
    }

    /// Writes one line to a stream of the run's folder that is not the questions or the events (`frames.jsonl`,
    /// `stalls.jsonl`), with the look's number.
    pub(crate) fn log_stream(&self, s: &Session, stream: &str, mut line: Value) {
        let Some(tracer) = &self.trace else { return };
        if let Some(object) = line.as_object_mut() {
            object.insert("id".to_string(), json!(s.id));
            object.insert("seq".to_string(), json!(s.seq));
            object.insert("step".to_string(), json!(s.step));
        }
        let _ = tracer.append(&s.id, stream, &line);
    }
}
