//! Which parts of the instruction a look calls for (`prompt::Guide`): read off the page's own structure, its address and what the run last
//! did, so that no model is asked and no look waits for it. A run that sees only pictures has no map to read them off, and is told at its
//! first look how forms and sign-ins go.

use super::*;
use crate::history::kept::KeptSkill;
use crate::page::PageMap;
use crate::prompt::Guide;

/// The controls a form is made of. A box for a site's own search is none of them, by its role or its type.
const FIELDS: &[&str] = &["textbox", "combobox", "checkbox", "radio", "switch", "spinbutton", "slider"];

/// What the addresses of pages that sign a person in, or up, are made of: a name of the host, or a part of the path.
const SIGN_IN_WORDS: &[&str] = &["login", "signin", "logon", "signup", "register", "registration", "auth", "oauth", "oauth2", "sso", "accounts"];

impl Agent {
    /// The parts this look calls for that the run was not given yet, by name and in their words for this run.
    pub(super) fn guides_due(&self, s: &Session, obs: &Observation) -> Vec<KeptSkill> {
        Guide::ALL
            .into_iter()
            .filter(|guide| !s.guides_given.iter().any(|given| given == guide.name()) && called_for(*guide, s, obs))
            .map(|guide| KeptSkill { name: guide.name().to_string(), text: guide.text(&s.task, &s.profile, &self.config) })
            .collect()
    }
}

fn called_for(guide: Guide, s: &Session, obs: &Observation) -> bool {
    let pictures_only = !s.task.dom_mode();
    let map = obs.page.as_ref();
    let did = |kind: fn(&Kind) -> bool| obs.results.iter().filter_map(|result| s.by_id.get(&result.id)).any(|action| kind(&action.kind));
    let made_a_table = || did(|kind| matches!(kind, Kind::ReadPages { extract, .. } if !extract.is_empty()));
    match guide {
        Guide::Form => pictures_only || obs.required.iter().any(|field| !field.optional) || map.is_some_and(has_a_form),
        Guide::SignIn => {
            pictures_only
                || map.is_some_and(|page| page.nodes.iter().any(|node| node.kind == "password"))
                || is_a_sign_in(&obs.url)
                || !prompt::signin_lines(&s.profile.vault, &obs.url).is_empty()
        }
        Guide::Script => s.task.browser.session && (!s.skills_read.is_empty() || made_a_table() || did(|kind| matches!(kind, Kind::Eval { .. }))),
        Guide::Table => s.task.browser.session && made_a_table(),
        Guide::Seen => map.is_some_and(|page| page.nodes.iter().any(|node| node.is_seen())),
        Guide::Unreadable => map.is_some_and(|page| page.nodes.iter().any(|node| node.opaque)),
    }
}

/// Whether the page has something to fill in: two fields, or one that it says must be filled, or finds wrong.
fn has_a_form(page: &PageMap) -> bool {
    let has = |state: &str| page.nodes.iter().any(|node| node.states.iter().any(|known| known == state));
    let fields = page.nodes.iter().filter(|node| FIELDS.contains(&node.role.as_str()) && node.kind != "search" && !node.states.iter().any(|state| state == "disabled"));
    has("required") || has("invalid") || fields.take(2).count() == 2
}

/// Whether an address is that of a sign-in or a sign-up, by the words it is made of.
fn is_a_sign_in(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else { return false };
    let host = url.host_str().unwrap_or_default();
    let path = [url.path(), url.fragment().unwrap_or_default()].join("/");
    host.split('.').chain(path.split(['/', '.', '?'])).any(|word| {
        let word = word.to_ascii_lowercase().replace(['-', '_'], "");
        SIGN_IN_WORDS.contains(&word.as_str())
    })
}

#[cfg(test)]
mod tests;
