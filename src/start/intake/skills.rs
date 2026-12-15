//! The built-in skills that read the site a request is about with no tab (`skillset::SiteSkill::pages`): the run's way in to
//! it, as a connected tool that reaches a site is (`Tool::reaches`), so that the run does not begin on the site. Which pages a
//! skill stands in for is the skill's own declaration; nothing here names a site.

use crate::task::Task;

/// The names of the skills the person turned on that stand in for `address`.
pub(crate) fn standing_for(task: &Task, address: &str) -> Vec<&'static str> {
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
        "Use the {} skill's functions for what {host} holds: they read it with the person's own login and no tab (read the skill, then call them in an eval). Open none of its pages for what they give, nor to check what a function answered; go to a page of it only for what the functions cannot do. When Sid has no login for the site, the run asks the person to sign in.",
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

    /// A run of 2026-12-15 was given the sheet's "Open the person's Notion workspace" under the skill's line, and opened it.
    #[test]
    fn a_site_a_skill_reads_gets_the_skills_way_in_alone_and_keeps_what_the_end_is_checked_against() {
        let sheet = super::super::Sheet {
            start_url: Some("https://www.notion.so/".into()),
            done_when: "The answer says whether the page is there".into(),
            requirements: vec!["the page's title".into()],
            approach: vec!["Open the person's Notion workspace and search the sidebar.".into()],
            watch_out: vec!["A page may be in a shared workspace.".into()],
            milestones: vec![crate::task::Milestone { title: "Open Notion".into(), done_when: "the workspace shows".into(), ..Default::default() }],
            ..Default::default()
        };
        let mut read = task(&["notion"]);
        super::super::apply(&sheet, &mut read);
        assert_eq!(read.start_url, None);
        assert_eq!(read.approach.len(), 1, "{:?}", read.approach);
        assert!(read.approach[0].starts_with("Use the notion skill's functions for what www.notion.so holds"), "{:?}", read.approach);
        assert!(read.milestones.is_empty(), "the stages are the pages'");
        assert_eq!((read.done_when.as_str(), read.requirements.len(), read.watch_out.len()), ("The answer says whether the page is there", 1, 1));
        // With the skill off the sheet stands as it was written.
        let mut off = task(&[]);
        super::super::apply(&sheet, &mut off);
        assert_eq!((off.start_url.as_deref(), off.approach.len(), off.milestones.len()), (Some("https://www.notion.so/"), 1, 1));
        assert!(off.approach[0].starts_with("Open the person's Notion workspace"));
    }
}
