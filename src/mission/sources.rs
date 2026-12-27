//! The sources of a mission's answer: the web pages its run looked at, newest first, each named by the title it had,
//! else by its host, as Sid's desktop lists them under an answer (`sidebar/sources.rs` in the app, which notes the pages
//! its window sees the run's tab go to). The runner of the platforms' missions (`Runs`) notes them from the run's own
//! looks at its pages.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use super::{Source, Told};
use crate::{
    action::Action,
    browse::web_address,
    conduct::{Cards, RunBrowser, RunHost},
    forms::{After, Filling, FormFill, PageForm},
    observe::{ActionResult, Observation},
    ports::{Browser, Error},
};

/// Sources an answer lists at most.
const SHOWN: usize = 6;
/// Pages kept at most.
const KEPT: usize = 20;

/// The web pages a run looked at, the latest last, each once, with the title it had.
#[derive(Clone, Default)]
pub(crate) struct Visited(Arc<Mutex<Vec<(String, String)>>>);

impl Visited {
    /// Keeps a web page the run looked at; a blank page or the browser's own is not one.
    pub(crate) fn note(&self, address: &str, title: &str) {
        if web_address(address).is_none() || !(address.starts_with("http://") || address.starts_with("https://")) {
            return;
        }
        let mut pages = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        pages.retain(|(known, _)| known != address);
        pages.push((address.to_owned(), title.trim().to_owned()));
        if pages.len() > KEPT {
            pages.remove(0);
        }
    }

    /// The latest pages, newest first, each named by its title, else by its host.
    pub(crate) fn sources(&self) -> Vec<Source> {
        let pages = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        pages
            .iter()
            .rev()
            .take(SHOWN)
            .map(|(address, title)| Source {
                label: if title.is_empty() {
                    url::Url::parse(address).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_else(|| address.clone())
                } else {
                    title.clone()
                },
                url: address.clone(),
            })
            .collect()
    }
}

/// The platform's host for a run, whose browsers note the pages they look at.
pub(crate) struct Noting {
    pub(crate) host: Box<dyn RunHost>,
    pub(crate) visited: Visited,
}

impl RunHost for Noting {
    fn page_in_view(&self) -> Option<(String, String)> {
        self.host.page_in_view()
    }

    fn browser(&self, tabs: bool, read_only: bool) -> Box<dyn RunBrowser> {
        Box::new(NotingBrowser { browser: self.host.browser(tabs, read_only), visited: self.visited.clone() })
    }

    fn on_sites(&self, sites: &[String], address: &str) -> bool {
        self.host.on_sites(sites, address)
    }

    fn cards(&self) -> Cards {
        self.host.cards()
    }
}

/// The platform's browser, as it was, noting the page of each look.
struct NotingBrowser {
    browser: Box<dyn RunBrowser>,
    visited: Visited,
}

impl Browser for NotingBrowser {
    fn observe(&mut self, survey: bool) -> Result<Observation, Error> {
        let observation = self.browser.observe(survey)?;
        self.visited.note(&observation.url, &observation.title);
        Ok(observation)
    }

    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        self.browser.act(actions)
    }
}

impl RunBrowser for NotingBrowser {
    fn take_research_write(&mut self) -> Option<crate::browse::ResearchWrite> {
        self.browser.take_research_write()
    }

    fn set_diagnostics(&mut self, log: crate::browse::Diagnostics) {
        self.browser.set_diagnostics(log);
    }

    fn stage_research(&mut self, batch: serde_json::Value) -> bool {
        self.browser.stage_research(batch)
    }

    fn tell(&self, told: Told) {
        self.browser.tell(told);
    }

    fn check(&self) -> Result<(), String> {
        self.browser.check()
    }

    fn wait(&self, duration: Duration) -> Result<(), String> {
        self.browser.wait(duration)
    }

    fn open(&mut self, url: &str) -> Result<(), Error> {
        self.browser.open(url)
    }

    fn shows(&self, url: &str) -> bool {
        self.browser.shows(url)
    }

    fn hide_cursor(&self) {
        self.browser.hide_cursor();
    }

    fn release_pickers(&mut self) {
        self.browser.release_pickers();
    }

    fn keep_secret(&self, key: &str, value: &str) {
        self.browser.keep_secret(key, value);
    }

    fn forget_secret(&self, key: &str) {
        self.browser.forget_secret(key);
    }

    fn mind_passwords(&self) {
        self.browser.mind_passwords();
    }

    fn forms(&mut self) -> Result<Vec<PageForm>, String> {
        self.browser.forms()
    }

    fn fill_form(&mut self, fill: &FormFill) -> Result<Filling, String> {
        self.browser.fill_form(fill)
    }

    fn after_form(&mut self, sent: &PageForm, limit: Duration) -> Result<After, String> {
        self.browser.after_form(sent, limit)
    }

    fn focus_survey(&mut self, focus: Vec<f64>) {
        self.browser.focus_survey(focus);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_web_pages_are_the_sources_newest_first_by_title_else_by_host() {
        let visited = Visited::default();
        visited.note("about:blank", "");
        visited.note("https://library.example/", "Town library");
        visited.note("https://library.example/hours", "  ");
        visited.note("https://library.example/", "Town library");
        assert_eq!(
            visited.sources(),
            [
                Source { label: "Town library".into(), url: "https://library.example/".into() },
                Source { label: "library.example".into(), url: "https://library.example/hours".into() },
            ]
        );
        for page in 0..30 {
            visited.note(&format!("https://example.org/{page}"), "");
        }
        let sources = visited.sources();
        assert_eq!(sources.len(), SHOWN);
        assert_eq!(sources[0].url, "https://example.org/29");
    }
}
