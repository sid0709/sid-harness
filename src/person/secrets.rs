//! The words of the private notes a run was handed, kept apart in memory by key, and taken out of what the page
//! reports, so that no look the model reads holds what the run typed. The platform hands them over (Sid's window,
//! from its `memory-vault`); the run's browser types them by key. Moved from Sid's `memory-vault` (`agent/secrets.rs`)
//! as it was.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use serde_json::Value;
use crate::observe::{ActionResult, Observation};

/// What a secret is replaced by in what the page reports.
pub const PRIVATE: &str = "[private]";
/// The fewest characters a value must have to be taken out of what the page reports: a shorter
/// one would tear words and numbers that only happen to contain it.
const MIN_SCRUBBED: usize = 4;
/// The values of the private notes, by key, in memory only. Shared between the run and the window
/// that hands it a detail the person gave privately.
#[derive(Clone, Default)]
pub struct Secrets {
    values: Arc<Mutex<BTreeMap<String, String>>>,
}

impl Secrets {
    /// Takes the values sent, for the keys sent; values from before stay for the other keys.
    pub fn set(&self, values: BTreeMap<String, String>) {
        self.held().extend(values);
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.held().get(key).cloned()
    }

    fn held(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
        self.values
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes every value out of a text, leaving `[private]`.
    pub fn scrub_text(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for value in self
            .held()
            .values()
            .filter(|value| value.chars().count() >= MIN_SCRUBBED)
        {
            if out.contains(value.as_str()) {
                out = out.replace(value.as_str(), PRIVATE);
            }
        }
        out
    }

    /// Takes every value out of everything a look says in words: the page map, the focused field,
    /// the notes, the results of the actions. Pictures (data URLs) are left alone.
    pub fn scrub(&self, observation: &mut Observation) {
        if self
            .held()
            .values()
            .all(|value| value.chars().count() < MIN_SCRUBBED)
        {
            return;
        }
        let Ok(mut value) = serde_json::to_value(&*observation) else {
            return;
        };
        if self.scrub_value(&mut value)
            && let Ok(clean) = serde_json::from_value::<Observation>(value)
        {
            *observation = clean;
        }
    }

    /// Takes every value out of what became of the actions.
    pub fn scrub_results(&self, results: &mut [ActionResult]) {
        for result in results {
            result.detail = self.scrub_text(&result.detail);
            result.error = self.scrub_text(&result.error);
            // What an action did to the page names the controls it added or removed, which can
            // echo what was typed (a chip, an alert).
            result.effect = self.scrub_text(&result.effect);
        }
    }

    fn scrub_value(&self, value: &mut Value) -> bool {
        match value {
            Value::String(text) if !text.starts_with("data:") => {
                let clean = self.scrub_text(text);
                let changed = clean != *text;
                if changed {
                    *text = clean;
                }
                changed
            }
            Value::Array(items) => items
                .iter_mut()
                .fold(false, |changed, item| self.scrub_value(item) | changed),
            Value::Object(map) => map
                .values_mut()
                .fold(false, |changed, item| self.scrub_value(item) | changed),
            _ => false,
        }
    }
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secrets({} held)", self.held().len())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::{
        observe::Focus,
        page::{PageMap, PageNode},
    };

    #[test]
    fn what_the_page_reports_of_a_typed_secret_is_taken_out_and_pictures_are_not_touched() {
        let secrets = Secrets::default();
        secrets.set(BTreeMap::from([
            ("national_id".to_owned(), "123-45-6789".to_owned()),
            ("short".to_owned(), "ab".to_owned()),
        ]));
        let mut observation = Observation {
            screenshot: "data:image/png;base64,MTIzLTQ1LTY3ODk=".into(),
            url: "https://jobs.test/apply?ref=123-45-6789".into(),
            focus: Some(Focus {
                tag: "input".into(),
                label: "National ID".into(),
                value: "123-45-6789".into(),
                ..Default::default()
            }),
            notes: vec!["The field shows 123-45-6789 now.".into()],
            page: Some(PageMap {
                nodes: vec![
                    PageNode {
                        id: 3,
                        role: "textbox".into(),
                        name: "National ID".into(),
                        value: "123-45-6789".into(),
                        ..Default::default()
                    },
                    PageNode {
                        id: 4,
                        role: "text".into(),
                        name: "A label about abc".into(),
                        ..Default::default()
                    },
                ],
            }),
            ..Default::default()
        };
        secrets.scrub(&mut observation);
        assert!(
            !serde_json::to_string(&observation)
                .unwrap()
                .contains("123-45-6789")
        );
        assert_eq!(observation.focus.as_ref().unwrap().value, PRIVATE);
        assert_eq!(
            observation.page.as_ref().unwrap().nodes[1].name,
            "A label about abc"
        );
        assert_eq!(
            observation.screenshot,
            "data:image/png;base64,MTIzLTQ1LTY3ODk="
        );
        let mut results = [ActionResult {
            id: "s1".into(),
            ok: true,
            detail: "typed 11 characters: 123-45-6789".into(),
            ..Default::default()
        }];
        secrets.scrub_results(&mut results);
        assert_eq!(results[0].detail, "typed 11 characters: [private]");
        assert_eq!(format!("{secrets:?}"), "Secrets(2 held)");
    }
}
