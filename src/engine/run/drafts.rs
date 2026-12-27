use super::*;

impl Agent {
    /// Ends the run on a draft answer written from a web search (`lookup.rs`) when this look's
    /// map holds it, as the decision model reads it (`confirm_draft`): the lines the draft was read
    /// from are borne out by the map, and carry everything the answer states. The step ends the run done with no call to the driving model:
    /// the answer is the draft's, its source the lines as the map numbers them, the page that
    /// held them is kept for the next run on the site, and the first line is scrolled onto the
    /// screen for the person. When the map does not hold it, nothing ends; with `last`, the
    /// model reads the draft with its next look, as a lead to check on the page.
    pub fn check_draft(&self, id: &str, obs: &Observation, draft: &Draft, last: bool) -> Result<Option<Step>, StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        if s.finished {
            return Err(StepError::SessionOver);
        }
        // Nobody reads the page while the person types their sign-in or a code there.
        if s.awaiting.as_ref().is_some_and(Awaiting::by_hand) {
            return Ok(None);
        }
        // The map is read in every mode: the app builds it at each look and sends it, and a run whose model sees only
        // pictures still looks the draft up in it (the model is never shown the map). A look that came with none has
        // nothing to check a draft in.
        let page = obs.page.as_ref();
        let found = page.and_then(|page| self.confirm_draft(&s, draft, obs, page));
        let (Some(page), Some(found)) = (page, found.clone().filter(Confirmation::confirmed)) else {
            if last {
                s.notes.push(draft_note(draft, found.as_ref()));
            }
            return Ok(None);
        };
        s.seq += 1;
        s.step_started = SystemTime::now();
        let number = s.step + 1;
        s.step = number;
        let first = found.held.first().and_then(|(id, _)| page.nodes.iter().find(|node| node.id == *id));
        let actions: Vec<Action> = first
            .and_then(|node| scroll_into_view(node, page, &obs.viewport))
            .map(|kind| vec![Action::new(format!("s{number}a1"), kind)])
            .unwrap_or_default();
        s.source = found.held.iter().map(|(id, line)| format!("[{id}] {line}")).collect();
        s.source_unconfirmed.clear();
        let goal = s.task.goal.lines().next().unwrap_or("").trim().to_string();
        s.learned = vec![model::clip_text(&format!("The page that answered {goal:?} is {}", observe::without_fragment(&obs.url)), MAX_LEARNED_CHARS)];
        let title = if obs.title.trim().is_empty() { observe::without_fragment(&obs.url).to_string() } else { obs.title.trim().to_string() };
        let message = format!("Checked on the page: {title}");
        s.message = message.clone();
        s.finished = true;
        s.stopped_for = message.clone();
        s.last_status = Status::Done;
        s.last_stop = None;
        let mut entry = entry_for(&s, obs, 0);
        entry.step = number;
        entry.source = trace::SOURCE_SEARCH.to_string();
        entry.observation = format!("A web search drafted the answer from {}; this page holds every line it was read from.", draft.url);
        entry.status = Status::Done;
        entry.message = message.clone();
        entry.answer = Some(draft.answer.clone());
        entry.usage = s.usage;
        self.record(&mut s, entry, &obs.screenshot, &obs.survey, obs.page.as_ref(), &actions, Vec::new());
        let report = s.report(Status::Done, None);
        Ok(Some(Step { status: Status::Done, message, answer: Some(draft.answer.clone()), actions, number, usage: s.usage, report: Some(report), ..Default::default() }))
    }

}

fn draft_note(draft: &Draft, found: Option<&Confirmation>) -> String {
    let lines = draft.source.iter().map(|line| format!("{line:?}")).collect::<Vec<_>>().join(", ");
    let made = match found {
        None => "It could not be checked against this look's page.".to_string(),
        Some(found) => {
            let mut parts = vec![format!("of its lines the map bears out {} of {}", found.held.len(), draft.source.len())];
            if !found.missing.is_empty() {
                parts.push(format!("not {}", found.missing.iter().map(|line| format!("{line:?}")).collect::<Vec<_>>().join(", ")));
            }
            if found.unsupported && !found.held.is_empty() {
                parts.push("and the lines found do not carry all that the answer states".to_string());
            }
            format!("On this page, {}.", parts.join(", "))
        }
    };
    format!(
        "Before this look, a web search drafted an answer from {}: {:?}, read from these lines of the search's copy of that page: {lines}. {made} Treat it as a lead, not as the answer: read the answer from the map, quote its lines as the map has them, and where the page and the draft differ, the page is right.",
        draft.url, draft.answer
    )
}
