use super::*;

const TEXT: &str = "---\nname: \"my-notes\"\ndescription: Read this when a form asks for a cover letter: it says how the person writes one.\nkeywords: cover letter, [letter]\n---\n\nStart with the job.\n\nKeep it to four lines.\n";

#[test]
fn a_skill_file_is_read_into_its_parts() {
    let skill = Skill::parse(TEXT).unwrap();
    assert_eq!(skill.name, "my-notes");
    assert_eq!(skill.description, "Read this when a form asks for a cover letter: it says how the person writes one.");
    assert_eq!(skill.keywords, vec!["cover letter", "letter"]);
    assert_eq!(skill.body, "Start with the job.\n\nKeep it to four lines.");
    assert_eq!(skill.line(), "- my-notes: Read this when a form asks for a cover letter: it says how the person writes one.");
}

#[test]
fn a_skill_outside_its_limits_is_refused_with_the_reason() {
    assert!(Skill::parse("no header").unwrap_err().contains("must begin with a header"));
    assert!(Skill::parse("---\nname: a\n").unwrap_err().contains("not closed"));
    assert!(Skill::parse("---\nname: Bad Name\ndescription: d\n---\ntext").unwrap_err().contains("lowercase letters"));
    assert!(Skill::parse("---\nname: ok\n---\ntext").unwrap_err().contains("no description"));
    assert!(Skill::parse("---\nname: ok\ndescription: d\n---\n").unwrap_err().contains("says nothing"));
    let long = format!("---\nname: ok\ndescription: {}\n---\ntext", "d".repeat(MAX_DESCRIPTION_CHARS + 1));
    assert!(Skill::parse(&long).unwrap_err().contains("description is"));
    let big = format!("---\nname: ok\ndescription: d\n---\n{}", "t".repeat(MAX_BODY_CHARS + 1));
    assert!(Skill::parse(&big).unwrap_err().contains("at most"));
}

#[test]
fn the_built_in_skills_fit_the_limits_and_are_found_by_name() {
    for name in built_in_names() {
        let skill = built_in(name).unwrap_or_else(|| panic!("the built-in skill {name} does not parse"));
        assert_eq!(skill.name, name);
        assert!(skill.line().chars().count() <= MAX_NAME_CHARS + MAX_DESCRIPTION_CHARS + 4, "{}", skill.line());
    }
    assert!(built_in("no-such").is_none());
    // Every one has a title, a symbol and a group of its own, a name nobody else has, and a text with no template marker in it.
    let names: Vec<&str> = built_in_names().collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "a built-in skill is listed twice");
    for name in names {
        assert!(!title(name).is_empty() && icon(name) != "doc.text", "{name} has no title or symbol of its own");
        assert!(matches!(group(name), "system" | "built-in"), "{name} is in no group");
        assert!(!built_in(name).unwrap().body.contains("{{"), "{name} holds a template marker");
    }
    assert_eq!((title("my-notes"), icon("my-notes"), group("my-notes")), ("my-notes".to_string(), "doc.text", "added"));
    for name in [CAPTCHA, HCAPTCHA, TURNSTILE] {
        assert!(built_in(name).unwrap().body.contains("reason captcha and no actions"));
        assert_eq!(group(name), "system");
        assert!(note(name).unwrap().contains("Auto mode"));
    }
}

#[test]
fn a_list_keeps_the_skills_it_can_read_and_says_what_it_could_not() {
    let folder = std::env::temp_dir().join(format!("sid-skills-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("my-notes")).unwrap();
    std::fs::write(folder.join("my-notes").join(SKILL_FILE), TEXT).unwrap();
    let list = r#"{"skills":[{"name":"captcha"},{"name":"my-notes","path":"my-notes"},{"name":"visual-browse","enabled":false},{"name":"off","enabled":false},{"name":"nowhere"},{"name":"my-notes","path":"my-notes"},{"name":"other","path":"my-notes"}]}"#;
    std::fs::write(folder.join(LIST_FILE), list).unwrap();
    let (skills, problems) = load_list(&folder.join(LIST_FILE));
    let names: Vec<&str> = skills.iter().map(|skill| skill.name.as_str()).collect();
    // Every built-in skill but the one turned off, then the one added.
    let mut wanted: Vec<&str> = built_in_names().filter(|name| *name != "visual-browse").collect();
    wanted.push("my-notes");
    assert_eq!(names, wanted);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].contains("nowhere") && problems[0].contains("not a built-in skill"), "{problems:?}");
    assert!(problems[1].contains("listed twice"), "{problems:?}");
    assert!(problems[2].contains("is named \"other\" in the list"), "{problems:?}");
    // No list is every built-in skill on, with nothing to say, and there is no limit on how many.
    let (every, said) = load_list(&folder.join("missing.json"));
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(every.len(), built_in_names().count());
    assert!(every.iter().any(|skill| skill.name == CAPTCHA));
    let _ = std::fs::remove_dir_all(&folder);
}

fn fresh_folder(tag: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("sid-skills-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn a_skill_is_imported_off_then_turned_on_and_off_and_removed() {
    let folder = fresh_folder("library");
    let source = folder.join("outside");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join(SKILL_FILE), TEXT).unwrap();
    let built_ins = built_in_names().count();
    // Imported: in the library with its text, and off. Every built-in skill is on from the start.
    assert_eq!(import(&folder, &source).unwrap().name, "my-notes");
    assert!(import(&folder, &source.join(SKILL_FILE)).unwrap_err().contains("added already"));
    let (entries, problems) = library(&folder);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(entries.iter().filter(|entry| entry.built_in).all(|entry| entry.on), "a built-in skill starts on");
    let added: Vec<(&str, bool, bool)> = entries.iter().filter(|entry| !entry.built_in).map(|entry| (entry.skill.name.as_str(), entry.on, entry.built_in)).collect();
    assert_eq!(added, vec![("my-notes", false, false)]);
    // On and off: only the entry of the skill changes in the list.
    std::fs::write(folder.join(LIST_FILE), r#"{"other": 1, "skills": []}"#).unwrap();
    set_on(&folder, "my-notes", true).unwrap();
    set_on(&folder, "captcha", false).unwrap();
    let (skills, _) = load_list(&folder.join(LIST_FILE));
    assert_eq!(skills.len(), built_ins, "every built-in skill but captcha, and the one added");
    assert!(skills.iter().any(|skill| skill.name == "my-notes") && !skills.iter().any(|skill| skill.name == CAPTCHA));
    assert!(std::fs::read_to_string(folder.join(LIST_FILE)).unwrap().contains("\"other\""));
    set_on(&folder, "my-notes", false).unwrap();
    assert_eq!(library(&folder).0.iter().filter(|entry| entry.on).count(), built_ins - 1);
    set_on(&folder, "captcha", true).unwrap();
    assert_eq!(library(&folder).0.iter().filter(|entry| entry.on).count(), built_ins);
    assert!(!std::fs::read_to_string(folder.join(LIST_FILE)).unwrap().contains(CAPTCHA), "on is no entry at all");
    assert!(set_on(&folder, "nothing", true).unwrap_err().contains("no skill called"));
    // Removed: its folder and its entry go; a built-in skill stays.
    set_on(&folder, "my-notes", true).unwrap();
    remove(&folder, "my-notes").unwrap();
    assert!(!folder.join(LIBRARY_FOLDER).join("my-notes").exists());
    assert_eq!(library(&folder).0.len(), built_ins);
    assert!(remove(&folder, "captcha").unwrap_err().contains("cannot be removed"));
    assert!(remove(&folder, "../outside").unwrap_err().contains("no skill called"));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_skill_named_like_a_built_in_one_is_not_imported_and_a_bad_one_says_why() {
    let folder = fresh_folder("refused");
    let file = folder.join("one.md");
    std::fs::write(&file, "---\nname: captcha\ndescription: d\n---\ntext").unwrap();
    assert!(import(&folder, &file).unwrap_err().contains("built-in"));
    std::fs::write(&file, "no header").unwrap();
    assert!(import(&folder, &file).unwrap_err().contains("must begin with a header"));
    assert!(!folder.join(LIBRARY_FOLDER).exists());
    assert!(valid_name("my-notes") && !valid_name("My Notes") && !valid_name("-a") && !valid_name(""));
    let _ = std::fs::remove_dir_all(&folder);
}
