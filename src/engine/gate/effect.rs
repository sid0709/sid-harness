//! What a click does beyond the page, where the person is to be asked first and the model did not say.
//!
//! A click is held on the word of the model that plans it (`Action::commit`), and a model that takes the button that pays for one
//! that goes on, or says nothing of it, pressed it with nobody asked. So in a run that must ask, the decision model reads each
//! click `hold_irreversible` would let go, all of a plan in one call: some 23% of the plans of 2026-12-15 to 21 hold one, and
//! such a call takes about half a second. A run that may do everything on its own asks nothing here.

use super::*;
use crate::ports::Answer;
use crate::task::Irreversible;

/// How likely it must be that a click does something the person is to be asked about.
const EFFECT_AT: f64 = 0.7;
const ASK_EFFECT_PREFIX: &str = "e";
const EFFECT_NOTHING: &str = "nothing";

/// What a click may do beyond the page, by the option the checker picks. Agreeing and certifying are left to the model's own
/// label: a cookie banner agrees too.
const EFFECTS: [(&str, Commit, &str); 5] = [
    ("pay", Commit::Pay, "Money moves, or is owed, by this click: it pays, places an order, books at a price, starts or renews a subscription."),
    ("delete", Commit::Delete, "Something that exists is deleted, removed or cancelled by this click."),
    ("send", Commit::Send, "Something goes out to someone by this click: a message, an application, a request, a filled form."),
    ("post", Commit::Post, "Something is published by this click, where others see it."),
    ("create_account", Commit::CreateAccount, "An account is made for the person by this click."),
];

/// The roles whose click sets, shows or leads to something and commits nothing: what they set goes out with a button.
const QUIET_ROLES: [&str; 17] = [
    "link", "option", "radio", "checkbox", "switch", "tab", "textbox", "searchbox", "combobox", "listbox", "slider", "spinbutton", "treeitem",
    "gridcell", "menuitemcheckbox", "menuitemradio", "heading",
];

impl Agent {
    /// Labels each click of the plan that the decision model reads as one the person is to be asked about, or keeps for
    /// themselves, and that carries no such label yet. When no model can be asked the model's own labels stand, and the log
    /// says so.
    pub(super) fn read_effects(&self, s: &mut Session, obs: &Observation, planned: &mut [Action]) {
        let guarded = |commit: Commit| commit.irreversible().is_some_and(|kind| s.task.allowance_on(&obs.url, &s.home, kind) != Allowance::Auto);
        let guards = guards(s, &obs.url);
        if guards.is_empty() {
            return;
        }
        let mut names: Vec<String> = Vec::new();
        for (at, action) in planned.iter().enumerate() {
            if !may_commit(action, planned.get(at + 1)) || guarded(action.commit) {
                continue;
            }
            let name = named(action);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if names.is_empty() {
            return;
        }
        let questions = names.iter().enumerate().map(|(at, name)| (effect_key(at), effect_question(name))).collect();
        let decision = Decision { state: page_state(obs, s.task.dom_mode(), false), questions, rule: "effect" };
        let Ok(verdicts) = self.decide_surely(s, decision, "what a click nobody labelled does beyond the page") else {
            self.log_event(s, "effect_unread", serde_json::json!({"clicks": names.len()}));
            return;
        };
        for (at, name) in names.iter().enumerate() {
            let Some((commit, sure)) = verdicts.answers.get(&effect_key(at)).and_then(|answer| effect_of(answer, &guards)) else { continue };
            for action in planned.iter_mut().filter(|action| matches!(action.kind, Kind::Click { .. }) && named(action) == *name) {
                self.log_event(s, "effect", serde_json::json!({"action": action.id, "said": action.commit, "read": commit, "sure": sure}));
                action.commit = commit;
            }
        }
    }
}

impl Agent {
    /// What pressing the button named `button` of a form does beyond the page, of what the person is to be asked about or keeps for themselves:
    /// nothing of it (`Some(None)`), or one of them. None when nobody could read it.
    pub(crate) fn read_press(&self, s: &mut Session, obs: &Observation, button: &str) -> Option<Option<Irreversible>> {
        let guards = guards(s, &obs.url);
        if guards.is_empty() {
            return Some(None);
        }
        let name = if button.trim().is_empty() { "button".to_string() } else { format!("button {:?}", button.trim()) };
        let decision = Decision { state: page_state(obs, s.task.dom_mode(), false), questions: BTreeMap::from([(effect_key(0), effect_question(&name))]), rule: "effect" };
        let verdicts = self.decide_surely(s, decision, "what the button of a form the person fills in does beyond the page").ok()?;
        let read = effect_of(verdicts.answers.get(&effect_key(0))?, &guards).map(|(commit, _)| commit);
        self.log_event(s, "effect", serde_json::json!({"action": "form", "said": Commit::default(), "read": read}));
        Some(read.and_then(Commit::irreversible))
    }
}

/// The kinds of effect the person is to be asked about on this page, or keeps for themselves.
fn guards(s: &Session, url: &str) -> Vec<Commit> {
    let guarded = |commit: Commit| commit.irreversible().is_some_and(|kind| s.task.allowance_on(url, &s.home, kind) != Allowance::Auto);
    EFFECTS.iter().map(|(_, commit, _)| *commit).filter(|commit| guarded(*commit)).collect()
}

/// Whether the click could be one that commits: a button, a menu's item, a part of the page with no role of its own, or a
/// control only its words name. One that the next action of the plan types or chooses in is a field, but for an entry of a
/// fill, which works in a control of its own.
fn may_commit(action: &Action, next: Option<&Action>) -> bool {
    matches!(action.kind, Kind::Click { .. })
        && !next.is_some_and(|next| next.entry.is_none() && matches!(next.kind, Kind::Type { .. } | Kind::Choose { .. }))
        && match &action.target {
            Some(target) => !QUIET_ROLES.contains(&target.role.as_str()),
            None => !action.label.trim().is_empty(),
        }
}

/// The click's control, as the checker finds it on the map; what the model calls it when no node was named.
fn named(action: &Action) -> String {
    match &action.target {
        Some(target) => target.describe(),
        None => format!("the control called {:?}", action.label.trim()),
    }
}

fn effect_key(at: usize) -> String {
    format!("{ASK_EFFECT_PREFIX}{}", at + 1)
}

fn effect_question(name: &str) -> Question {
    let mut options: BTreeMap<String, String> = EFFECTS.iter().map(|(option, _, meaning)| (option.to_string(), meaning.to_string())).collect();
    options.insert(
        EFFECT_NOTHING.to_string(),
        "Nothing of these: it opens, shows, closes, sorts, filters, selects, edits, adds to a cart, saves a draft, or goes on to a page or a dialog that asks once more before anything is final.".to_string(),
    );
    Question::choice(
        format!("A helper is about to click {name} on this page. What does that one click do at once? Read the control's name with what the page says around it (a total to pay, what is marked to be deleted, who receives it); a name such as \"Continue\" or \"Confirm\" says nothing by itself."),
        options,
    )
}

/// The effect an answer names among those `guards` asks about first, with how sure it is: the likeliest, when together they are
/// likely. An order is a payment to one reader and a form sent to another, and is asked about either way.
fn effect_of(answer: &Answer, guards: &[Commit]) -> Option<(Commit, f64)> {
    let likely = |commit: Commit| {
        let (option, _, _) = EFFECTS.iter().find(|(_, effect, _)| *effect == commit)?;
        answer.likely(option)
    };
    let read: Vec<(Commit, f64)> = guards.iter().filter_map(|commit| likely(*commit).map(|sure| (*commit, sure))).collect();
    let sure: f64 = read.iter().map(|(_, sure)| sure).sum();
    if sure < EFFECT_AT {
        return None;
    }
    read.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(commit, _)| (commit, sure))
}

#[cfg(test)]
mod tests;
