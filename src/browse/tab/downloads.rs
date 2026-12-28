//! The files the run's page gives (`Page::downloads`): each that has come is kept among the files of the chat, and the run is told
//! what it is called there. One the run asked for (`Kind::Download`) is waited for; one that a click brought is told at the look
//! after it.

use std::{
    collections::HashSet,
    sync::{MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use super::Tab;
use crate::{
    browse::{BLANK, Download, Fetched, web_address},
    work::WorkFile,
};

/// How long a look waits for a file that just began to come: most are there at once, and a look that found it saves the run one.
const SOON: Duration = Duration::from_millis(1_500);
/// How long the run waits for a file it asked for to begin, and to be whole. One that takes longer goes on beside the run.
const BEGINS: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 10_000 });
const WHOLE: Duration = Duration::from_millis(if cfg!(test) { 600 } else { 30_000 });
const BETWEEN_ASKS: Duration = Duration::from_millis(60);

const NO_FILES: &str = "this run has no folder to keep files in";

/// The downloads that need nothing more, and those a look has waited for or told of, by the platform's names for them.
#[derive(Default)]
pub(super) struct Known {
    told: HashSet<String>,
    waited: HashSet<String>,
}

/// A file that was asked for: kept among the files of the chat, or still on its way, with the words for that.
pub(super) enum Came {
    Kept(WorkFile),
    Coming(String),
}

impl Tab {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.downloads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the page downloaded before the run is none of the run's.
    pub(super) fn know_downloads(&mut self) {
        let told = self.listed().into_iter().map(|download| download.id).collect();
        self.known().told = told;
    }

    fn listed(&self) -> Vec<Download> {
        self.page.downloads().unwrap_or_default()
    }

    /// Takes in the files that came since the last look, and says a line of each for the look's notes: that it is there, that it
    /// is still coming, or why it did not come.
    pub(super) fn take_downloads(&mut self) -> Result<Vec<String>, String> {
        if self.files.is_none() {
            return Ok(Vec::new());
        }
        let mut notes = Vec::new();
        let until = Instant::now() + SOON;
        loop {
            let mut coming = Vec::new();
            let mut wait = false;
            for download in self.listed() {
                if self.known().told.contains(&download.id) {
                    continue;
                }
                match &download.state {
                    Fetched::Coming(part) => {
                        wait |= !self.known().waited.contains(&download.id);
                        coming.push((download.id, still(&download.name, *part)));
                    }
                    // Said once: the person may keep it at any time, and then it comes as any other.
                    Fetched::Held(why) => {
                        if self.known().waited.insert(download.id) {
                            notes.push(held(&download.name, why));
                        }
                    }
                    _ => notes.push(match self.settle(&download) {
                        Ok(kept) => format!("Downloaded, and among FILES now: {}", kept.line()),
                        Err(why) => format!("The download of {:?} did not come: {why}", download.name),
                    }),
                }
            }
            if !wait || Instant::now() >= until {
                self.known().waited.extend(coming.iter().map(|(id, _)| id.clone()));
                notes.extend(coming.into_iter().map(|(_, line)| line));
                return Ok(notes);
            }
            self.wait(BETWEEN_ASKS)?;
        }
    }

    /// Downloads the file at `url`, and says what it is called among the files.
    pub(super) fn download(&self, url: &str) -> Result<String, String> {
        Ok(match self.fetch_file(url)? {
            Came::Kept(kept) => format!("kept among FILES: {}", kept.line()),
            Came::Coming(still) => still,
        })
    }

    /// Downloads the file at `url` with the browser's own login, and waits for it.
    pub(super) fn fetch_file(&self, url: &str) -> Result<Came, String> {
        if self.files.is_none() {
            return Err(NO_FILES.into());
        }
        let url = web_address(url).filter(|url| url != BLANK).ok_or_else(|| "a file is downloaded from an HTTP or HTTPS address".to_owned())?;
        let before: HashSet<String> = self.listed().into_iter().map(|download| download.id).collect();
        self.page.download(&url)?;
        let started = Instant::now();
        loop {
            self.wait(BETWEEN_ASKS)?;
            let mine = self.listed().into_iter().find(|download| !before.contains(&download.id));
            match mine {
                Some(download) => match download.state {
                    Fetched::Coming(part) if started.elapsed() >= WHOLE => {
                        self.known().waited.insert(download.id);
                        return Ok(Came::Coming(still(&download.name, part)));
                    }
                    Fetched::Coming(_) => {}
                    Fetched::Held(why) => {
                        self.known().waited.insert(download.id);
                        return Err(held(&download.name, &why));
                    }
                    _ => return self.settle(&download).map(Came::Kept),
                },
                None if started.elapsed() >= BEGINS => return Err(format!("the browser began no download of {url}: the address may show a page, or ask for a sign-in, instead of giving a file")),
                None => {}
            }
        }
    }

    /// Keeps a download that ended, or says why there is no file of it; it is not told again.
    fn settle(&self, download: &Download) -> Result<WorkFile, String> {
        self.known().told.insert(download.id.clone());
        match &download.state {
            Fetched::Kept(path) => {
                let from = download.url.split(['?', '#']).next().unwrap_or_default();
                let files = self.files.as_ref().ok_or(NO_FILES)?;
                files.save(path, &download.name, &format!("from {from}"))
            }
            Fetched::Not(why) => Err(why.clone()),
            Fetched::Coming(_) | Fetched::Held(_) => Err("it is not there yet".into()),
        }
    }
}

fn held(name: &str, why: &str) -> String {
    format!("The browser holds the download of {name:?} until the person keeps it ({why}): once they do, it comes among FILES")
}

fn still(name: &str, part: Option<u8>) -> String {
    let part = part.map(|part| format!(", {part}% of it there")).unwrap_or_default();
    format!("{name:?} is still downloading{part}: it comes among FILES when it is whole, and a later look says so")
}
