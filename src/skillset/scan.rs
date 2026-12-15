//! Which skills a script calls: the globals its code names (`gmail`, `googleAccounts`), outside its strings and comments.
//! The harness gives a script only these (`Kind::Eval::skills`), so that what a scheduled run's gate is told of the sites a
//! script reaches is what the script can reach.

use super::SKILLS;

/// The names of the skills whose globals `source` names as code, in the order of `SKILLS`.
pub fn used_in(source: &str) -> Vec<&'static str> {
    let words = code_words(source);
    SKILLS.iter().filter(|skill| words.iter().any(|word| word == skill.global)).map(|skill| skill.name).collect()
}

/// The identifiers of a script that stand on their own (not a property after a dot), outside its strings and comments.
fn code_words(source: &str) -> Vec<String> {
    let chars: Vec<char> = source.chars().collect();
    let mut words = Vec::new();
    let mut at = 0;
    let mut after_dot = false;
    while at < chars.len() {
        let c = chars[at];
        if c == '/' && chars.get(at + 1) == Some(&'/') {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
            continue;
        }
        if c == '/' && chars.get(at + 1) == Some(&'*') {
            at += 2;
            while at < chars.len() && !(chars[at] == '*' && chars.get(at + 1) == Some(&'/')) {
                at += 1;
            }
            at += 2;
            continue;
        }
        if c == '"' || c == '\'' {
            at += 1;
            while at < chars.len() && chars[at] != c && chars[at] != '\n' {
                if chars[at] == '\\' {
                    at += 1;
                }
                at += 1;
            }
            at += 1;
            after_dot = false;
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' {
            let start = at;
            while at < chars.len() && (chars[at].is_alphanumeric() || chars[at] == '_' || chars[at] == '$') {
                at += 1;
            }
            if !after_dot {
                words.push(chars[start..at].iter().collect());
            }
            after_dot = false;
            continue;
        }
        if !c.is_whitespace() {
            after_dot = c == '.' && !(chars.get(at + 1) == Some(&'.') || (at > 0 && chars[at - 1] == '.'));
        }
        at += 1;
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_is_used_by_its_global_in_code_and_not_in_a_string_a_comment_or_after_a_dot() {
        assert_eq!(used_in("const a = await googleAccounts.list(); return a;"), ["google-accounts"]);
        assert_eq!(used_in("await googleAccounts\n  .print()"), ["google-accounts"]);
        assert!(used_in("// googleAccounts.list()\nreturn 'googleAccounts.list()' + \"googleAccounts\";").is_empty());
        assert!(used_in("/* googleAccounts */ return x.googleAccounts;").is_empty());
        assert!(used_in("return sessionFetch('https://accounts.google.com/').text").is_empty());
        // A spread is no property.
        assert_eq!(used_in("const all = [...googleAccounts.list()];"), ["google-accounts"]);
    }
}
