//! The `Browser` port of the run: what it sees of the tab (`Look`) and the actions it takes in it. Moved from Sid's
//! desktop browser (`browser/actions/port.rs`) as it was.

use super::*;

impl Browser for Tab {
    fn observe(&mut self, survey: bool) -> Result<Observation, Error> {
        let teller = &self.teller;
        let mut taken = self.pace.taken();
        let mut observation = loop {
            let observation = self.look.observe(&*self.page, &self.pace, survey, self.tabs, &|told| teller.tell(told))?;
            // The person took the tab while the run looked: it looks again at the page they gave back.
            let now = self.pace.taken();
            if now == taken {
                break observation;
            }
            taken = now;
        };
        self.taken_at_look = taken;
        observation.pages_read = std::mem::take(&mut self.pages_read);
        observation.notes.extend(self.take_downloads().map_err(browser_error)?);
        // The page may show what was typed on it: the model is told none of it, and sees none of it.
        let shown = self.secrets.scrub(&mut observation);
        self.page.looked();
        // The look's own picture is the tab's preview: nothing more is asked of the page for it. The person's view is
        // the page as it is; the model's is painted over where it showed what was typed.
        if let Some(previews) = &self.previews
            && !observation.screenshot.is_empty()
        {
            previews(crate::browse::Preview { picture: observation.screenshot.clone(), url: observation.url.clone() });
        }
        self.secrets.paint(&mut observation, &shown);
        self.shown_private = shown;
        Ok(observation)
    }

    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        let mut results = Vec::with_capacity(actions.len());
        let mut fresh_look = false;
        let mut layout_changed = false;
        // Why an action that types a private detail the run was not handed was not run: nothing
        // after it runs either.
        let mut stopped: Option<String> = None;
        if !actions.is_empty() {
            self.hold_pickers();
        }
        for (index, action) in actions.iter().enumerate() {
            // The entries of a fill are done together, with the first of them.
            if results.len() > index {
                continue;
            }
            self.check().map_err(browser_error)?;
            let mut result = ActionResult {
                id: action.id.clone(),
                ..ActionResult::default()
            };
            // The person took the tab since the run looked: what it planned on that look may be done or gone.
            if self.pace.taken() != self.taken_at_look {
                result.skipped = true;
                result.error = fill::TAKEN.into();
                results.push(result);
                continue;
            }
            if let Some(why) = &stopped {
                result.error = format!("not run: {why}");
                results.push(result);
                continue;
            }
            if let Some(entry) = &action.entry
                && !layout_changed
                && !fresh_look
            {
                let last = actions[index..].iter().take_while(|next| next.entry.as_ref().is_some_and(|next| next.of == entry.of)).count();
                let started = Instant::now();
                let filled = self.fill(&actions[index..index + last]);
                self.look.touched(started, false);
                results.extend(filled?);
                // The page is another one now, whatever comes after was planned for the one before.
                fresh_look = true;
                continue;
            }
            // The tab shows the results of one search: the ones planned with it are read beside it (`aside.rs`).
            if fresh_look && self.tabs && matches!(action.kind, Kind::Search { .. }) {
                let last = actions[index..].iter().take_while(|next| matches!(next.kind, Kind::Search { .. })).count();
                results.extend(self.search_aside(&actions[index..index + last])?);
                continue;
            }
            // A scheduled task's run does alone only what the policy lets it.
            if let Some(why) = self.barred(action)? {
                result.error = why;
                results.push(result);
                continue;
            }
            if let Some(why) = self.missing_detail(action) {
                result.error.clone_from(&why);
                stopped = Some(why);
                results.push(result);
                continue;
            }
            let field = form::step(actions, index);
            // A gate can reject the click without setting fresh_look. Its typing
            // must not run (or restore focus) without that authorized click.
            if matches!(field, FieldStep::Type(_)) && !results.last().is_some_and(|r| r.ok) && !layout_changed {
                fresh_look = true;
            }
            let mut measured = None;
            if action.hold_on_change
                && !fresh_look
                && !layout_changed
                && self.look.ready()
                && let Ok(state) = self.measured()
            {
                layout_changed = state["revision"]
                    .as_u64()
                    .is_some_and(|revision| revision != self.look.layout_revision());
                // The next operation is on this same control. No browser event in between.
                if matches!(action.kind, Kind::Type { .. } | Kind::Choose { .. } | Kind::Click { .. }) {
                    measured = Some(state);
                }
            }
            if layout_changed {
                result.held = true;
                result.effect = "The page controls changed since the last look.".into();
            } else if fresh_look && !aside::goes_on(&action.kind, results.iter().all(|result| result.ok)) {
                result.skipped = true;
                result.error = "A fresh look is needed before any more actions.".into();
            } else {
                let label = match &action.kind {
                    Kind::Navigate { .. } => t("Opening a page"),
                    Kind::Back => t("Going back"),
                    Kind::Forward => t("Going forward"),
                    Kind::Reload { .. } => t("Reloading"),
                    Kind::Stop => t("Stopping"),
                    Kind::Find { .. } => t("Finding in the page"),
                    Kind::Eval { .. } => t("Using the signed-in session"),
                    Kind::Scroll { .. } => t("Scrolling"),
                    Kind::Type { .. } => t("Typing into the page"),
                    Kind::Key { .. } => t("Using the keyboard"),
                    Kind::Wait { .. } => t("Waiting for the page"),
                    Kind::Search { .. } => t("Opening search results"),
                    Kind::Read => t("Reading the page"),
                    Kind::ReadPages { .. } => t("Reading the page"),
                    Kind::Paste { .. } => t("Typing into the page"),
                    Kind::Choose { .. } => t("Choosing an option"),
                    Kind::Upload { .. } => t("Attaching a file"),
                    Kind::Drag { .. } => t("Dragging"),
                    Kind::Hover { .. } => t("Moving the pointer"),
                    Kind::Capture { .. } => t("Keeping a picture of the page"),
                    Kind::Download { .. } => t("Downloading a file"),
                    _ => t("Interacting with the page"),
                };
                self.teller.tell(Told::Action(
                    if action.label.is_empty() || matches!(action.kind, Kind::Type { .. }) {
                        label.into()
                    } else {
                        format!("{label} · {}", action.label)
                    },
                ));
                let started = Instant::now();
                if self.diagnostics.is_some() {
                    let mut event = serde_json::json!({"phase":"action.start","action":action.id,
                        "screenIndependent":action.kind.screen_independent()});
                    match &action.kind {
                        Kind::Eval {source,skills,..} => {
                            event["kind"]=serde_json::json!("eval");
                            event["scriptBytes"]=serde_json::json!(source.len());
                            event["skills"]=serde_json::json!(skills);
                        }
                        Kind::ReadPages {urls,..} => {
                            event["kind"]=serde_json::json!("read_pages");
                            event["requested"]=serde_json::json!(urls.len());
                        }
                        _ => {}
                    }
                    self.diagnostic(event);
                }
                if matches!(action.kind, Kind::Upload { .. }) && action.target.as_ref().is_some_and(|target| target.role != "seen") {
                    self.give_file(action, &mut result);
                } else { match self.act_one(action, field, form::field_to_fill(actions, index), measured) {
                    Ok(detail) => {
                        result.ok = true;
                        result.detail = detail;
                        if may_open_picker(&action.kind) && self.opened_picker() {
                            result.opened = Some(Opened::FilePicker);
                        }
                    }
                    Err(error) => {
                        result.unreached = error == "No editable field has focus.";
                        result.error = error;
                    }
                } }
                result.ms = started.elapsed().as_millis() as u64;
                match &action.kind {
                    Kind::Wait { .. } => self.look.waited(started),
                    kind if kind.touches_the_page() => self.look.touched(started, matches!(kind, Kind::Type { .. } | Kind::Paste { .. })),
                    _ => {}
                }
                fresh_look |= !result.ok
                    || action.kind.leaves_page()
                    || action.kind.needs_fresh_look()
                    || matches!(
                        action.kind,
                        Kind::Navigate { .. }
                            | Kind::Back
                            | Kind::Forward
                            | Kind::Reload { .. }
                            | Kind::Eval { .. }
                            | Kind::Search { .. }
                    );
            }
            results.push(result);
        }
        self.secrets.scrub_results(&mut results);
        Ok(results)
    }
}
