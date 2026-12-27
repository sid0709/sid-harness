//! The draft of a web search, checked on its page before the run takes a step of its own.

use super::{super::DraftPage, *};
use crate::{
    lookup::Draft,
    observe::Observation,
    run::{Step, StepError},
    words::phrase,
};

/// Checks the search's draft on the page looked at. On the first look a draft the page does not
/// hold gets a second chance: on the page it came from, when the run may go there, or on this page
/// looked at again.
pub(super) fn check_draft(
    agent: &Agent,
    id: &str,
    browser: &mut dyn RunBrowser,
    observation: &mut Observation,
    draft: &Draft,
    first: bool,
    journey: &mut Journey,
) -> Result<Option<Step>, String> {
    let failed = |error: StepError| phrase("The draft could not be checked: {}", &[&error]);
    let ended = agent
        .check_draft(id, observation, draft, !first)
        .map_err(failed)?;
    if ended.is_some() || !first {
        return Ok(ended);
    }
    let results = std::mem::take(&mut observation.results);
    match journey.may_open(&observation.url, &draft.url) {
        DraftPage::Shown => {
            *observation = browser.observe(false).map_err(|error| error.message)?;
        }
        DraftPage::Open => {
            browser.open(&draft.url).map_err(|error| {
                phrase("The page of the draft could not be opened: {}", &[&error])
            })?;
            *observation = browser.observe(false).map_err(|error| error.message)?;
        }
        DraftPage::Elsewhere => {}
    }
    observation.results = results;
    journey.page = (observation.url.clone(), observation.title.clone());
    agent
        .check_draft(id, observation, draft, true)
        .map_err(failed)
}
