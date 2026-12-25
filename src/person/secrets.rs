//! The words of the private notes a run was handed, kept apart in memory by key, and taken out of what the page
//! reports, so that no look the model reads holds what the run typed. The platform hands them over (Sid's window,
//! from its `memory-vault`); the run's browser types them by key. Moved from Sid's `memory-vault` (`agent/secrets.rs`)
//! as it was.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

mod fields;
mod paint;
#[cfg(test)]
mod painted;
mod spellings;

pub use paint::{PageBox, cover};

use serde_json::Value;
use zeroize::Zeroizing;

use crate::keys::KeyValues;
use crate::observe::{ActionResult, Observation, without_fragment};

/// What a secret is replaced by in what the page reports.
pub const PRIVATE: &str = "[private]";
/// The fewest characters a value must have to be taken out of what the page reports: a shorter
/// one would tear words and numbers that only happen to contain it.
const MIN_SCRUBBED: usize = 4;
/// The values of the private notes, by key, in memory only, and wiped when the last copy of them is dropped. Shared
/// between the run and the window that hands it a detail the person gave privately. A value of the person's Key Vault
/// (`keys`) is read from the platform's store at the moment the run types it, and held from then on, to be taken out of
/// what the page reports.
#[derive(Clone, Default)]
pub struct Secrets {
    values: Arc<Mutex<BTreeMap<String, Zeroizing<String>>>>,
    /// Where the values of the Key Vault are read: the platform's store; none where it keeps no Key Vault.
    keys: Option<Arc<dyn KeyValues>>,
    /// The fields a value was typed into, by the address of their page: painted over while the page stays the same,
    /// whether or not the map can read what they show (a payment field in another site's frame).
    typed: Arc<Mutex<Vec<(String, PageBox)>>>,
}

impl Secrets {
    /// Secrets that read the values of the person's Key Vault from `keys` when they are typed.
    pub fn with_keys(keys: Arc<dyn KeyValues>) -> Self {
        Secrets { keys: Some(keys), ..Secrets::default() }
    }

    /// Takes the values sent, for the keys sent; values from before stay for the other keys.
    pub fn set(&self, values: BTreeMap<String, String>) {
        self.held().extend(values.into_iter().map(|(key, value)| (key, Zeroizing::new(value))));
    }

    /// Lets go of the value of `key`, and wipes it: nothing can be typed by it any more, and nothing is taken out for it.
    pub fn forget(&self, key: &str) {
        self.held().remove(key);
    }

    /// The value of `key`: one held, or a part of the Key Vault (`key:<name>.<part>`) read now from the platform's
    /// store and held from then on.
    pub fn get(&self, key: &str) -> Option<String> {
        if let Some(value) = self.held().get(key) {
            return Some(value.as_str().to_owned());
        }
        let (name, part) = crate::keys::parse_reference(key)?;
        let value = self.keys.as_ref()?.value(name, part).filter(|value| !value.is_empty())?;
        let copy = value.as_str().to_owned();
        self.held().insert(key.to_owned(), value);
        Some(copy)
    }

    fn held(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Zeroizing<String>>> {
        self.values
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes every value out of a text, as it was kept and as a page writes it another way (`spellings`), leaving
    /// `[private]`.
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
            for (start, end) in spellings::find(&out, value).into_iter().rev() {
                out.replace_range(start..end, PRIVATE);
            }
        }
        out
    }

    /// Whether a text holds a value, however it is written.
    fn shows(&self, text: &str) -> bool {
        !text.is_empty() && self.scrub_text(text) != text
    }

    /// Keeps where a value was typed: a box of the page at `url`, painted over while the page stays the same.
    pub fn typed_into(&self, url: &str, place: PageBox) {
        let mut typed = self.typed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let url = without_fragment(url).to_owned();
        if !typed.iter().any(|(page, known)| *page == url && *known == place) {
            typed.push((url, place));
        }
    }

    /// A field of the page at `url` a value was typed into holds other words now.
    fn typed_over(&self, url: &str, place: PageBox) {
        let url = without_fragment(url);
        let mut typed = self.typed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        typed.retain(|(page, known)| page != url || !fields::near(known, &place));
    }

    /// Whether a value was typed anywhere.
    pub fn any_typed(&self) -> bool {
        !self.typed.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty()
    }

    /// Where a value was typed on the page at `url`.
    pub fn typed_on(&self, url: &str) -> Vec<PageBox> {
        let url = without_fragment(url);
        let typed = self.typed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        typed.iter().filter(|(page, _)| page == url).map(|(_, place)| *place).collect()
    }

    /// Takes every value out of everything a look says in words: the page map, the focused field, the notes, the
    /// results of the actions. Pictures (data URLs) are left as they are; the boxes that show a value are given back,
    /// for `paint` to fill once the person's own view of the tab has the picture as it is.
    pub fn scrub(&self, observation: &mut Observation) -> Vec<PageBox> {
        let shown = self.boxes(observation);
        let mut boxes = self.hide_fields(observation);
        boxes.extend(self.typed_on(&observation.url));
        for place in shown {
            if !boxes.contains(&place) {
                boxes.push(place);
            }
        }
        if self.held().values().all(|value| value.chars().count() < MIN_SCRUBBED) {
            return boxes;
        }
        let Ok(mut value) = serde_json::to_value(&*observation) else {
            return boxes;
        };
        if self.scrub_value(&mut value)
            && let Ok(clean) = serde_json::from_value::<Observation>(value)
        {
            *observation = clean;
        }
        boxes
    }

    /// Fills `boxes` (from `scrub`) in the look's pictures.
    pub fn paint(&self, observation: &mut Observation, boxes: &[PageBox]) {
        paint::paint(observation, boxes);
    }

    /// The boxes of the page that show a value: the nodes of the map whose words or value hold one, and the focused
    /// field that holds one.
    fn boxes(&self, observation: &Observation) -> Vec<PageBox> {
        let mut boxes: Vec<PageBox> = Vec::new();
        if let Some(page) = &observation.page {
            for node in &page.nodes {
                if (node.w > 0.0 && node.h > 0.0) && (self.shows(&node.value) || self.shows(&node.name)) {
                    boxes.push(PageBox { x: node.x, y: node.y, w: node.w, h: node.h });
                }
            }
        }
        if let Some(focus) = &observation.focus
            && self.shows(&focus.value)
            && let (Some(x), Some(y), Some(w), Some(h)) = (focus.x, focus.y, focus.w, focus.h)
        {
            boxes.push(PageBox { x, y, w, h });
        }
        boxes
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
        secrets.forget("national_id");
        assert_eq!((secrets.get("national_id"), secrets.scrub_text("123-45-6789")), (None, "123-45-6789".to_owned()), "let go, it is a word like any other");
    }
}
