//! The skills a request names: their text comes with the run's first look (`Agent::start`), with no step spent asking for it. A run
//! of 2026-12-10 asked to read a page "in notion workspace" and spent its first step, 16 seconds with the look after it, reading the
//! Notion skill.

use super::{Skill, title};

/// The skills of `skills` that `request` names, by the skill's name or by the title the settings screen gives it, as whole words in
/// any case ("notion" or "Notion's" for `notion`, "Google Docs" for `google-docs`), in the order the request first names them.
pub fn named<'a>(request: &str, skills: &'a [Skill]) -> Vec<&'a Skill> {
    let words = words_of(request);
    let mut found: Vec<(usize, &Skill)> = skills
        .iter()
        .filter_map(|skill| {
            [skill.name.replace(['-', '_'], " "), title(&skill.name)]
                .iter()
                .filter_map(|phrase| first_at(&words, &words_of(phrase)))
                .min()
                .map(|at| (at, skill))
        })
        .collect();
    found.sort_by_key(|(at, _)| *at);
    found.into_iter().map(|(_, skill)| skill).collect()
}

/// The words of a text, lowercase, split at anything that is not a letter or a digit.
fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect()
}

/// Where `phrase` first stands in `words`, as whole words; none for an empty phrase.
fn first_at(words: &[String], phrase: &[String]) -> Option<usize> {
    if phrase.is_empty() || phrase.len() > words.len() {
        return None;
    }
    words.windows(phrase.len()).position(|window| window == phrase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill::built_in;

    fn names(request: &str) -> Vec<String> {
        let skills: Vec<Skill> = ["notion", "google-docs", "skill-creator", "slack"].into_iter().map(|name| built_in(name).unwrap()).collect();
        named(request, &skills).into_iter().map(|skill| skill.name.clone()).collect()
    }

    #[test]
    fn a_skill_is_named_by_its_name_or_title_as_whole_words_in_the_order_the_request_names_them() {
        assert_eq!(names("Can you read Aside skill set page in notion workspace without opening notion tab?"), ["notion"]);
        assert_eq!(names("Copy the draft in my Google Docs into Notion's wiki"), ["google-docs", "notion"]);
        // A word that only holds a name, and a request in words of its own, name nothing.
        assert!(names("Write down the notional total and the skills needed").is_empty());
        assert!(names("노션 페이지를 읽어 줘").is_empty());
    }
}
