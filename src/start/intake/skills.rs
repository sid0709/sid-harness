//! The built-in skills that work on a service with no tab (`skillset::SiteSkill`): the run's way in to it, as a connected tool
//! that reaches a site is (`Tool::reaches`), so that the run does not begin on the site. The sheet names the skills the request
//! needs, since a request seldom names the service ("send a mail to Bo"); which pages a skill stands in for is the skill's own
//! declaration. Nothing here names a site.

use crate::skill::{MAX_READ, Skill};
use crate::task::Task;

/// The skills of `skills` that have functions of their own for a service: the ones the sheet may name.
pub(super) fn on_services(skills: &[Skill]) -> Vec<&Skill> {
    skills.iter().filter(|skill| crate::skillset::by_name(&skill.name).is_some()).collect()
}

/// The same as the router is offered them (`route::classify_asking`): each by its name, with what it is for.
pub(crate) fn offered(skills: &[Skill]) -> Vec<(String, String)> {
    on_services(skills).into_iter().map(|skill| (skill.name.clone(), skill.description.clone())).collect()
}

/// The skills the request needs: those the decision model named, then those the sheet did, each once.
pub(super) fn needed(task: &Task, sheet: &[String]) -> Vec<String> {
    let mut all = task.services.clone();
    all.extend(sheet.iter().filter(|name| !task.services.contains(name)).cloned());
    all.truncate(MAX_READ);
    all
}

/// Whether the decision model named a skill the sheet knows nothing of: the sheet's own steps are then those of the service's pages.
pub(super) fn missed(task: &Task, sheet: &[String]) -> bool {
    task.services.iter().any(|name| !sheet.contains(name) && task.skills.iter().any(|skill| skill.name == *name))
}

/// The skills the sheet named, those of them it was told of, each once, and no more than a run may read.
pub(super) fn chosen(named: Vec<String>, offered: &[&Skill]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for name in named.iter().map(|name| name.trim()) {
        if offered.iter().any(|skill| skill.name == name) && !kept.iter().any(|had| had == name) {
            kept.push(name.to_string());
        }
    }
    kept.truncate(MAX_READ);
    kept
}

/// The names of the skills the person turned on that stand in for `address`.
pub(crate) fn standing_for(task: &Task, address: &str) -> Vec<&'static str> {
    crate::skillset::standing_for(task.skills.iter().map(|skill| skill.name.as_str()), address)
        .into_iter()
        .map(|skill| skill.name)
        .collect()
}

/// The run's way in through its skills.
pub(super) struct WayIn {
    /// The skills, by name: their texts come with the run's first look (`Task::skills_first`).
    pub(super) names: Vec<String>,
    /// The line of the approach that says to use them rather than the service's pages.
    pub(super) line: String,
    /// They stand in for the site the sheet starts on, so that the sheet's own steps, which are that site's pages', are left out.
    pub(super) whole: bool,
}

/// The way in to what the request is about: the skills that stand in for where the sheet would start, then those the sheet
/// named (`chosen`). None when no skill that is on does either.
pub(super) fn way_in(task: &Task, start: Option<&str>, chosen: &[String]) -> Option<WayIn> {
    let standing = start.map(|url| standing_for(task, url)).unwrap_or_default();
    let mut hosts: Vec<String> = Vec::new();
    if !standing.is_empty() {
        hosts.push(url::Url::parse(start?).ok()?.host_str()?.to_string());
    }
    let whole = !standing.is_empty();
    let mut names: Vec<String> = standing.into_iter().map(str::to_string).collect();
    for name in chosen.iter().filter(|name| task.skills.iter().any(|skill| skill.name == **name)) {
        let Some(skill) = crate::skillset::by_name(name).filter(|_| !names.contains(name)) else { continue };
        names.push(name.clone());
        let host = skill.sites.first().map(|site| site.trim_start_matches("https://").trim_start_matches("*.").to_string());
        hosts.extend(host.filter(|host| !hosts.contains(host)));
    }
    if names.is_empty() {
        return None;
    }
    let line = format!(
        "Use the {} skill's functions for what {} holds: they work on it with the person's own login and no tab (read the skill, then call them in an eval). Open none of its pages for what they do, use no tab of it that is open already, and do not go there to check what a function answered; go to a page of it only for what the functions cannot do. When Sid has no login for the site, the run asks the person to sign in.",
        names.join(" and "),
        hosts.join(" and ")
    );
    Some(WayIn { names, line, whole })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The decision model named the skill, and the sheet, which knew nothing of it, laid out the way over the service's pages.
    #[test]
    fn a_skill_the_sheet_missed_is_the_way_in_and_the_sheets_steps_over_pages_are_left_out() {
        let sheet = super::super::Sheet { approach: vec!["Look for the page that holds the events.".into()], done_when: "the review is an hour later".into(), ..Default::default() };
        let mut run = task(&["google-calendar", "gmail"]);
        run.services = vec!["google-calendar".into()];
        assert!(super::super::by_skill(&sheet, &run), "no page of a search is opened for it either");
        super::super::apply(&sheet, &mut run);
        assert_eq!((run.skills_first.as_slice(), run.approach.len(), run.start_url.as_deref()), (["google-calendar".to_string()].as_slice(), 1, None));
        assert!(run.approach[0].starts_with("Use the google-calendar skill's functions") && run.done_when == "the review is an hour later", "{:?}", run.approach);
        // A sheet that named it knew what it does: its own lines stay, after the way in.
        let knew = super::super::Sheet { skills: vec!["google-calendar".into()], ..sheet.clone() };
        let mut run = task(&["google-calendar"]);
        run.services = vec!["google-calendar".into()];
        super::super::apply(&knew, &mut run);
        assert_eq!((run.skills_first.len(), run.approach.len()), (1, 2));
        // One that is off is no way in.
        let mut off = task(&["gmail"]);
        off.services = vec!["google-calendar".into()];
        assert!(!super::super::by_skill(&sheet, &off));
    }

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
        let way = way_in(&on, Some("https://mail.google.com/"), &[]).unwrap();
        assert!(way.whole && way.line.starts_with("Use the gmail skill's functions for what mail.google.com holds"), "{}", way.line);
        assert!(way_in(&on, Some("https://www.example.com/"), &[]).is_none());
    }

    /// Runs of 2026-12-28 asked to "send a mail", with no word of the service, were told to open a compose screen, and did.
    #[test]
    fn a_skill_the_sheet_names_is_the_way_in_with_no_address_and_beside_another_site() {
        let on = task(&["gmail", "pdf"]);
        let offered = on_services(&on.skills);
        assert_eq!(offered.iter().map(|skill| skill.name.as_str()).collect::<Vec<_>>(), ["gmail"], "a skill of words alone works on no service");
        let named = chosen(vec![" gmail ".into(), "gmail".into(), "pdf".into(), "made-up".into()], &offered);
        assert_eq!(named, ["gmail"]);
        let sheet = |start: Option<&str>| super::super::Sheet { start_url: start.map(str::to_string), skills: named.clone(), approach: vec!["Read the price on the shop's page.".into()], ..Default::default() };
        for start in [None, Some("https://shop.example/")] {
            let mut run = task(&["gmail", "pdf"]);
            super::super::apply(&sheet(start), &mut run);
            assert_eq!((run.start_url.as_deref(), run.skills_first.clone()), (start, vec!["gmail".to_string()]));
            assert!(run.approach[0].starts_with("Use the gmail skill's functions for what mail.google.com holds"), "{:?}", run.approach);
            assert_eq!(run.approach[1], "Read the price on the shop's page.", "the rest of the task keeps its steps");
        }
        // Turned off since, it is no way in.
        let mut off = task(&["pdf"]);
        super::super::apply(&sheet(None), &mut off);
        assert!(off.skills_first.is_empty() && off.approach.len() == 1, "{:?}", off.approach);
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
