//! Pages read out of sight, at once, while the run's tab stays as it is. Moved from Sid's desktop browser
//! (`browser/research.rs`) as it was.

use std::{
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use time::format_description::well_known::Rfc3339;

use super::Tab;
use crate::{
    browse::{BLANK, PageId, web_address},
    observe::{Observation, ReadPage},
};

const READ_TIMEOUT: Duration = Duration::from_secs(25);

impl Tab {
    pub(super) fn read_pages(&mut self, urls: &[String]) -> Result<String, String> {
        if urls.is_empty() || urls.len() > crate::model::MAX_READ_PAGES {
            return Err(format!("Request between 1 and {} pages.", crate::model::MAX_READ_PAGES));
        }
        if !self.tabs {
            return Err("Background reading is unavailable in this run.".into());
        }
        let addresses = urls
            .iter()
            .map(|url| {
                web_address(url)
                    .filter(|address| address != BLANK)
                    .ok_or_else(|| {
                        "Background reading requires HTTP or HTTPS addresses.".to_owned()
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let batch = Instant::now();
        let opened = self.page.open_research(addresses.clone());
        self.diagnostic(serde_json::json!({"phase":"research.open","requested":addresses.len(),
            "elapsedMs":batch.elapsed().as_millis(),"ok":opened.is_ok()}));
        if let Err(error) = opened {
            self.page.close_research();
            return Err(error.into());
        }
        let pages = thread::scope(|scope| {
            let browser = &*self;
            let reads: Vec<_> = addresses
                .iter()
                .enumerate()
                .map(|(index, address)| thread::Builder::new().spawn_scoped(scope, move || browser.read_page(index, address)))
                .collect();
            reads
                .into_iter()
                .zip(&addresses)
                .map(|(read, address)| {
                    read.ok().and_then(|reader| reader.join().ok()).unwrap_or_else(|| ReadPage {
                        asked: address.clone(),
                        note: "The browser could not read this page.".into(),
                        ..Default::default()
                    })
                })
                .collect::<Vec<_>>()
        });
        self.page.close_research();
        self.check()?;
        let count = pages.iter().filter(|page| page.was_read()).count();
        self.diagnostic(serde_json::json!({"phase":"research.browser","elapsedMs":batch.elapsed().as_millis(),
            "requested":addresses.len(),"read":count}));
        self.pages_read.extend(pages);
        if count == 0 {
            Err("None of the requested pages could be read in the background.".into())
        } else {
            Ok(format!(
                "Read {count} of {} pages. The current tab stayed open.",
                urls.len()
            ))
        }
    }

    fn read_page(&self, index: usize, address: &str) -> ReadPage {
        let started = Instant::now();
        let page = PageId::Research(index);
        let inspect = || -> Result<ReadPage, String> {
            let frame = self.page.frame(page)?;
            if let Some(failure) = frame.load_failure {
                return Ok(ReadPage { asked: address.to_owned(), note: failure, ..Default::default() });
            }
            self.page.ready(page)?;
            let value = self.page.script(page, "snapshot", Value::Null)?;
            let snapshot: Observation =
                serde_json::from_value(value).map_err(|_| "The document is not ready to read.")?;
            if web_address(&snapshot.url).is_none()
                || snapshot.load.as_ref().is_some_and(|load| !load.drawn || (!load.idle && started.elapsed() < Duration::from_secs(2)))
                || snapshot
                    .page
                    .as_ref()
                    .is_none_or(|page| page.nodes.is_empty())
            {
                return Err("The page did not show readable content.".into());
            }
            if let Some(check) = crate::skill::verification::detect(&snapshot).filter(|c| c.blocked()) {
                if check.check == crate::skill::verification::Check::Checking && started.elapsed() < Duration::from_secs(4) {
                    return Err("Verification pending.".into());
                }
                self.diagnostic(serde_json::json!({"phase":"research.verification","index":index,"provider":check.skill}));
                return Ok(ReadPage { asked: address.to_owned(), url: snapshot.url,
                    note: "Human verification required. Skip this source and continue with the others.".into(), ..Default::default() });
            }
            let measured = self.page.script(page, "measure", Value::Null)?;
            if measured["url"].as_str() != Some(&snapshot.url) {
                return Err("The address changed while the page was being read.".into());
            }
            Ok(ReadPage {
                asked: address.to_owned(),
                url: snapshot.url,
                title: snapshot.title,
                page: snapshot.page,
                note: time::OffsetDateTime::now_utc()
                    .format(&Rfc3339)
                    .map_or_else(|_| String::new(), |now| format!("Observed at {now}.")),
                ..Default::default()
            })
        };
        let mut attempts = 0;
        let result = loop {
            attempts += 1;
            match inspect() {
                Ok(page) => break page,
                Err(error)
                    if started.elapsed() >= READ_TIMEOUT
                        || self.wait(Duration::from_millis(220)).is_err() =>
                {
                    break ReadPage {
                        asked: address.to_owned(),
                        note: error,
                        ..Default::default()
                    };
                }
                Err(_) => {}
            }
        };
        self.diagnostic(serde_json::json!({"phase":"research.page","index":index,"attempts":attempts,
            "elapsedMs":started.elapsed().as_millis(),"ok":result.was_read(),
            "failure":(!result.was_read()).then(||crate::conduct::diagnostics::reason(&result.note))}));
        result
    }
}
