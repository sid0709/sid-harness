//! What the person allowed, kept between runs: in ask mode the run asks before an action that
//! commits them beyond the page (send, post, make an account, agree or certify in their name),
//! and a plain "yes" is written here, by site and kind. The next run on that site, or on one
//! like it, finds the yes and does not ask again.
//!
//! Only a yes the person gave to a question is kept; a sentence in a request ("send it") stays
//! with its task. Money and deletion are never kept (`Irreversible::remembered`): each is its own
//! decision, with its own amount or its own thing deleted.
//!
//! The file is one list of grants in the app's data folder, readable and short, so a person can see
//! what they allowed and take a line out to ask again.
//!
//! A yes given on a page of another site than the run's own (a sign-in service's consent screen, on the way to
//! the site the run works on) is kept with the run's site (`via`), and holds for that pair only: a yes to share
//! the person's details with one site must not let every later site's consent on that service go out unasked.

use serde::{Deserialize, Serialize};

use crate::recipes::site_of;
use crate::task::Irreversible;

/// One yes: the kind of action, the site it was given on, the day, and the request it was given for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    pub site: String,
    pub kind: Irreversible,
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub goal: String,
    /// The site the run began on, when the yes was given on a page of another site; empty when they are one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub via: String,
}

/// The site a yes is kept from: the run's own (`from`, the address it began on) when the page it is asked on is of
/// another site, else none.
fn via_of(url: &str, from: &str) -> String {
    let (site, home) = (site_of(url), site_of(from));
    if home.is_empty() || home == site { String::new() } else { home }
}

/// Every yes the person has given.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grants {
    #[serde(default)]
    given: Vec<Given>,
}

/// The most grants kept; the oldest go first.
const MAX_GRANTS: usize = 200;
/// The most characters of the request kept with a grant.
const GOAL_CHARS: usize = 120;

impl Grants {
    /// Whether the person already said yes to this kind of action on the site of this address, in a run that began on
    /// `from` (the same site, or the one the yes was kept from).
    pub fn allows(&self, url: &str, from: &str, kind: Irreversible) -> bool {
        let (site, via) = (site_of(url), via_of(url, from));
        kind.remembered() && !site.is_empty() && self.given.iter().any(|g| g.site == site && g.kind == kind && g.via == via)
    }

    /// Keeps a yes for the site of this address. Returns the grant when it is new: not a kind that
    /// is never kept, not an address without a site, not one already held.
    pub fn remember(&mut self, url: &str, from: &str, kind: Irreversible, at: &str, goal: &str) -> Option<Given> {
        let (site, via) = (site_of(url), via_of(url, from));
        if !kind.remembered() || site.is_empty() || self.given.iter().any(|g| g.site == site && g.kind == kind && g.via == via) {
            return None;
        }
        let goal: String = goal.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(GOAL_CHARS).collect();
        let given = Given { site, kind, at: at.to_string(), goal, via };
        self.given.push(given.clone());
        if self.given.len() > MAX_GRANTS {
            self.given.remove(0);
        }
        Some(given)
    }

    /// Every grant, oldest first.
    pub fn all(&self) -> &[Given] {
        &self.given
    }
}

/// The grants as the file holds them; an unreadable or missing file is none.
pub fn load(path: &std::path::Path) -> Grants {
    std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Writes the grants, whole, through a temporary file beside it.
pub fn save(path: &std::path::Path, grants: &Grants) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("make {}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(grants).map_err(|e| format!("encode the grants: {e}"))?;
    let temporary = crate::kept::temporary(path);
    std::fs::write(&temporary, text).map_err(|e| format!("write {}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, path).map_err(|e| format!("replace {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_yes_is_kept_for_the_site_and_found_again_on_any_page_of_it() {
        let mut grants = Grants::default();
        let apply = "https://onto.wd1.myworkdayjobs.com/en-US/apply";
        assert!(!grants.allows(apply, apply, Irreversible::Attest));
        let given = grants.remember(apply, apply, Irreversible::Attest, "2026-10-27", "Apply for the job").unwrap();
        assert_eq!((given.site.as_str(), given.via.as_str()), ("myworkdayjobs.com", ""));
        // Another employer on the same platform is a similar situation; another kind or site is not.
        let other = "https://acme.wd5.myworkdayjobs.com/jobs/apply";
        assert!(grants.allows(other, other, Irreversible::Attest));
        assert!(!grants.allows(other, other, Irreversible::Send));
        assert!(!grants.allows("https://jobs.example.com/apply", "https://jobs.example.com/apply", Irreversible::Attest));
        // The same yes is not kept twice.
        assert!(grants.remember("https://acme.wd5.myworkdayjobs.com/", "https://acme.wd5.myworkdayjobs.com/", Irreversible::Attest, "2026-10-28", "").is_none());
        assert_eq!(grants.all().len(), 1);
    }

    #[test]
    fn money_and_deletion_are_never_kept_and_a_page_with_no_site_keeps_nothing() {
        let mut grants = Grants::default();
        assert!(grants.remember("https://shop.example.com/cart", "", Irreversible::Pay, "2026-10-27", "").is_none());
        assert!(grants.remember("https://shop.example.com/cart", "", Irreversible::Delete, "2026-10-27", "").is_none());
        assert!(grants.remember("about:blank", "", Irreversible::Send, "2026-10-27", "").is_none());
        assert!(grants.all().is_empty());
    }

    #[test]
    fn the_grants_survive_the_file() {
        let mut grants = Grants::default();
        grants.remember("https://jobs.example.com/apply", "", Irreversible::CreateAccount, "2026-10-27", "Apply\nfor the job").unwrap();
        let text = serde_json::to_string(&grants).unwrap();
        assert_eq!(serde_json::from_str::<Grants>(&text).unwrap(), grants);
        assert_eq!(grants.all()[0].goal, "Apply for the job");
    }

    #[test]
    fn a_yes_on_another_sites_page_holds_for_the_run_s_site_only() {
        let mut grants = Grants::default();
        let consent = "https://accounts.service.example/consent";
        let given = grants.remember(consent, "https://shop-one.example/cart", Irreversible::Attest, "2026-10-30", "buy").unwrap();
        assert_eq!((given.site.as_str(), given.via.as_str()), ("service.example", "shop-one.example"));
        assert!(grants.allows(consent, "https://www.shop-one.example/", Irreversible::Attest));
        assert!(!grants.allows(consent, "https://shop-two.example/", Irreversible::Attest));
        assert!(!grants.allows(consent, consent, Irreversible::Attest));
        // A grant written before `via` reads as one given on the run's own site.
        let old: Given = serde_json::from_str(r#"{"site":"service.example","kind":"attest"}"#).unwrap();
        assert!(old.via.is_empty());
    }
}
