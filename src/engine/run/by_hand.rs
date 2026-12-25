//! A wait for the person's own hand on a page where they type what no AI company should be given: their sign-in, a code sent to them
//! (`Awaiting::by_hand`). Until they are done no look of the page goes to a model, in no way of taking part, and none is kept: neither what
//! stands in the fields nor what the page makes of it. Their word ends the wait. Without one, code tells when it is over, from what the page
//! has and not from what it says: it left the form it was handed over with, no field for something private is on it, nothing is being typed,
//! and it has stayed so for a while.

use std::collections::HashSet;
use std::time::Duration;

use super::*;
use crate::observe::Focus;
use crate::page::PageNode;

/// How long a page must stay as it is once it left the form (`still`), and how long when it gave the keyboard to an empty field (`typing`):
/// the person may be fetching a code for it.
#[derive(Clone, Copy, Debug)]
struct Patience {
    still: Duration,
    typing: Duration,
}

const PATIENCE: Patience = Patience { still: Duration::from_secs(5), typing: Duration::from_secs(30) };
/// The patience of a whole run: none in the tests, whose pages stand still at once.
const RUNS: Patience = if cfg!(test) { Patience { still: Duration::ZERO, typing: Duration::ZERO } } else { PATIENCE };

/// The input types one does not type words into.
const NOT_TYPED: &[&str] = &["checkbox", "radio", "button", "submit", "reset", "image", "file", "range", "color", "hidden"];
/// The roles of what one types words into, for a field the page draws itself.
const TYPED: &[&str] = &["textbox", "searchbox", "spinbutton"];

/// What such a wait goes by: what the page had when it was handed over (none until a page the wait opened itself is there), whether a field
/// for something private has stood on it since, and what it has shown since it left that form, with when it first did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typing {
    had: Option<Shown>,
    private: bool,
    left: Option<(Shown, Instant)>,
}

/// What a page has, for telling it from another: its address, the fields one types into, and the names of its controls.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    url: String,
    fields: Vec<Field>,
    controls: HashSet<(String, String)>,
}

/// A field one types into: its number, which it has for as long as the page holds it (`page.js`), its role and its name.
#[derive(Clone, Debug, PartialEq)]
struct Field {
    id: u32,
    role: String,
    name: String,
}

impl Typing {
    /// A wait that begins at this look of the page.
    pub(crate) fn from(obs: &Observation) -> Self {
        Self { had: Some(Shown::of(obs)), private: asks_private(obs), left: None }
    }

    /// Whether the person is done, as this look shows, `now` being when it was taken.
    fn done(&mut self, obs: &Observation, now: Instant, patience: Patience) -> bool {
        let (shown, private) = (Shown::of(obs), asks_private(obs));
        let Some(had) = &self.had else {
            // The page the wait opened is there once it has an address (`sign_in.rs`).
            if !shown.url.is_empty() && !shown.url.starts_with("about:") {
                self.had = Some(shown);
                self.private = private;
            }
            return false;
        };
        let left = shown.url != had.url || self.private && !private || had.gone(&shown);
        self.private |= private;
        let keyboard = obs.focus.as_ref().filter(|focus| takes_words(focus));
        if private || !left || keyboard.is_some_and(|focus| !focus.value.is_empty()) {
            self.left = None;
            return false;
        }
        let wanted = if keyboard.is_some() { patience.typing } else { patience.still };
        match &self.left {
            Some((page, since)) if page.stays(&shown) => now.saturating_duration_since(*since) >= wanted,
            _ => {
                self.left = Some((shown, now));
                wanted.is_zero()
            }
        }
    }
}

impl Shown {
    fn of(obs: &Observation) -> Self {
        let nodes = obs.page.as_ref().map(|page| page.nodes.as_slice()).unwrap_or_default();
        Self {
            url: observe::without_fragment(&obs.url).to_string(),
            fields: nodes.iter().filter(|node| is_field(node)).map(|node| Field { id: node.id, role: node.role.clone(), name: node.name.clone() }).collect(),
            controls: nodes.iter().filter(|node| node.is_control()).map(|node| (node.role.clone(), node.name.clone())).collect(),
        }
    }

    /// Whether what one typed into is gone from `now`: at most half of the fields are left; of a page that had none (a yes on the phone), at
    /// most half of its controls.
    fn gone(&self, now: &Self) -> bool {
        if self.fields.is_empty() {
            return !self.controls.is_empty() && self.controls.intersection(&now.controls).count() * 2 <= self.controls.len();
        }
        self.fields.iter().filter(|field| now.holds(field)).count() * 2 <= self.fields.len()
    }

    /// Whether `now` is this page still: the same address, the same fields to type into, and most of the controls of the one that has more.
    /// A list that is drawn anew, or a picture that moves, does not make it another.
    fn stays(&self, now: &Self) -> bool {
        self.url == now.url
            && self.fields.iter().all(|field| now.holds(field))
            && now.fields.iter().all(|field| self.holds(field))
            && self.controls.intersection(&now.controls).count() * 2 >= self.controls.len().max(now.controls.len())
    }

    /// Whether the page has this field: one of its role and name, or the same one under a name that says more or less than it did.
    fn holds(&self, field: &Field) -> bool {
        self.fields.iter().any(|own| {
            own.role == field.role && (own.name == field.name || own.id == field.id && (own.name.contains(&field.name) || field.name.contains(&own.name)))
        })
    }
}

/// Whether a field for something private is on the page, as the page itself marks it (`page_private.js`).
fn asks_private(obs: &Observation) -> bool {
    obs.page.as_ref().is_some_and(|page| page.nodes.iter().any(|node| node.secret))
}

fn is_field(node: &PageNode) -> bool {
    if node.kind.is_empty() { TYPED.contains(&node.role.as_str()) } else { !NOT_TYPED.contains(&node.kind.as_str()) }
}

/// Whether the keyboard is in a field of one line, which is where a sign-in or a code is typed. A document's editor is none.
fn takes_words(focus: &Focus) -> bool {
    focus.tag == "input" && !NOT_TYPED.contains(&focus.kind.as_str())
}

impl Agent {
    /// The answer to a look of such a wait for as long as the person is not done: the wait goes on, and nothing of the look is kept. None once
    /// the run is to go on from it, by their word or because the page has left the form.
    pub(super) fn wait_by_hand(&self, s: &mut Session, obs: &Observation) -> Option<Step> {
        if !s.inbox.is_empty() {
            return None;
        }
        let waiting = s.awaiting.as_mut().filter(|waiting| waiting.by_hand())?;
        if s.wait_over {
            let waiting = waiting.clone();
            return Some(self.end_waiting(s, &unseen(obs), waiting));
        }
        if waiting.typing.done(obs, Instant::now(), RUNS) {
            return None;
        }
        let hand = Some(waiting.stop.clone());
        Some(Step { status: Status::Working, message: s.message.clone(), number: s.step, usage: s.usage, hand, ..Default::default() })
    }
}

/// Whether a look leaves such a wait as it is (`Agent::waiting_unchanged`).
pub(super) fn goes_on(waiting: &mut Awaiting, obs: &Observation) -> bool {
    !waiting.typing.done(obs, Instant::now(), RUNS)
}

/// A look without what the page shows, for the record of a run that ends while the person types there.
fn unseen(obs: &Observation) -> Observation {
    Observation { url: obs.url.clone(), title: obs.title.clone(), viewport: obs.viewport, tabs: obs.tabs.clone(), ..Observation::default() }
}

#[cfg(test)]
mod tests;
