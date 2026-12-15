//! What a finished run could keep for the next one: answers the person typed or the model wrote
//! on an application that another application will ask again.
//!
//! The shape follows the memory pipeline of OpenAI Codex (`THIRD_PARTY.md`): after a session,
//! extract what is worth keeping, redact what must not be kept, and rank by use. Here the
//! extraction is the table of what the run filled in (`ledger.rs`): a free-text answer is a
//! candidate; a model is asked which of them would serve on another application, and to title them
//! (a motivation written for one company does not). Nothing is stored here, and nothing is stored
//! without the person: the runner hands the proposals to the app, which keeps what the person
//! approves. Ranking by use is the runner's, from the answers the run recalled
//! (`Report::recalled`).
//!
//! What a page says never writes to the vault: a proposal is made only from what the run typed.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::ledger::{Filled, PRIVATE};
use crate::model::{clip_text, parse_json};
use crate::ports::{Message, ModelRequest, Role};
use crate::run::Agent;
use crate::vault::Vault;

/// The fewest characters and words a typed text has to be an answer worth keeping.
const MIN_ANSWER_CHARS: usize = 60;
const MIN_ANSWER_WORDS: usize = 10;
/// A question put as one, and answered shorter.
const MIN_QUESTION_WORDS: usize = 6;
/// The most proposals a run makes, and the longest title.
pub const MAX_PROPOSALS: usize = 6;
const MAX_TITLE_CHARS: usize = 80;

/// What replaces a secret in a text.
pub const REDACTED: &str = "[redacted]";

/// An answer a run could keep.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    /// `p1`, `p2`, ... for the app to name it by.
    pub id: String,
    /// What it would be kept as; `answer` is the only kind so far.
    pub kind: String,
    pub title: String,
    pub text: String,
}

/// The answers of a run's proposals that can be kept, each with its title and its words trimmed.
pub fn keepable(proposals: Vec<Proposal>) -> Vec<Proposal> {
    proposals
        .into_iter()
        .filter(|proposal| matches!(proposal.kind.as_str(), "" | "answer"))
        .filter_map(|mut proposal| {
            proposal.text = proposal.text.trim().to_owned();
            proposal.title = proposal.title.trim().to_owned();
            (!proposal.text.is_empty()).then_some(proposal)
        })
        .collect()
}

/// The free-text answers a run typed that its vault does not have, redacted texts left out.
pub fn candidates(ledger: &[Filled], vault: &Vault) -> Vec<Proposal> {
    let answers: Vec<String> = vault.answers.iter().map(|answer| squash(&answer.text)).filter(|text| !text.is_empty()).collect();
    let values: Vec<String> = vault.fields.iter().filter(|field| field.shown()).map(|field| squash(&field.value)).collect();
    let mut out: Vec<Proposal> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for entry in ledger {
        if entry.value.starts_with("vault:") || entry.value == PRIVATE {
            continue;
        }
        let text = if entry.full.is_empty() { entry.value.trim() } else { entry.full.trim() };
        let words = text.split_whitespace().count();
        let answers_a_question = entry.label.trim_end().ends_with('?') && words >= MIN_QUESTION_WORDS;
        if !(answers_a_question || (text.chars().count() >= MIN_ANSWER_CHARS && words >= MIN_ANSWER_WORDS)) {
            continue;
        }
        // A text with a secret in it is kept by nobody.
        if redact(text) != text {
            continue;
        }
        let normal = squash(text);
        // An answer the vault has, whole or in part, or a detail it has, is not new.
        if answers.iter().any(|known| known.contains(&normal) || normal.contains(known.as_str())) || values.contains(&normal) || seen.contains(&normal) {
            continue;
        }
        seen.push(normal);
        out.push(Proposal { id: format!("p{}", out.len() + 1), kind: "answer".to_string(), title: clip_text(entry.label.trim(), MAX_TITLE_CHARS), text: text.to_string() });
        if out.len() == MAX_PROPOSALS {
            break;
        }
    }
    out
}

/// A text with what looks like a secret taken out: a long run of letters and digits (a token, a
/// key), a card number, an identity number written with dashes. It is a net with wide holes, not a
/// guarantee: the person reads every proposal before it is kept.
pub fn redact(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if c.is_ascii_digit() {
            // A run of digits that may be spaced or dashed: a card, an identity number.
            let mut end = at;
            let mut digits = 0;
            let mut last_digit = at;
            while end < chars.len() && (chars[end].is_ascii_digit() || ((chars[end] == ' ' || chars[end] == '-') && end + 1 < chars.len() && chars[end + 1].is_ascii_digit())) {
                if chars[end].is_ascii_digit() {
                    digits += 1;
                    last_digit = end;
                }
                end += 1;
            }
            let run: String = chars[at..=last_digit].iter().collect();
            let identity = digits == 9 && run.matches('-').count() == 2;
            // A word glued to the run (an order number, a token) is the token rule's to judge.
            let glued = (at > 0 && chars[at - 1].is_ascii_alphanumeric()) || chars.get(last_digit + 1).is_some_and(|next| next.is_ascii_alphanumeric());
            if !glued && ((13..=19).contains(&digits) || identity) {
                out.push_str(REDACTED);
                at = last_digit + 1;
                continue;
            }
        }
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            let mut end = at;
            while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_' || chars[end] == '-') {
                end += 1;
            }
            let word: String = chars[at..end].iter().collect();
            let letters = word.chars().any(|c| c.is_ascii_alphabetic());
            let numbers = word.chars().any(|c| c.is_ascii_digit());
            if word.chars().count() >= 24 && letters && numbers {
                out.push_str(REDACTED);
            } else {
                out.push_str(&word);
            }
            at = end;
            continue;
        }
        out.push(c);
        at += 1;
    }
    out
}

/// Lowercase, one space between words: to tell whether two texts are the same.
fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

#[derive(Deserialize)]
struct Keep {
    #[serde(default)]
    keep: Vec<Kept>,
}

#[derive(Deserialize)]
struct Kept {
    index: usize,
    #[serde(default)]
    title: String,
}

const CURATE_PROMPT: &str = "A helper filled in a job application for a person. These are free-text answers it typed, numbered. Choose the ones the person would want to reuse as they stand on other applications: answers about themselves, their way of working, their motivations in general. Leave out an answer that names this company, this job or this page's details, one that only repeats a fact (a name, an address), and one that is not an answer at all. Give each one you keep a short title that says which question it answers, without the company's name. Answer with one JSON object: {\"keep\": [{\"index\": <the number>, \"title\": \"<the title>\"}]}, empty when none is worth keeping.";

impl Agent {
    /// The answers this run typed that the person may want to keep, for them to approve. A model
    /// picks the ones that would serve on another application and titles them; when it cannot,
    /// all the candidates go to the person, who picks.
    pub fn proposals(&self, id: &str) -> Vec<Proposal> {
        let Some(session) = self.session(id) else { return Vec::new() };
        let (found, goal) = {
            let s = session.lock().unwrap();
            (candidates(&s.ledger, &s.profile.vault), s.task.goal.lines().next().unwrap_or("").to_string())
        };
        if found.is_empty() {
            return found;
        }
        let listed: String = found.iter().enumerate().map(|(i, proposal)| format!("{}. {}: {}\n", i + 1, proposal.title, clip_text(&proposal.text, 600))).collect();
        let request = ModelRequest {
            messages: vec![
                Message { role: Role::System, text: CURATE_PROMPT.to_string(), ..Default::default() },
                Message { role: Role::User, text: format!("The task was: {goal}\n\nThe answers:\n{listed}"), ..Default::default() },
            ],
            schema_name: "keep".to_string(),
            schema: json!({
                "type": "object", "additionalProperties": false, "required": ["keep"],
                "properties": {"keep": {"type": "array", "items": {"type": "object", "additionalProperties": false, "required": ["index", "title"], "properties": {"index": {"type": "integer"}, "title": {"type": "string"}}}}},
            }),
        };
        let writer = self.writer();
        let chosen = writer.complete(request).ok().and_then(|response| parse_json::<Keep>(&response.content).ok());
        let Some(chosen) = chosen else { return found };
        let mut out: Vec<Proposal> = Vec::new();
        for kept in chosen.keep {
            let Some(proposal) = kept.index.checked_sub(1).and_then(|at| found.get(at)) else { continue };
            if out.iter().any(|had| had.text == proposal.text) {
                continue;
            }
            let title = redact(clip_text(kept.title.trim(), MAX_TITLE_CHARS).as_str());
            out.push(Proposal { id: format!("p{}", out.len() + 1), title: if title.trim().is_empty() { proposal.title.clone() } else { title }, ..proposal.clone() });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{Answer, Field, Policy};

    fn typed(label: &str, text: &str) -> Filled {
        let value = clip_text(text, 100);
        Filled { label: label.into(), full: if value == text { String::new() } else { text.into() }, value, page: "Apply".into(), url: "https://j.test/apply".into(), step: 1 }
    }

    const MOTIVATION: &str = "I enjoy building small, reliable tools, and I have worked remotely for five years with teams across several time zones.";

    #[test]
    fn a_free_text_answer_the_vault_lacks_is_a_candidate() {
        let vault = Vault {
            fields: vec![Field::new("first_name", "First name", "Jane", Policy::Fill, false)],
            answers: vec![Answer { id: "known".into(), title: "Known".into(), text: "I focus best at home, and I have worked remotely for five years.".into() }],
            ..Default::default()
        };
        let ledger = vec![
            typed("First name", "Jane"),
            typed("Why this job?", MOTIVATION),
            typed("Expected salary", "85000"),
            typed("Cover letter", &"x".repeat(5)),
            Filled { label: "National ID".into(), value: "vault:national_id".into(), page: "Apply".into(), url: "u".into(), step: 1, full: String::new() },
            Filled { label: "Password".into(), value: PRIVATE.into(), page: "Apply".into(), url: "u".into(), step: 1, full: String::new() },
            typed("Again", MOTIVATION),
            typed("Known", "I focus best at home, and I have worked remotely for five years."),
            typed("Key", "My API key is sk-ABCDEFGHIJKLMNOPQRSTUV12345 and I would like to be called about the role soon."),
            typed("Why remote?", "Because I work best undisturbed at home."),
        ];
        let found = candidates(&ledger, &vault);
        let seen: Vec<(&str, &str)> = found.iter().map(|p| (p.id.as_str(), p.title.as_str())).collect();
        // The motivation once, titled by its question; a short answer to a real question; nothing else.
        assert_eq!(seen, vec![("p1", "Why this job?"), ("p2", "Why remote?")], "{found:?}");
        assert_eq!(found[0].text, MOTIVATION, "the whole text, not the cut one the table shows");
        assert_eq!(found[0].kind, "answer");
    }

    #[test]
    fn what_looks_like_a_secret_is_taken_out() {
        assert_eq!(redact("Call 030 1234567 or write."), "Call 030 1234567 or write.");
        assert_eq!(redact("card 4111 1111 1111 1111 expires"), "card [redacted] expires");
        assert_eq!(redact("ssn 123-45-6789."), "ssn [redacted].");
        assert_eq!(redact("key sk-ABCDEFGHIJKLMNOPQRSTUV12345 ok"), "key [redacted] ok");
        assert_eq!(redact("see https://www.example.com/a/very/long/path/with-many-parts-1234 now"), "see https://www.example.com/a/very/long/path/with-many-parts-1234 now");
        assert_eq!(redact("order 20260101123456789012 shipped"), "order 20260101123456789012 shipped", "a number glued to nothing else but long is not a card unless 13 to 19 digits");
        assert_eq!(redact("plain words only — ünïcode too"), "plain words only — ünïcode too");
        // A token of the right length with letters and digits is a secret; words alone are not.
        assert_eq!(redact("internationalizationandlocalization"), "internationalizationandlocalization");
    }

    struct Curator(&'static str);

    impl crate::ports::Model for Curator {
        fn complete(&self, request: ModelRequest) -> Result<crate::ports::ModelResponse, crate::ports::Error> {
            assert_eq!(request.schema_name, "keep");
            assert!(request.messages[1].text.contains("1. Why this job?") && request.messages[1].text.contains("2. Why Acme?"), "{}", request.messages[1].text);
            if self.0.is_empty() {
                return Err(crate::ports::Error::new(crate::ports::ErrorKind::Server, "down"));
            }
            Ok(crate::ports::ModelResponse { content: self.0.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "curator"
        }
    }

    fn ran_with(curator: &'static str) -> Vec<Proposal> {
        use crate::profile::Profile;
        use crate::run::Config;
        use crate::task::Task;
        let agent = Agent::new(Config::default(), Box::new(Curator(curator)));
        let id = agent.start(Task::new("Apply to Acme"), Profile::default());
        agent.session(&id).unwrap().lock().unwrap().ledger = vec![
            typed("Why this job?", MOTIVATION),
            typed("Why Acme?", "I admire Acme's work on small reliable tools, and I would like to help build the next ones with you."),
        ];
        agent.proposals(&id)
    }

    #[test]
    fn a_model_picks_the_answers_that_would_serve_again_and_titles_them() {
        let kept = ran_with(r#"{"keep":[{"index":1,"title":"Why I like small tools sk-1234567890abcdefghij12345"},{"index":9,"title":"nothing"}]}"#);
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!((kept[0].id.as_str(), kept[0].text.as_str()), ("p1", MOTIVATION));
        assert!(kept[0].title.starts_with("Why I like small tools") && kept[0].title.contains(REDACTED), "titles are redacted too: {}", kept[0].title);
        // None worth keeping is an empty list, not an error.
        assert!(ran_with(r#"{"keep":[]}"#).is_empty());
    }

    #[test]
    fn a_model_that_cannot_choose_leaves_the_choice_to_the_person() {
        let all = ran_with("");
        assert_eq!(all.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["Why this job?", "Why Acme?"]);
        assert_eq!(ran_with("not json").len(), 2);
    }
}
