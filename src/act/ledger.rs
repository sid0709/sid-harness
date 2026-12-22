//! What the run has filled in, field by field: a table the model reads at every look.
//!
//! A long form is answered over many pages and many steps, and the history folds the early ones
//! away. A question asked again on page six ("expected salary", asked on page one) is then
//! answered from memory, and memory drifts. The table is made from the results of the run's own
//! actions, so it says what was typed and where, never what the model meant to type; it is shown
//! whole at every look and is not kept in the history, where a copy of it at every step would be
//! the history's largest part.

use serde::{Deserialize, Serialize};

use crate::action::{self, Action, Kind};
use crate::model;
use crate::observe::{ActionResult, Observation, without_fragment};
use crate::session::Session;

/// The most characters of a value the table shows.
const MAX_VALUE_CHARS: usize = 100;
/// The most characters of a page's name the table shows.
const MAX_PAGE_CHARS: usize = 48;
/// The most entries the run keeps, the oldest dropped first; and the most the table shows.
const MAX_KEPT: usize = 80;
const MAX_SHOWN: usize = 40;

/// What a typed or chosen value is shown as when the model must not read it back.
pub const PRIVATE: &str = "[private]";

/// One field the run filled in, as its action reported.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Filled {
    /// The field, as the model labelled it or as the page names it.
    pub label: String,
    /// The value typed or chosen; `vault:<key>` for a value from the person's vault, which the
    /// model never reads; `[private]` for a secret.
    pub value: String,
    /// The page it was filled on: its title, else its address.
    pub page: String,
    /// The address of that page without its fragment, to tell two pages of the same title apart.
    pub url: String,
    /// The step that planned it.
    pub step: u32,
    /// The whole of a typed text that `value` cuts short, for what a run could keep (`learn.rs`);
    /// empty when `value` is whole.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub full: String,
}

/// A fill a plan holds until the action it belongs to is reported done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    pub action: String,
    pub label: String,
    pub value: String,
    pub step: u32,
    #[serde(default)]
    pub full: String,
}

/// The fills of a plan: each typed or chosen value with the field the control before it named.
/// A field is known by the label the model gave the click that took hold of it, else by the name
/// the map gives the node; a value with no field to name is left out, since the table would say
/// nothing of it.
pub fn fills_of(planned: &[Action], step: u32) -> Vec<Fill> {
    let mut out = Vec::new();
    let mut label = String::new();
    for action in planned {
        // An entry of a fill names the control it is for itself: one of its own, not the one before it.
        if action.entry.is_some() {
            label = action.label.trim().to_string();
        }
        if action.point().is_some() {
            label = if !action.label.trim().is_empty() {
                action.label.trim().to_string()
            } else {
                action.target.as_ref().map(|target| target.name.trim().to_string()).unwrap_or_default()
            };
            continue;
        }
        let mut full = String::new();
        let value = match &action.kind {
            Kind::Type { vault: Some(key), .. } => format!("vault:{key}"),
            Kind::Type { secret: true, .. } => PRIVATE.to_string(),
            Kind::Type { text, .. } => {
                let whole = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if whole.chars().count() > MAX_VALUE_CHARS {
                    full = whole.clone();
                }
                model::clip_text(&whole, MAX_VALUE_CHARS)
            }
            Kind::Choose { option, .. } => model::clip_text(option.trim(), MAX_VALUE_CHARS),
            _ => continue,
        };
        if let Some(target) = &action.target {
            label = target.name.trim().to_owned();
        }
        if label.is_empty() || value.is_empty() {
            continue;
        }
        out.push(Fill { action: action.id.clone(), label: std::mem::take(&mut label), value, step, full });
    }
    out
}

/// The table, for the model: the fields filled so far, by page, newest last.
pub fn table(filled: &[Filled]) -> String {
    if filled.is_empty() {
        return String::new();
    }
    let shown = &filled[filled.len().saturating_sub(MAX_SHOWN)..];
    let mut out = String::from("What you have filled in so far, from what your own actions did (when a question comes again, answer it as you did here; the map shows what the page holds now, and it wins):\n");
    if shown.len() < filled.len() {
        out.push_str(&format!("(and {} earlier ones, not shown)\n", filled.len() - shown.len()));
    }
    let mut page = None;
    for entry in shown {
        if page != Some((&entry.page, &entry.url)) {
            out.push_str(&format!("On {:?}:\n", entry.page));
            page = Some((&entry.page, &entry.url));
        }
        out.push_str(&format!("- {}: {}\n", entry.label, entry.value));
    }
    out
}

impl Session {
    /// Holds the fills of a plan until their actions are reported.
    pub(crate) fn note_fills_planned(&mut self, planned: &[Action]) {
        let step = self.step + 1;
        self.fill_pending.extend(fills_of(planned, step));
        // A plan the model made again drops the rest of the one before it: fills of actions that
        // were never sent would otherwise wait for ever.
        let keep = self.fill_pending.len().saturating_sub(MAX_KEPT);
        self.fill_pending.drain(..keep);
    }

    /// Whether the run filled a field of this page: a fill in the table, made on its address. A
    /// page the run only looked things up on, or typed a search into before it went on, is no
    /// form of the run's.
    pub(crate) fn filled_on(&self, url: &str) -> bool {
        let here = without_fragment(url);
        self.ledger.iter().any(|fill| fill.url == here)
    }

    /// The forms of the page in view that the run filled a field of: the form of each field the page lists that a fill
    /// made on its address names (`RequiredField::form`). Empty when no fill names a field the page lists, and then no
    /// form of the page can be told from another.
    pub(crate) fn forms_filled(&self, obs: &Observation) -> std::collections::BTreeSet<String> {
        let here = without_fragment(&obs.url);
        obs.required
            .iter()
            .filter(|field| self.ledger.iter().any(|fill| fill.url == here && action::labels_agree(&fill.label, &field.label)))
            .map(|field| field.form.clone())
            .collect()
    }

    /// Enters in the table the fills whose actions were done, on the page that reported them.
    /// An action that failed, or reached no control, filled nothing, and its fill is dropped.
    pub(crate) fn note_filled(&mut self, results: &[ActionResult], obs: &Observation) {
        if self.fill_pending.is_empty() {
            return;
        }
        let page = if obs.title.trim().is_empty() { obs.url.trim().to_string() } else { obs.title.trim().to_string() };
        let page = if page.is_empty() { "this page".to_string() } else { model::clip_text(&page, MAX_PAGE_CHARS) };
        let url = without_fragment(&obs.url).to_string();
        for result in results {
            let Some(at) = self.fill_pending.iter().position(|fill| fill.action == result.id) else { continue };
            let fill = self.fill_pending.remove(at);
            if !result.ok || result.unreached {
                continue;
            }
            let entry = Filled { label: fill.label, value: fill.value, page: page.clone(), url: url.clone(), step: fill.step, full: fill.full };
            // The same field on the same page, filled again, is one entry with the newest value.
            match self.ledger.iter_mut().find(|had| had.url == entry.url && action::labels_agree(&had.label, &entry.label)) {
                Some(had) => *had = entry,
                None => self.ledger.push(entry),
            }
        }
        let over = self.ledger.len().saturating_sub(MAX_KEPT);
        self.ledger.drain(..over);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Target;

    fn click(id: &str, label: &str) -> Action {
        let mut action = Action::new(id, Kind::Click { x: 10.0, y: 10.0, modifiers: String::new() });
        action.label = label.to_string();
        action
    }

    fn typed(id: &str, text: &str) -> Action {
        Action::new(id, Kind::Type { text: text.to_string(), secret: false, vault: None })
    }

    #[test]
    fn a_value_is_filed_under_the_field_the_control_before_it_named() {
        let mut by_node = Action::new("s1a5", Kind::Click { x: 0.0, y: 0.0, modifiers: String::new() });
        by_node.target = Some(Target { id: 7, role: "combobox".into(), name: "Country".into(), ..Default::default() });
        let plan = vec![
            click("s1a1", "First name"),
            typed("s1a2", "  Jane\n "),
            click("s1a3", "Password"),
            Action::new("s1a4", Kind::Type { text: "hunter2".into(), secret: true, vault: None }),
            by_node,
            Action::new("s1a6", Kind::Choose { option: "Germany".into(), hint: String::new() }),
            click("s1a7", "National ID"),
            Action::new("s1a8", Kind::Type { text: String::new(), secret: true, vault: Some("national_id".into()) }),
            typed("s1a9", "typed with no field before it taken"),
        ];
        let fills = fills_of(&plan, 1);
        let seen: Vec<(&str, &str, &str)> = fills.iter().map(|f| (f.action.as_str(), f.label.as_str(), f.value.as_str())).collect();
        assert_eq!(
            seen,
            vec![("s1a2", "First name", "Jane"), ("s1a4", "Password", PRIVATE), ("s1a6", "Country", "Germany"), ("s1a8", "National ID", "vault:national_id")]
        );
    }

    #[test]
    fn a_long_value_is_cut_and_the_table_groups_by_page() {
        let filled = vec![
            Filled { label: "First name".into(), value: "Jane".into(), page: "Apply · 1".into(), url: "https://j.test/1".into(), step: 1, full: String::new() },
            Filled { label: "Salary".into(), value: "85000".into(), page: "Apply · 1".into(), url: "https://j.test/1".into(), step: 2, full: String::new() },
            Filled { label: "Country".into(), value: "Germany".into(), page: "Apply · 2".into(), url: "https://j.test/2".into(), step: 3, full: String::new() },
        ];
        let text = table(&filled);
        assert!(text.starts_with("What you have filled in so far"), "{text}");
        assert!(text.contains("On \"Apply · 1\":\n- First name: Jane\n- Salary: 85000\nOn \"Apply · 2\":\n- Country: Germany\n"), "{text}");
        assert_eq!(table(&[]), "");
        let many: Vec<Filled> = (0..60).map(|i| Filled { label: format!("Field {i}"), value: "v".into(), page: "P".into(), url: "u".into(), step: i, full: String::new() }).collect();
        let text = table(&many);
        assert!(text.contains("(and 20 earlier ones, not shown)") && text.contains("Field 59") && !text.contains("Field 19:"), "{text}");
        let long = fills_of(&[click("a", "About you"), typed("b", &"word ".repeat(80))], 1);
        assert!(long[0].value.chars().count() <= MAX_VALUE_CHARS);
    }
}
