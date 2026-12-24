use super::*;

/// What of the pages read out of sight one look shows, once the model's provider has said that the whole does not fit (`read_text` with a
/// `cap`): all the pages together, the biggest first, then the budget this look always had. Nothing is cut before that: three pages read
/// at once were each cut to a third of 30 KB, which left out the half of the table a run had read them for, and it went on to open the
/// pages one after another, the slow way.
pub(super) const READ_LESS: [usize; 2] = [120 * 1024, 30 * 1024];
/// The least bytes of one page when the pages are told less.
const READ_PAGE_MIN_BUDGET: usize = 6 * 1024;

/// The pages read out of sight as the model reads them: whole, or, with a `cap`, within that many bytes in all, shared between them.
pub(super) fn read_text(pages: &[observe::ReadPage], cap: Option<usize>) -> String {
    if pages.is_empty() {
        return String::new();
    }
    let budget = cap.map_or(usize::MAX, |cap| (cap / pages.len()).max(READ_PAGE_MIN_BUDGET));
    let mut out = String::from("PAGES READ OUT OF SIGHT (as your read_pages, read_document or searches asked, or ahead of your first look; they are closed again, and your actions still go to the page above):\n");
    for page in pages {
        let title = if page.title.trim().is_empty() { "(no title)" } else { page.title.trim() };
        match &page.page {
            Some(map) => {
                out.push_str(&format!("== {title} ({})\n", page.url));
                if !page.note.is_empty() {
                    out.push_str(&format!("({})\n", page.note));
                }
                if page.extracted.is_empty() {
                    out.push_str(&map.reading_text(budget));
                } else {
                    out.push_str(&page.extracted);
                    out.push('\n');
                }
            }
            None if !page.text.is_empty() => {
                // A document's words, as they are: a quote from them is quoted as any other line.
                out.push_str(&format!("== {title} ({}) (read as a document: its words, not a map)\n", page.url));
                if !page.note.is_empty() {
                    out.push_str(&format!("({})\n", page.note));
                }
                let words = page.text.trim();
                if words.len() > budget {
                    let end = words.char_indices().take_while(|(at, _)| *at < budget).last().map(|(at, c)| at + c.len_utf8()).unwrap_or(0);
                    out.push_str(words[..end].trim_end());
                    out.push_str("\n(the rest of the document did not fit)\n");
                } else {
                    out.push_str(words);
                    out.push('\n');
                }
            }
            None => out.push_str(&format!("== {} could not be read: {}\n", page.asked, if page.note.is_empty() { "the browser sent no map" } else { page.note.as_str() })),
        }
    }
    out
}

/// The most lines, and characters a line, a run may leave for the next run on the site.
pub(super) const MAX_LEARNED: usize = 3;
pub(super) const MAX_LEARNED_CHARS: usize = crate::TEXT_CHARS;
/// The entry of the trace for a look, before the step fills in what it decided.
pub(super) fn entry_for(s: &Session, obs: &Observation, stale: u32) -> StepTrace {
    StepTrace {
        seq: s.seq,
        step: s.step + 1,
        mode: s.task.mode,
        at: trace::rfc3339(SystemTime::now()),
        url: obs.url.clone(),
        title: obs.title.clone(),
        viewport: obs.viewport,
        focus: obs.focus.clone(),
        notes: obs.notes.clone(),
        tab: obs.tab_here(),
        results: obs.results.clone(),
        stale,
        survey_screens: obs.survey.len(),
        memo: s.memo.clone(),
        usage: s.usage,
        ..Default::default()
    }
}

/// The most characters the name of a detail asked for keeps (`Question::about`): the title it is kept under.
pub(super) const MAX_ABOUT_CHARS: usize = 80;
/// The most answers a question offers as buttons: a page's longer list is answered in words.
pub(super) const MAX_QUESTION_OPTIONS: usize = 12;
/// What a run in auto mode is told when it asks the person something anyway: the person takes no part there and is not asked
/// (`Persistence::relentless`, `gate::hold_for_answer`), so the question is not put to them, and the field is left.
pub(super) const NO_QUESTION_IN_AUTO: &str = "In auto mode the person takes no part and is not asked anything, so your question was not put to them. Leave the field you wanted to ask about, do everything else the task asks, and say in your answer what you left and why.";

impl Agent {
    /// Whether the browser's next look is a survey of the whole page: when the model asked for
    /// one, or something found on the way needs the whole page looked at again. Never for a run
    /// without surveys.
    pub(crate) fn survey_next(&self, s: &mut Session, asked: bool) -> bool {
        if (asked || s.survey_again) && s.task.survey {
            s.survey_again = false;
            return true;
        }
        false
    }
}

/// The most scroll actions a step that ends the run may still carry, to bring what the person
/// must act on into view.
pub(super) const MAX_STOP_SCROLLS: usize = 2;

/// The signature of a look's screen, with the picture's size. A look the browser could not photograph still carries
/// the page in DOM mode: the map stands in for the picture, for telling a page that did not change.
pub(super) fn look_signature(obs: &Observation, dom: bool) -> Result<(change::Signature, u32, u32), String> {
    match change::signature(&obs.screenshot) {
        Ok(read) => Ok(read),
        Err(_) if obs.screenshot.is_empty() && dom && obs.page.is_some() => {
            Ok((change::text_signature(&obs.page.as_ref().map(|page| page.text(&obs.viewport)).unwrap_or_default()), obs.viewport.width, obs.viewport.height))
        }
        Err(why) => Err(why),
    }
}

/// What the model is told when a wait for the person's own hand on the page ends: they worked on it meanwhile.
pub(super) fn handed_note(stop: &StopInfo) -> String {
    format!(
        "While the run waited, the person worked on the page for what you handed them: {} Go on from what the page shows now, and do not redo what they did.",
        stop.problem.trim()
    )
}

/// Whether the checker may be asked again, in this wait, whether the page still waits for the person's hand.
pub(super) fn hand_may_ask(waiting: &Awaiting) -> bool {
    waiting.asked < crate::gate::HAND_ASKS_MAX && waiting.asked_at.is_none_or(|at| at.elapsed() >= crate::gate::HAND_ASK_EVERY)
}

/// Takes the resume requests out of a plan and says whether there was one.
pub(super) fn without_resume(actions: Vec<Action>) -> (Vec<Action>, bool) {
    let mut asked = false;
    let kept = actions
        .into_iter()
        .filter(|action| {
            let is_resume = matches!(action.kind, Kind::Resume);
            asked |= is_resume;
            !is_resume
        })
        .collect();
    (kept, asked)
}

/// Takes the recall requests out of a plan and gives the ids they named.
pub(super) fn without_recall(actions: Vec<Action>) -> (Vec<Action>, Vec<String>) {
    let mut named = Vec::new();
    let kept = actions
        .into_iter()
        .filter(|action| match &action.kind {
            Kind::Recall { key } => {
                named.push(key.clone());
                false
            }
            _ => true,
        })
        .collect();
    (kept, named)
}

/// Takes the skill requests out of a plan and gives the names they named.
pub(super) fn without_skill(actions: Vec<Action>) -> (Vec<Action>, Vec<String>) {
    let mut named = Vec::new();
    let kept = actions
        .into_iter()
        .filter(|action| match &action.kind {
            Kind::Skill { name } => {
                named.push(name.clone());
                false
            }
            _ => true,
        })
        .collect();
    (kept, named)
}

/// Takes the survey requests out of a plan and says whether there was one.
pub(super) fn without_survey(actions: Vec<Action>) -> (Vec<Action>, bool) {
    let mut asked = false;
    let kept = actions
        .into_iter()
        .filter(|action| {
            let is_survey = matches!(action.kind, Kind::Survey);
            asked |= is_survey;
            !is_survey
        })
        .collect();
    (kept, asked)
}

/// The first `max` scrolls of a plan, and nothing else.
pub(super) fn scroll_only(actions: Vec<Action>, max: usize) -> Vec<Action> {
    actions.into_iter().filter(|action| matches!(action.kind, Kind::Scroll { .. })).take(max).collect()
}

/// The most regions of a page the run brings into view at its end for the lines its answer was read from: each is kept in a
/// picture of its own.

/// Where to scroll at the end so that each region of the page the answer was read from is on the screen for the person, a third of
/// the way down the view: one scroll for each distinct region (a node that is within half a screen of one already kept is in it), the
/// first lines first, up to `MAX_CLOSING_FRAMES`. The nodes are the ones the lines held were found on (`gate::hold_for_source`), not
/// the numbers the model wrote. None for a look with no map, and for lines already in view.
pub(super) fn source_scrolls(s: &Session, obs: &Observation) -> Vec<Kind> {
    let Some(page) = obs.page.as_ref() else { return Vec::new() };
    let mut kept: Vec<f64> = Vec::new();
    let mut out = Vec::new();
    for id in &s.source_nodes {
        let Some(node) = page.nodes.iter().find(|node| node.id == *id) else { continue };
        let Some(to) = bring_into_view(node, &obs.viewport) else { continue };
        if kept.iter().any(|have| (have - to).abs() < obs.viewport.height as f64 / 2.0) {
            continue;
        }
        if let Some(kind) = scroll_into_view(node, page, &obs.viewport) {
            kept.push(to);
            out.push(kind);
        }
        if out.len() == MAX_CLOSING_FRAMES {
            break;
        }
    }
    out
}

/// The scroll that brings a node of the map onto the screen: the browser brings it into view in whatever part of the
/// page holds it (a list beside a map scrolls, the page does not), and the height, a third of the way down the view, is
/// for a node it cannot find again. A line read off the screen has no node behind it: the height alone. `None` when
/// the node is in view already.
pub(super) fn scroll_into_view(node: &crate::page::PageNode, page: &crate::page::PageMap, viewport: &observe::Viewport) -> Option<Kind> {
    let to = bring_into_view(node, viewport)?;
    let target = (!node.is_seen()).then(|| crate::anchor::target_of(node, &page.identity(node.id).map(|(_, identity)| identity).unwrap_or_default()));
    Some(Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(to), node: target })
}

/// Where to scroll so a node is on the screen, a third of the way down the view; `None` when
/// it is in view already.
pub(super) fn bring_into_view(node: &crate::page::PageNode, viewport: &observe::Viewport) -> Option<f64> {
    let top = viewport.scroll_y;
    let bottom = top + viewport.height as f64;
    if node.y >= top && node.y + node.h <= bottom {
        return None;
    }
    Some((node.y - viewport.height as f64 / 3.0).max(0.0))
}

/// The first failure in a step with no successful actions. A control a fill found as it should be, and left so, is none:
/// the same fill again would never be told that nothing comes of it.
pub(super) fn first_failure(results: &[ActionResult]) -> Option<&ActionResult> {
    let mut first = None;
    for result in results {
        if result.ok && result.skipped {
            continue;
        }
        if result.ok {
            return None;
        }
        if first.is_none() && !result.skipped && !result.unreached && !result.error.is_empty() {
            first = Some(result);
        }
    }
    first
}

pub(super) fn failed_attempt(s: &Session, obs: &Observation, results: &[ActionResult]) -> Option<FailedAttempt> {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let failed = first_failure(results)?;
    let action = s.by_id.get(&failed.id).map(|action| {
        let mut hash = DefaultHasher::new();
        if let Some(target) = &action.target {
            std::mem::discriminant(&action.kind).hash(&mut hash);
            target.identity().hash(&mut hash);
            target.frame.hash(&mut hash);
            if target.name.is_empty() {
                target.id.hash(&mut hash);
            }
        } else if let Ok(kind) = serde_json::to_string(&action.kind) {
            kind.hash(&mut hash);
        }
        hash.finish()
    });
    Some(FailedAttempt { error: failed.error.clone(), page: obs.url.clone(), tab: obs.tab_here(), action })
}
