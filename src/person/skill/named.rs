//! The skills a request names: their text comes with the run's first look (`Agent::start`), with no step spent asking for it. A run
//! of 2026-12-10 named the site whose skill it needed and spent its first step, 16 seconds with the look after it, asking for that
//! skill's text.

use super::{Skill, title};

/// The skills of `skills` that `request` names, by the skill's name, by the title the settings screen gives it, or by what its file
/// says people call it (`Skill::called`), as whole words in any case ("notion" or "Notion's" for `notion`, "Google Docs" for
/// `google-docs`), in the order the request first names them.
pub fn named<'a>(request: &str, skills: &'a [Skill]) -> Vec<&'a Skill> {
    let words = words_of(request);
    let mut found: Vec<(usize, &Skill)> = skills
        .iter()
        .filter_map(|skill| {
            [skill.name.replace(['-', '_'], " "), title(&skill.name)]
                .iter()
                .chain(&skill.called)
                .filter_map(|phrase| first_at(&words, &words_of(phrase)))
                .min()
                .map(|at| (at, skill))
        })
        .collect();
    found.sort_by_key(|(at, _)| *at);
    found.into_iter().map(|(_, skill)| skill).collect()
}

/// The words of a text, lowercase, split at anything that is not a letter or a digit, and where the script changes: languages
/// that write their particles right after a name ("Notionで", "Gmail에서") would hide the name in a longer word.
fn words_of(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut before: Option<bool> = None;
    for c in text.to_lowercase().chars() {
        let latin = c.is_alphanumeric().then_some(c <= '\u{24f}');
        match (latin, words.last_mut()) {
            (None, _) => {}
            (Some(_), Some(word)) if latin == before => word.push(c),
            (Some(_), _) => words.push(c.to_string()),
        }
        before = latin;
    }
    words
}

/// Where `phrase` first stands in `words`, as whole words; none for an empty phrase.
fn first_at(words: &[String], phrase: &[String]) -> Option<usize> {
    if phrase.is_empty() || phrase.len() > words.len() {
        return None;
    }
    words.windows(phrase.len()).position(|window| window.iter().zip(phrase).all(|(word, part)| same_word(word, part)))
}

/// Whether two words are one word, one of them in the plural ("gmails" for "gmail", "doc" for "docs"): a run of 2026-12-14
/// asked for its "most recent gmails" and its first look came without the Gmail skill.
fn same_word(a: &str, b: &str) -> bool {
    a == b || [(a, b), (b, a)].iter().any(|(long, short)| long.strip_suffix('s') == Some(short) || long.strip_suffix("es") == Some(short))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill::built_in;

    fn names(request: &str) -> Vec<String> {
        let skills: Vec<Skill> = ["notion", "google-docs", "skill-creator", "slack", "gmail"].into_iter().map(|name| built_in(name).unwrap()).collect();
        named(request, &skills).into_iter().map(|skill| skill.name.clone()).collect()
    }

    #[test]
    fn a_skill_is_named_by_its_name_or_title_as_whole_words_in_the_order_the_request_names_them() {
        assert_eq!(names("Can you read Aside skill set page in notion workspace without opening notion tab?"), ["notion"]);
        assert_eq!(names("Copy the draft in my Google Docs into Notion's wiki"), ["google-docs", "notion"]);
        // The name with the letters of another script right after it.
        assert_eq!(names("Gmailからノートを Notionに移して"), ["gmail", "notion"]);
        assert_eq!(names("Gmail로 메일을 보내줘"), ["gmail"]);
        // A word that only holds a name, and a request in words of its own, name nothing.
        assert!(names("Write down the notional total and the skills needed").is_empty());
        // The plural names a skill as the word does.
        assert_eq!(names("Can you read most recent gmails?"), ["gmail"]);
        assert_eq!(names("the google doc I shared"), ["google-docs"]);
        assert!(names("ノーションのページを読んで").is_empty());
    }

    /// Nobody calls a kind of file by the end of its name: a run asked for a file by its program's name began with no word of how one
    /// is made here, and wrote the file's bytes by hand for a minute (2026-12-28).
    #[test]
    fn a_kind_of_file_is_named_by_what_people_call_it() {
        let skills: Vec<Skill> = ["docx", "xlsx", "pptx", "pdf", "google-drive"].into_iter().map(|name| built_in(name).unwrap()).collect();
        for skill in ["docx", "xlsx", "pptx"] {
            let called = &built_in(skill).unwrap().called;
            assert!(!called.is_empty(), "{skill}");
            for words in called {
                let names: Vec<String> = named(&format!("Make a {words} called Costs and put it in my Google Drive"), &skills).into_iter().map(|skill| skill.name.clone()).collect();
                assert_eq!(names, [skill, "google-drive"], "{words}");
            }
        }
        assert!(named("Look up the word of the day and give me a power bank to buy", &skills).is_empty());
    }
}
