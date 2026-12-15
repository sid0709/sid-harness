//! One chat's thread, kept as the reference runner keeps it: what the person said and how each
//! run ended, told to the next run's router, intake, models and browser
//! (`crate::thread`). It lasts as long as the chat does.

use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;
use crate::thread::{Carried, Digest, Item, Line, Page, Plan, Rendered, Thread, Via};

#[derive(Clone, Default)]
pub struct Chat(Arc<Mutex<Thread>>);

/// How a run ended, as its chat keeps it.
#[derive(Clone, Debug, Default)]
pub struct Ending {
    /// The route the router took, when it gave one.
    pub route: Option<String>,
    /// What answered: `talk`, `apps`, `image`, `browser`, `content` or `runner`.
    pub by: &'static str,
    /// `done`, `need_person`, `stuck` or `failed`.
    pub status: &'static str,
    pub text: String,
    pub page: (String, String),
    /// The lines of the page the answer was read from.
    pub quotes: Vec<String>,
    pub assumed: Vec<String>,
    pub stop: Option<Value>,
    pub seconds: f64,
    pub cost: f64,
    pub carried: Option<Carried>,
}

impl Chat {
    /// The lines of the thread so far, for a file or a log.
    pub fn snapshot(&self) -> Vec<Line> {
        self.lock().lines.clone()
    }

    /// Whether nothing was said in the chat yet.
    pub fn is_empty(&self) -> bool {
        self.lock().lines.is_empty()
    }

    /// A chat taken up again from the lines a file kept.
    pub fn restored(lines: Vec<Line>) -> Self {
        Self(Arc::new(Mutex::new(Thread {
            lines,
            ..Thread::default()
        })))
    }

    pub fn render(&self) -> Rendered {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        self.lock().render(now)
    }

    /// What a summary is to be written from, when the chat has grown long enough to want one.
    pub fn compaction(&self) -> Option<Plan> {
        self.lock().compaction()
    }

    pub fn said(&self, run: &str, via: Via, text: &str) {
        self.push(
            run,
            Item::User {
                via,
                text: text.to_owned(),
            },
        );
    }

    /// One call that was not the browser's, such as what was picked on a page.
    pub fn tool(&self, run: &str, name: &str, args: Value, digest: Digest) {
        self.push(
            run,
            Item::Tool {
                name: name.into(),
                conn: "page".into(),
                args,
                ok: true,
                digest,
            },
        );
    }

    pub fn ended(&self, run: &str, ending: Ending) {
        let (url, title) = ending.page;
        self.push(
            run,
            Item::Agent {
                route: ending.route,
                by: ending.by.into(),
                status: ending.status.into(),
                text: ending.text,
                page: Page { url, title },
                quotes: ending.quotes,
                assumed: ending.assumed,
                stop: ending.stop,
                seconds: ending.seconds,
                cost: ending.cost,
                carried: ending.carried.filter(|carried| !carried.is_empty()),
            },
        );
    }

    pub fn summarized(&self, run: &str, text: String, plan: &Plan, model: &str) {
        self.push(
            run,
            Item::Summary {
                text,
                keep_from: plan.keep_from.clone(),
                covered: plan.covered,
                model: model.into(),
            },
        );
    }

    fn push(&self, run: &str, item: Item) {
        self.lock()
            .lines
            .push(Line::new(run, item, SystemTime::now()));
    }

    fn lock(&self) -> MutexGuard<'_, Thread> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_run_is_told_the_turns_and_a_follow_up_what_waits() {
        let chat = Chat::default();
        assert_eq!(chat.render(), Rendered::default());
        chat.said("one", Via::Chat, "Book a table for two");
        chat.ended(
            "one",
            Ending {
                route: Some("act".into()),
                by: "browser",
                status: "need_person",
                text: "Which day?".into(),
                carried: Some(Carried {
                    summary: "Book a table".into(),
                    done_when: String::new(),
                    allow: Default::default(),
                }),
                ..Ending::default()
            },
        );
        let told = chat.render();
        assert!(
            told.browser.contains("Book a table for two"),
            "{}",
            told.browser
        );
        assert_eq!(told.waiting.as_deref(), Some("Which day?"));
        assert_eq!(told.prior.map(|prior| prior.route), Some("act".into()));
        assert_eq!(
            told.carried.map(|carried| carried.summary),
            Some("Book a table".into())
        );
    }
}
