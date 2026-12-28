//! The built-in skills' functions in a session script (`repl`): the skill set of an agent that works with the person's
//! signed-in browser session alone. A script calls them as globals (`await gmail.search(0, "in:inbox")`); each is the
//! harness's own code, which sends its requests through the platform (`repl::SessionPort`): with no page and the profile's
//! cookies, or from a page of the site kept out of sight, where what the site's own pages hold for their requests (a token
//! in their storage, a cookie their scripts read) stays. The model and the harness see what came back, never a cookie or a
//! token, and no tab opens.
//!
//! Each skill says which sites it calls (`SiteSkill::sites`): a request to any other is refused before it is sent. Each
//! function that changes something (a message posted, a page written, a like) asks `Ctx::change` first: without the
//! person's leave for the skill in this task, the script is held there and the person is asked once
//! (`Session::ask_session_writes`), as for a script's own requests; in Read only nothing is changed. What the model reads
//! of a skill is its text (`person/skills/<name>/SKILL.md`); `docs/skills.md` lists them all.

pub mod app;
pub(crate) mod bind;
mod ctx;
mod files;
mod scan;
pub mod sign_in;
pub(crate) mod text;
mod wire;

mod gmail;
mod google_accounts;
pub(crate) mod google_calendar;
mod google_docs;
mod google_drive;
mod google_people;
mod google_search;
mod google_service;
mod google_sheets;
mod google_slides;
mod image_search;
mod notion;
mod slack;
mod x;
mod youtube;

#[cfg(test)]
pub(crate) mod testing;

use serde_json::Value;

pub use app::{Account, App, Category, Group};
pub use ctx::{Ctx, Reply};
pub use scan::used_in;

/// A built-in skill whose functions a script may call.
pub struct SiteSkill {
    /// The skill's name, as the person turns it on (`skill.rs`).
    pub name: &'static str,
    /// The global a script calls it by (`gmail`).
    pub global: &'static str,
    /// The sites it calls, as origins (`https://mail.google.com`); `https://*.example.com` stands for every address under
    /// `example.com`.
    pub sites: &'static [&'static str],
    /// The pages whose content its functions give, as a host and, when it takes only part of a host, a path
    /// (`docs.google.com/document`); `*.example.com` stands for every host under `example.com`. A run whose request is
    /// about one of them does not begin on it (`intake::apply`): the skill reads it with no tab, as a connected tool that
    /// reaches a site does (`Tool::reaches`). The pages a skill stands in for are its own to say; the agent's logic names
    /// none of them (`tests.rs`, `no_skill_site_in_the_agents_logic`).
    pub pages: &'static [&'static str],
    /// Where the person signs in to its site, when Sid holds no login there (`sign_in.rs`): empty for a skill that needs none.
    pub sign_in: &'static str,
    /// What its changes are, in words that follow "Sid will", for the person's leave: none for a skill that only reads.
    pub changes: Option<&'static str>,
    /// Its functions, each the harness's code.
    pub functions: &'static [Function],
    /// JavaScript run once its functions are bound, for what reads better as a script (`googleAccounts.print`, a client
    /// object): it calls the functions above, and has no other way out.
    pub prelude: &'static str,
    /// How Settings > Connected Apps lists it (`app.rs`, `connect`): none for a skill that is no app of the person's.
    pub app: Option<App>,
}

/// One function of a skill: what it is called in a script, and the code it runs with the script's arguments.
pub struct Function {
    pub name: &'static str,
    pub run: fn(&mut Ctx<'_>, &[Value]) -> Result<Value, String>,
}

/// Every built-in skill with functions, in the order the docs list them.
pub static SKILLS: &[&SiteSkill] = &[&google_accounts::SKILL, &gmail::SKILL, &notion::SKILL, &youtube::SKILL, &google_docs::SKILL, &google_sheets::SKILL, &slack::SKILL, &x::SKILL, &google_people::SKILL, &image_search::SKILL, &google_calendar::SKILL, &google_drive::SKILL, &google_slides::SKILL, &google_search::SKILL];

/// The skill of this name.
pub fn by_name(name: &str) -> Option<&'static SiteSkill> {
    SKILLS.iter().copied().find(|skill| skill.name == name)
}

/// The sites the skills of these names call, as origins, each once.
pub fn sites(names: &[String]) -> Vec<String> {
    let mut sites: Vec<String> = Vec::new();
    for skill in names.iter().filter_map(|name| by_name(name)) {
        for site in skill.sites {
            if !sites.iter().any(|known| known == site) {
                sites.push((*site).to_string());
            }
        }
    }
    sites
}

/// The skills of these names in words: "the gmail skill", "the gmail and slack skills", "skills" for none.
pub fn named(names: &[String]) -> String {
    match names {
        [] => "skills".to_string(),
        [one] => format!("the {one} skill"),
        [rest @ .., last] => format!("the {} and {last} skills", rest.join(", ")),
    }
}

/// Whether an address is one of the pages the skill stands in for (`SiteSkill::pages`).
pub fn stands_for(skill: &SiteSkill, address: &str) -> bool {
    let Ok(url) = url::Url::parse(address) else { return false };
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else { return false };
    skill.pages.iter().any(|page| {
        let (page_host, path) = page.split_once('/').map_or((*page, ""), |(host, path)| (host, path));
        let host_fits = match page_host.strip_prefix("*.") {
            Some(domain) => host == domain || host.ends_with(&format!(".{domain}")),
            None => host == page_host,
        };
        let rest = url.path().trim_start_matches('/');
        host_fits && (path.is_empty() || rest == path || rest.starts_with(&format!("{path}/")))
    })
}

/// The skills of these names that stand in for an address: a run about it begins elsewhere, and reads it through them.
pub fn standing_for<'a>(names: impl IntoIterator<Item = &'a str>, address: &str) -> Vec<&'static SiteSkill> {
    names.into_iter().filter_map(by_name).filter(|skill| stands_for(skill, address)).collect()
}

/// Whether `origin` (`https://host`) is one of the sites a skill calls.
pub fn reaches(skill: &SiteSkill, origin: &str) -> bool {
    skill.sites.iter().any(|site| match site.strip_prefix("https://*.") {
        Some(domain) => origin.strip_prefix("https://").is_some_and(|host| host == domain || host.ends_with(&format!(".{domain}"))),
        None => *site == origin,
    })
}

const GRANT_PREFIX: &str = "skill:";

/// The id of the person's leave for a skill's changes in a task, kept as a connected tool's leave is (`tools::ToolGrant`).
pub fn grant(name: &str) -> String {
    format!("{GRANT_PREFIX}{name}")
}

/// The skill of such a leave; none for any other.
pub fn skill_of_grant(id: &str) -> Option<&str> {
    id.strip_prefix(GRANT_PREFIX).filter(|name| by_name(name).is_some())
}

/// The question the person is asked, once a task, before a skill changes something.
pub fn leave_question(name: &str) -> String {
    let title = crate::skill::title(name);
    let changes = by_name(name).and_then(|skill| skill.changes).unwrap_or("change things");
    format!("Sid will {changes} with your login, through the {title} skill and without opening the site. Allow this for this task?")
}

/// What the model is told once the person has answered for a skill.
pub fn answered_note(name: &str, yes: bool) -> String {
    if yes {
        format!("The person allowed the {name} skill to change things in this task: run the script that was held again.")
    } else {
        format!(
            "The person did not allow the {name} skill to change things in this task. Do not make that change another way; say in your answer what was left undone for that reason."
        )
    }
}

#[cfg(test)]
mod tests;

/// A staged copy survives in the REPL. The original call remains in the run trace.
pub(crate) fn stages_table(script: &str) -> bool {
    script.contains("googleSheets.create(") || script.contains("googleSheets.writeRange(")
}
