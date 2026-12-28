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
    let mut site = FakeSite::new().on("POST", "https://accounts.google.com/ListAccounts", 200, ACCOUNTS);
    let source = "const accounts = await googleAccounts.list();\nawait googleAccounts.print();\nreturn accounts[0].email;";
    let answer = run_script(&script(source, &["google-accounts"]), &mut site).unwrap();
    assert_eq!(answer, "uid 0: Ana Kim <ana@example.com>\nana@example.com");
}

#[test]
fn a_value_is_taken_for_a_promise_and_stays_as_it_is() {
    let mut site = FakeSite::new().on("POST", "https://accounts.google.com/ListAccounts", 200, ACCOUNTS);
    let source = "const accounts = await googleAccounts.list({}).catch((e) => String(e)); const word = await 'as it was'.catch(() => 'other').finally(() => console.log('then')); return [accounts[0].email, word, JSON.stringify({ a: 1 }), Object.keys({}).length].join(' ');";
    assert_eq!(run_script(&script(source, &["google-accounts"]), &mut site).unwrap(), "then\nana@example.com as it was {\"a\":1} 0");
}

/// A script that does not know what a skill has asks for the names: two runs of 2026-12-28 did, and were given none.
#[test]
fn a_script_can_list_the_functions_a_skill_has() {
    let answer = run_script(&script("return Object.keys(googleDrive).join() + ' ' + Object.keys(notion).includes('__call');", &["google-drive", "notion"]), &mut FakeSite::new()).unwrap();
    assert!(answer.starts_with("search,listFolder,myDrive,recent,") && answer.ends_with(" false"), "{answer}");
}

/// A run of 2026-12-14 began its script with the accounts' list, and Google's refusal of it ended the script before the
/// inbox it was for: printing the list says what went wrong and lets the script go on with uid 0.
#[test]
fn printing_the_accounts_when_google_refuses_the_list_says_so_and_the_script_goes_on() {
    let mut site = FakeSite::new().on("POST", "https://accounts.google.com/ListAccounts", 400, "Error 400 (Bad Request)!!1");
    let answer = run_script(&script("await googleAccounts.print();\nreturn 'went on';", &["google-accounts"]), &mut site).unwrap();
    assert!(answer.contains("could not be read") && answer.contains("HTTP 400") && answer.contains("uid 0") && answer.ends_with("went on"), "{answer}");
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
    let mut site = FakeSite::new().on("POST", "https://accounts.google.com/", 200, ACCOUNTS);
    let source = "await googleAccounts.list(); return sessionFetch('https://accounts.google.com/x').status;";
    let error = run_script(&script(source, &["google-accounts"]), &mut site).unwrap_err();
    assert!(error.contains("no origin"), "{error}");
    assert_eq!(run_script(&script("return 1", &[]), &mut site).unwrap(), "1");
    let error = run_script(&script("return sessionFetch('https://example.com')", &[]), &mut site).unwrap_err();
    assert!(error.contains("no origin"), "{error}");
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

/// The sites and pages a skill reaches are the skill's own: the agent's logic (start, route, conduct, look, act, the gates
/// and the prompts) names none of them, so that what is written for one site never becomes the agent's general way of
/// working. The skills (`skillset`, `person/skills`) and the tests are where a site may be named. The web search's own page
/// (`www.google.com`) is the search action's, not a skill's.
#[test]
fn no_skill_site_in_the_agents_logic() {
    use std::path::{Path, PathBuf};
    fn files(folder: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for path in entries.flatten().map(|entry| entry.path()) {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("").to_string();
            if path.is_dir() {
                if name != "skillset" && name != "skills" && name != "tests" && name != "fixtures" {
                    files(&path, out);
                }
            } else if !name.contains("test") && [".rs", ".md", ".js", ".txt"].iter().any(|end| name.ends_with(end)) {
                out.push(path);
            }
        }
    }
    let host_of = |entry: &str| entry.trim_start_matches("https://").trim_start_matches("*.").split('/').next().unwrap_or("").to_string();
    let mut hosts: Vec<String> = SKILLS.iter().flat_map(|skill| skill.sites.iter().chain(skill.pages.iter())).map(|entry| host_of(entry)).filter(|host| host != "www.google.com").collect();
    hosts.sort();
    hosts.dedup();
    let mut sources = Vec::new();
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut sources);
    assert!(sources.len() > 50, "the sources were not found");
    let mut found = Vec::new();
    for path in sources {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let logic = text.find("#[cfg(test)]").map_or(text.as_str(), |at| &text[..at]).to_lowercase();
        for host in &hosts {
            let named = logic.match_indices(host.as_str()).any(|(at, _)| {
                let before = logic[..at].chars().next_back();
                let after = logic[at + host.len()..].chars().next();
                !before.is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '.') && !after.is_some_and(|c| c.is_alphanumeric() || c == '-')
            });
            if named {
                found.push(format!("{} names {host}", path.display()));
            }
        }
    }
    assert!(found.is_empty(), "a skill's site is named in the agent's logic: keep it in the skill's declaration\n{}", found.join("\n"));
}

/// What a run is told of every page names no service: a rule that holds for one is written in that one's skill, where only a run that uses
/// it reads it. The instruction had come to name four of them, with the names of their functions.
#[test]
fn no_service_is_named_in_what_every_run_is_told() {
    fn texts(folder: &std::path::Path, out: &mut Vec<(String, String)>) {
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                texts(&path, out);
            } else if path.extension().is_some_and(|end| end == "md") {
                out.push((path.display().to_string(), std::fs::read_to_string(&path).unwrap_or_default().to_lowercase()));
            }
        }
    }
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut told = Vec::new();
    texts(&source.join("llm/prompts"), &mut told);
    texts(&source.join("start/prompts"), &mut told);
    assert!(told.len() > 20, "the instructions were not found");
    let mut names: Vec<String> = SKILLS.iter().flat_map(|skill| skill.name.split('-').chain([skill.name])).map(str::to_lowercase).collect();
    // Words of the skills' names that are words of any page too.
    names.retain(|name| name.len() > 2 && !["search", "image", "accounts", "people", "drive", "docs", "sheets", "slides", "calendar"].contains(&name.as_str()));
    names.sort();
    names.dedup();
    assert!(names.contains(&"gmail".to_string()) && names.contains(&"google".to_string()), "{names:?}");
    let word = |text: &str, name: &str| text.split(|c: char| !c.is_alphanumeric()).any(|part| part == name);
    let found: Vec<String> = told.iter().flat_map(|(path, text)| names.iter().filter(|name| word(text, name)).map(move |name| format!("{path} names {name}"))).collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_skill_stands_in_for_its_own_pages_by_host_and_path() {
    let gmail = by_name("gmail").unwrap();
    assert!(stands_for(gmail, "https://mail.google.com/mail/u/1/#inbox"));
    assert!(!stands_for(gmail, "https://mail.google.com.example/"));
    let docs = by_name("google-docs").unwrap();
    assert!(stands_for(docs, "https://docs.google.com/document/u/1/d/abc/edit"));
    assert!(!stands_for(docs, "https://docs.google.com/spreadsheets/d/abc/edit"));
    assert!(!stands_for(docs, "https://docs.google.com/documents-elsewhere/"), "a path is taken whole, not as the start of a word");
    let slack = by_name("slack").unwrap();
    assert!(stands_for(slack, "https://acme.slack.com/") && stands_for(slack, "https://slack.com/") && !stands_for(slack, "https://slack.com.example/"));
    assert!(standing_for(["gmail", "slack", "nothing"], "https://app.slack.com/client/T1").iter().map(|skill| skill.name).eq(["slack"]));
}

/// A site that shows no login is said in the words the run hears (`sign_in.rs`), from a page's answer and from a prelude
/// alike, so that the run asks the person to sign in rather than opening the site to check.
#[test]
fn a_site_with_no_login_is_said_in_the_words_the_run_hears() {
    let mut site = FakeSite::new().page("https://mail.google.com", |_| Ok(json!({"signedOut": "Gmail sent its page for uid 0 to accounts.google.com"})));
    let error = run_script(&script("return await gmail.getInbox(0);", &["gmail"]), &mut site).unwrap_err();
    assert_eq!(sign_in::heard(&error).map(|skill| skill.name), Some("gmail"), "{error}");
    assert!(error.contains("accounts.google.com"), "what showed it is kept: {error}");
    let mut site = FakeSite::new()
        .on("POST", "https://app.notion.com/api/v3/getSpaces", 401, "{}")
        .on("POST", "https://www.notion.so/api/v3/getSpaces", 401, "{}");
    let error = run_script(&script("return await notion.listAccounts();", &["notion"]), &mut site).unwrap_err();
    assert_eq!(sign_in::heard(&error).map(|skill| skill.name), Some("notion"), "{error}");
    assert_eq!(site.sent().len(), 2, "both addresses were asked before saying so");
}
