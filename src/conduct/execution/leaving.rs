//! What a run still does as it ends or stops: its last scroll and look, the answers it offers to keep, and the yes-or-no
//! question it stopped on.

use super::*;
use crate::{action::Action, run::Step, task::StopReason};

/// How long a page the closing actions went to is given to draw before the screen is looked at.
const CLOSING_SETTLE: Duration = Duration::from_millis(700);

/// Does what a finished run still does on the page, such as a scroll to the line the answer was
/// read from, then looks once at the screen that leaves, which the run's folder keeps.
pub(super) fn close(
    agent: &Agent,
    id: &str,
    browser: &mut dyn RunBrowser,
    actions: &[Action],
    journey: &mut Journey,
) {
    for action in actions {
        if browser.act(std::slice::from_ref(action)).is_err() {
            return;
        }
    }
    if browser.wait(CLOSING_SETTLE).is_ok()
        && let Ok(look) = browser.observe(false)
    {
        agent.record_closing(id, &look.screenshot, &look.url, &look.title);
        journey.page = (look.url, look.title);
    }
    browser.hide_cursor();
}

/// Offers the person, once each, the answers the run typed that their vault does not have.
pub(super) fn offer(agent: &Agent, id: &str, browser: &dyn RunBrowser, offered: &mut HashSet<(String, String)>) {
    let new: Vec<_> = crate::learn::keepable(agent.proposals(id))
        .into_iter()
        .filter(|proposal| offered.insert((proposal.title.clone(), proposal.text.clone())))
        .collect();
    if !new.is_empty() {
        browser.tell(Told::Proposals(new));
    }
}

/// The yes-or-no question about the person a run stopped on, when it stopped for a detail the
/// vault does not have and asked it with no card of its own: it is answered with a button.
pub(in crate::conduct) fn stopped_on_fact(step: &Step) -> Option<String> {
    if step.status != Status::NeedPerson || step.stop.as_ref()?.reason != StopReason::MissingDetail
    {
        return None;
    }
    let open = step
        .report
        .as_ref()?
        .questions
        .iter()
        .rev()
        .find(|question| question.answer.is_none())?;
    (open.about.is_empty() && crate::run::is_yes_no(&open.text)).then(|| open.text.clone())
}
