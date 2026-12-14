//! The skills' functions in a script: bound by the globals the person turned on, answering as values, held to their sites,
//! and a skill that is off saying so.

use serde_json::json;

use super::testing::FakeSite;
use super::*;
use crate::repl::{Script, run_script};

const ACCOUNTS: &str = r#"["gaia.l.a.r",[["gaia.l.a",1,"Ana Kim","ana@example.com","https://lh3.example/ana.jpg",1,1,0,null,1,"111"]]]"#;

fn script(source: &str, skills: &[&str]) -> Script {
    Script { source: source.into(), skills: skills.iter().map(|name| name.to_string()).collect(), ..Script::default() }
}

#[test]
fn a_script_calls_a_skill_by_its_global_and_reads_the_answer_as_a_value() {
    let mut site = FakeSite::new().get("https://accounts.google.com/ListAccounts", 200, ACCOUNTS);
    let source = "const accounts = await googleAccounts.list();\nawait googleAccounts.print();\nreturn accounts[0].email;";
    let answer = run_script(&script(source, &["google-accounts"]), &mut site).unwrap();
    assert_eq!(answer, "uid 0: Ana Kim <ana@example.com>\nana@example.com");
}

#[test]
fn a_skill_the_person_turned_off_says_so_and_sends_nothing() {
    let mut site = FakeSite::new();
    let error = run_script(&script("return await googleAccounts.list();", &[]), &mut site).unwrap_err();
    assert!(error.contains("google-accounts skill is off"), "{error}");
    assert!(site.sent().is_empty());
}

#[test]
fn a_script_of_skills_needs_no_origin_and_its_own_requests_need_one() {
    let mut site = FakeSite::new().get("https://accounts.google.com/", 200, ACCOUNTS);
    let source = "await googleAccounts.list(); return sessionFetch('https://accounts.google.com/x').status;";
    let error = run_script(&script(source, &["google-accounts"]), &mut site).unwrap_err();
    assert!(error.contains("no origin"), "{error}");
    let error = run_script(&script("return 1", &[]), &mut site).unwrap_err();
    assert!(error.contains("needs an origin"), "{error}");
}

#[test]
fn a_skill_reaches_only_its_own_sites() {
    let skill = by_name("google-accounts").unwrap();
    assert!(reaches(skill, "https://accounts.google.com"));
    assert!(!reaches(skill, "https://accounts.google.com.example"));
    let mut site = FakeSite::new();
    let mut ctx = Ctx::new(&mut site, skill, true, false);
    assert!(ctx.get("https://example.com/").unwrap_err().contains("not one of the google-accounts skill's sites"));
    assert!(ctx.in_page("https://example.com", "/", "async () => 1", json!(null)).is_err());
    assert!(site.sent().is_empty() && site.pages_run().is_empty());
}

#[test]
fn every_skill_with_functions_is_a_built_in_skill_with_its_own_global_and_sites() {
    let mut globals = Vec::new();
    for skill in SKILLS {
        assert!(crate::skill::built_in(skill.name).is_some(), "{} has functions and no text", skill.name);
        assert!(!globals.contains(&skill.global), "{} is the global of two skills", skill.global);
        globals.push(skill.global);
        assert!(!skill.sites.is_empty() && skill.sites.iter().all(|site| site.starts_with("https://")), "{}", skill.name);
        assert!(!skill.functions.is_empty(), "{}", skill.name);
        let text = crate::skill::built_in(skill.name).unwrap().body;
        assert!(text.contains(&format!("{}.", skill.global)), "the text of {} does not say how to call it", skill.name);
    }
}

#[test]
fn a_skills_leave_is_its_own_grant_with_a_question_that_names_it() {
    assert_eq!(grant("google-accounts"), "skill:google-accounts");
    assert_eq!(skill_of_grant("skill:google-accounts"), Some("google-accounts"));
    assert_eq!(skill_of_grant("skill:nothing"), None);
    assert_eq!(skill_of_grant("session:https://example.com"), None);
    assert!(leave_question("google-accounts").contains("Google Accounts skill"));
    assert_eq!(sites(&["google-accounts".into(), "google-accounts".into()]), ["https://accounts.google.com"]);
}
