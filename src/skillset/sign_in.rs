//! When Sid holds no login for a skill's site: the words a skill's function says it in, which carry the skill's name
//! (`[signed out: notion]`), and how the run hears them in what a script answered. The run then asks the person to sign
//! in at the address the skill declares (`SiteSkill::sign_in`, `engine/run/sign_in.rs`): opening the site's pages to
//! check signs no one in, and a run of 2026-12-14 lost two pages and a minute that way.

use super::{SKILLS, SiteSkill};
use crate::observe::ActionResult;

const MARK: &str = "[signed out: ";

/// What a function of `skill` says when the site answered as to someone signed out: `detail` is what showed it.
pub fn words(skill: &SiteSkill, detail: &str) -> String {
    let detail = detail.trim().trim_end_matches('.');
    format!(
        "{detail}. {MARK}{}] Sid has no login for this site, and opening its pages does not sign in: the person signs in, and the run asks them.",
        skill.name
    )
}

/// The skill whose words of `words` stand anywhere in `text`.
pub fn heard(text: &str) -> Option<&'static SiteSkill> {
    let at = text.find(MARK)? + MARK.len();
    let name = text[at..].split(']').next()?;
    SKILLS.iter().copied().find(|skill| skill.name == name)
}

/// The first skill an action's answer says has no login: in a failed script's error, or in what a script that caught the
/// error printed.
pub fn heard_in(results: &[ActionResult]) -> Option<&'static SiteSkill> {
    results.iter().find_map(|result| heard(&result.error).or_else(|| heard(&result.detail)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skillset::by_name;

    #[test]
    fn the_words_carry_the_skill_and_are_heard_in_a_scripts_error_or_its_output() {
        let notion = by_name("notion").unwrap();
        let said = words(notion, "no login at either address.");
        assert!(said.starts_with("no login at either address. [signed out: notion] Sid has no login"), "{said}");
        let failed = format!("The script failed: Error: notion: {said} (unknown at :8:3)");
        assert_eq!(heard(&failed).map(|skill| skill.name), Some("notion"));
        assert!(heard("[signed out: nothing] no such skill").is_none());
        assert!(heard("Gmail answered HTTP 500").is_none());
        let caught = ActionResult { id: "s2a1".into(), ok: true, detail: said.clone(), ..Default::default() };
        let other = ActionResult { id: "s2a2".into(), ok: false, error: "HTTP 500".into(), ..Default::default() };
        assert_eq!(heard_in(&[other.clone(), caught]).map(|skill| skill.name), Some("notion"));
        assert!(heard_in(&[other]).is_none());
    }
}
