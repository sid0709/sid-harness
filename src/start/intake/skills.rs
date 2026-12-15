//! The built-in skills that read the site a request is about with no tab (`skillset::SiteSkill::pages`): the run's way in to
//! it, as a connected tool that reaches a site is (`Tool::reaches`), so that the run does not begin on the site. Which pages a
//! skill stands in for is the skill's own declaration; nothing here names a site.

use crate::task::Task;

/// The names of the skills the person turned on that stand in for `address`.
pub(super) fn standing_for(task: &Task, address: &str) -> Vec<&'static str> {
    crate::skillset::standing_for(task.skills.iter().map(|skill| skill.name.as_str()), address)
        .into_iter()
        .map(|skill| skill.name)
        .collect()
}

/// The line of the approach that says to read a site through its skills rather than its pages, when a skill stands in for
/// where the sheet would start. It names the skills and the host of that address.
pub(super) fn skills_first(task: &Task, start: Option<&str>) -> Option<String> {
    let start = start?;
    let names = standing_for(task, start);
    if names.is_empty() {
        return None;
    }
    let host = url::Url::parse(start).ok()?.host_str()?.to_string();
    Some(format!(
        "Use the {} skill's functions for what {host} holds: they read it with the person's own login and no tab (read the skill, then call them in an eval). Open none of its pages for what they give; go to a page of it only for what the functions cannot do, or when a function fails and its answer says to.",
        names.join(" and ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(skills: &[&str]) -> Task {
        let mut task = Task::new("Read my most recent emails");
        task.skills = skills.iter().map(|name| crate::skill::built_in(name).unwrap()).collect();
        task
    }

    #[test]
    fn a_page_a_skill_reads_with_no_tab_is_the_skills_and_another_is_not() {
        let on = task(&["gmail", "google-docs", "slack"]);
        assert_eq!(standing_for(&on, "https://mail.google.com/mail/u/0/#inbox"), ["gmail"]);
        assert_eq!(standing_for(&on, "https://docs.google.com/document/d/abc/edit"), ["google-docs"]);
        assert!(standing_for(&on, "https://docs.google.com/presentation/d/abc/edit").is_empty(), "a skill takes only its part of a host");
        assert_eq!(standing_for(&on, "https://acme.slack.com/archives/C1"), ["slack"]);
        assert!(standing_for(&on, "https://maps.google.com/").is_empty());
        assert!(standing_for(&task(&[]), "https://mail.google.com/").is_empty(), "a skill that is off reads nothing");
        let line = skills_first(&on, Some("https://mail.google.com/")).unwrap();
        assert!(line.starts_with("Use the gmail skill's functions for what mail.google.com holds"), "{line}");
        assert_eq!(skills_first(&on, Some("https://www.example.com/")), None);
    }
}
