use super::*;

/// The plan without the clicks the model named as the one that sends the page or goes on to the
/// next (and what follows each up to the next point), and those clicks.
pub(super) fn without_commits(planned: &[Action]) -> (Vec<Action>, Vec<Action>) {
    let mut kept = Vec::new();
    let mut held = Vec::new();
    let mut dropping = false;
    for action in planned {
        if action.point().is_some() {
            dropping = action.commit != crate::action::Commit::None;
        }
        if dropping { held.push(action.clone()) } else { kept.push(action.clone()) }
    }
    (kept, held)
}

/// What a held click is called, for the model and the log.
pub(super) fn name_of(click: &Action) -> String {
    let label = click.label.trim();
    if label.is_empty() { "the click that sends the page or goes on".to_string() } else { format!("{label:?}") }
}

/// Takes the click that sends the page or goes on out of a plan that lost part of itself, so the
/// page is not sent with something unfilled. The model is told, and presses the click on the
/// look after, when the page is complete.
pub(super) fn hold_commits_lost(s: &mut Session, planned: &mut Vec<Action>, dropped: &mut Vec<String>, lost: usize) {
    if lost == 0 {
        return;
    }
    let (kept, held) = without_commits(planned);
    if held.is_empty() {
        return;
    }
    *planned = kept;
    dropped.push(format!("{} was held back: the plan lost {}", name_of(&held[0]), prompt::count(lost, "action")));
    s.notes.push(format!(
        "The harness did not press {} because {} of your plan could not be carried out, and the page is not complete. Plan what is left, and press it when nothing on the page is empty or wrong.",
        name_of(&held[0]),
        prompt::count(lost, "action")
    ));
    s.survey_again = true;
}

/// Takes the clicks that send the page or go on out of a plan while the to-do list still has a
/// required field empty on the page, even one the same plan fills: the click goes out on a later
/// look, once a survey shows the list clear. A field the model cannot fill does not hold the
/// page for ever: [`MAX_LIST_HOLDS`] times on one page.
pub(super) fn hold_for_list(s: &mut Session, obs: &Observation, planned: &mut Vec<Action>, dropped: &mut Vec<String>) {
    let left: Vec<String> = s.empty_fields_on(&obs.url).iter().map(|n| n.to_string()).collect();
    if left.is_empty() {
        return;
    }
    let (kept, held) = without_commits(planned);
    if held.is_empty() {
        return;
    }
    let url = without_fragment(&obs.url).to_string();
    if s.list_hold.url != url {
        s.list_hold = ListHold { url, count: 0 };
    }
    if s.list_hold.count >= MAX_LIST_HOLDS {
        return;
    }
    s.list_hold.count += 1;
    *planned = kept;
    dropped.push(format!(
        "{} was held back ({} with it): the to-do list still has {} empty",
        name_of(&held[0]),
        prompt::count(held.len() - 1, "later action"),
        prompt::count(left.len(), "field")
    ));
    s.notes.push(format!(
        "The harness did not press the button that sends this page or goes on: your to-do list still has these required fields empty: {}. The rest of your plan ran. Look at each of them on the survey; when the list shows every required field filled, press the button, alone or after what is left.",
        quoted(&left)
    ));
    s.survey_again = true;
}

/// Takes the click that commits something beyond the page out of the first plan after the page
/// refused one, so the fields the page named are set and seen set before the page is sent again.
pub(super) fn hold_refused_send(s: &mut Session, planned: &mut Vec<Action>, dropped: &mut Vec<String>) {
    if !s.send_refused {
        return;
    }
    s.send_refused = false;
    let Some(at) = planned.iter().position(|a| a.commit.irreversible().is_some()) else { return };
    let held = planned.split_off(at);
    dropped.push(format!(
        "{} was held back ({} with it): the page refused the last send, and the fields it named are set first",
        name_of(&held[0]),
        prompt::count(held.len() - 1, "later action")
    ));
    s.survey_again = true;
}

impl Session {
    /// Remembers the click that sends the page or goes on when the plan keeps one.
    pub(crate) fn note_commit_planned(&mut self, planned: &[Action], obs: &Observation) {
        if let Some(click) = planned.iter().find(|a| a.commit != crate::action::Commit::None) {
            self.commit = CommitState { id: click.id.clone(), url: without_fragment(&obs.url).to_string(), done: false, send: click.commit.irreversible().is_some() };
        }
    }

    /// Records that the click that sends the page went through, when its result came.
    pub(crate) fn note_commit_results(&mut self, results: &[crate::observe::ActionResult]) {
        if self.commit.id.is_empty() || self.commit.done {
            return;
        }
        if results.iter().any(|r| r.id == self.commit.id && r.ok) {
            self.commit.done = true;
        }
    }
}

/// Names in quotes, in a list.
pub(super) fn quoted(names: &[String]) -> String {
    names.iter().map(|name| format!("{name:?}")).collect::<Vec<_>>().join(", ")
}

pub(super) fn or_none(text: &str) -> &str {
    if text.is_empty() { "(none)" } else { text }
}

/// What the checker sees: the screenshot, or every screen of the survey when the look is one, so
/// what is anywhere on the page counts; in DOM mode the page map, and no picture.
pub(crate) fn page_state(obs: &Observation, dom: bool, picture: bool) -> Vec<Part> {
    let mut parts = if dom {
        let map = obs.page.as_ref().map(|page| page.text(&obs.viewport)).unwrap_or_default();
        let mut parts = Vec::new();
        // In hybrid mode the checks that decide the run's end see the screen as the person
        // sees it, beside the map.
        if picture && !obs.screenshot.is_empty() {
            parts.push(Part::Text("A screenshot of a web page the browser is on, and the map of the same page as the browser itself reports it: one line per control, heading or text, with its live state, what is on the screen now first and the rest of the page after.".to_string()));
            parts.push(Part::Image(obs.screenshot.clone()));
            parts.push(Part::Text(map));
        } else {
            parts.push(Part::Text(format!("The map of a web page the browser is on, as the browser itself reports it: one line per control, heading or text, with its live state, what is on the screen now first and the rest of the page after.\n{map}")));
        }
        parts
    } else if obs.survey.is_empty() {
        vec![Part::Text("A screenshot of a web page the browser is on.".to_string()), Part::Image(obs.screenshot.clone())]
    } else {
        let mut parts = vec![Part::Text("Screenshots of a web page the browser is on, from its top to its bottom.".to_string())];
        parts.extend(obs.survey.iter().map(|screen| Part::Image(screen.screenshot.clone())));
        parts
    };
    parts.push(Part::Text(format!("What the page itself reports, which the pictures may not show:\n{}", prompt::evidence_text(obs, &obs.results))));
    parts
}
