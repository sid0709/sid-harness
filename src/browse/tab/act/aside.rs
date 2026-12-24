//! What of a plan still goes out once the page in view is no longer the one the plan was made for. An action on a control of the page waits
//! for the next look. The run's tabs and what is read out of sight need no look, and go out where they were planned.
//!
//! So do several searches: the tab shows the results of the first, and the others are read out of sight beside it, all at once. The prompt
//! asks for all the independent searches in one answer, and only the first was ever made: 160 plans of the recorded runs lost 324
//! searches so (2026-12-24).

use super::*;

/// Said of a search whose results were read beside the page in view.
const ASIDE: &str = "Read the search results out of sight: they come below the page in view.";

/// Whether the action goes out though the page in view changed after the plan was made. `well`: everything before it did what it was to
/// do. A read that failed keeps no other from being made, and a script that may write, or a tab to go to, waits for the look then.
pub(super) fn goes_on(kind: &Kind, well: bool) -> bool {
    match kind {
        // A search opens in the tab. The ones that do not are taken together (`Tab::search_aside`).
        Kind::Search { .. } => false,
        Kind::Eval { write: true, .. } => well,
        kind => kind.out_of_sight() || kind.is_tab() && well,
    }
}

/// The address of the results of a web search.
pub(super) fn results_of(query: &str) -> Result<String, String> {
    let mut url = url::Url::parse("https://www.google.com/search").map_err(|err| err.to_string())?;
    url.query_pairs_mut().append_pair("q", query);
    Ok(url.to_string())
}

impl Tab {
    /// Reads the results of these searches out of sight, all at once, for the next look.
    pub(super) fn search_aside(&mut self, searches: &[Action]) -> Result<Vec<ActionResult>, Error> {
        let started = Instant::now();
        let mut results = Vec::with_capacity(searches.len());
        let mut addresses = Vec::new();
        for action in searches {
            let mut result = ActionResult { id: action.id.clone(), ..ActionResult::default() };
            match (self.barred(action)?, &action.kind) {
                (Some(why), _) => result.error = why,
                (None, Kind::Search { query }) => {
                    addresses.push(results_of(query).map_err(browser_error)?);
                    result.ok = true;
                }
                (None, _) => result.error = "This is no search.".into(),
            }
            results.push(result);
        }
        if addresses.is_empty() {
            return Ok(results);
        }
        self.teller.tell(Told::Action(t("Opening search results").into()));
        let before = self.pages_read.len();
        let read = self.read_pages(&addresses);
        let ms = started.elapsed().as_millis() as u64;
        for (at, result) in results.iter_mut().filter(|result| result.ok).enumerate() {
            result.ms = ms;
            match self.pages_read.get(before + at) {
                Some(page) if page.was_read() => result.detail = ASIDE.into(),
                page => {
                    result.ok = false;
                    result.error = page.map(|page| page.note.clone()).or_else(|| read.clone().err()).unwrap_or_default();
                }
            }
        }
        Ok(results)
    }
}
