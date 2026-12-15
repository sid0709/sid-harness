//! The words a run says to the person, in the person's language, and where its diagnostics go. The host gives the
//! harness its own once, at its start (`set`). A harness with no host words says the English as it is, and writes
//! its diagnostics to standard error.

use std::fmt::{Display, Write as _};
use std::sync::OnceLock;

/// The host's words and log.
#[derive(Clone, Copy)]
pub struct Words {
    /// A sentence written in English, in the person's language.
    pub sentence: fn(&'static str) -> &'static str,
    /// A sentence with `{}` parts, in the person's language, each part put in.
    pub phrase: fn(&'static str, &[&dyn Display]) -> String,
    /// Writes a line to the host's diagnostics log, under `area`.
    pub diagnostic: fn(&str, &str),
}

static WORDS: OnceLock<Words> = OnceLock::new();

/// Gives the harness the host's words, once: a later call changes nothing.
pub fn set(words: Words) {
    let _ = WORDS.set(words);
}

/// `english` in the person's language.
pub fn t(english: &'static str) -> &'static str {
    WORDS.get().map_or(english, |words| (words.sentence)(english))
}

/// `template` in the person's language, each `{}` taking the next of `parts`.
pub fn phrase(template: &'static str, parts: &[&dyn Display]) -> String {
    match WORDS.get() {
        Some(words) => (words.phrase)(template, parts),
        None => fill(template, parts),
    }
}

/// Writes a line to the host's diagnostics log; with no host, to standard error.
pub fn diagnostic(area: &str, line: &str) {
    match WORDS.get() {
        Some(words) => (words.diagnostic)(area, line),
        None => eprintln!("{area}: {line}"),
    }
}

/// `template` with each `{}` taking the next of `parts`, as written.
fn fill(template: &str, parts: &[&dyn Display]) -> String {
    let mut filled = String::new();
    let mut parts = parts.iter();
    let mut rest = template;
    while let Some(at) = rest.find("{}") {
        filled.push_str(&rest[..at]);
        if let Some(part) = parts.next() {
            let _ = write!(filled, "{part}");
        }
        rest = &rest[at + 2..];
    }
    filled.push_str(rest);
    filled
}

#[cfg(test)]
mod tests {
    use super::{fill, phrase, t};

    #[test]
    fn with_no_host_words_the_english_is_said_as_it_is() {
        assert_eq!(t("Stopped."), "Stopped.");
        assert_eq!(phrase("Reading {} tabs given as reference", &[&3]), "Reading 3 tabs given as reference");
        assert_eq!(fill("{} of {}", &[&1, &"2"]), "1 of 2");
        assert_eq!(fill("no parts {}", &[]), "no parts ");
    }
}
