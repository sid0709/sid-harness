//! What the decision model is asked of a click that sent the page or went on, and how its answers are read.

use std::collections::BTreeMap;

use super::{PageWords, Pressed, Refusal};
use crate::ask::clip;
use crate::ports::{Answer, Question, Verdicts};
use crate::review::LIKELY;

/// The keys of the two questions: what became of the click, and which line of the page says so.
const ASK_OUTCOME: &str = "outcome";
const ASK_LINE: &str = "line";
/// The start of the key of a line among the options of the second question, and the option of no line.
const LINE_PREFIX: &str = "l";
const NO_LINE: &str = "none";
/// The most lines put up for the second question, and of each list of what came and went; and the most characters of one.
const MAX_LINES: usize = 20;
const MAX_LINE_CHARS: usize = 300;

/// What became of a click that sends the page or goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// The page is still at work on it.
    Working,
    Accepted,
    /// Refused: an answer is missing or wrong.
    Answers,
    /// Refused for another reason, or with no answer named.
    Other,
    /// The page says nothing of it.
    Silent,
}

const OUTCOMES: [(&str, Outcome, &str); 5] = [
    ("working", Outcome::Working, "The page is still at work on it: a spinner, words such as loading, sending or please wait, or a form that is locked while it waits for the answer."),
    ("accepted", Outcome::Accepted, "It was taken: the page confirms it, shows a next step or other content, or asks for something it did not ask for before the click."),
    ("answers", Outcome::Answers, "It was refused for an answer: the page says that an answer is missing, wrong or not accepted, or marks a field as wrong."),
    ("other", Outcome::Other, "It was refused for another reason: the page says that it did not work or cannot be done, and names no answer as missing or wrong."),
    ("silent", Outcome::Silent, "The page shows what it showed before the click, and nothing on it says that the click was refused."),
];

impl Outcome {
    pub(super) fn option(self) -> &'static str {
        OUTCOMES.iter().find(|(_, outcome, _)| *outcome == self).map_or("", |(option, _, _)| option)
    }

    /// The outcome an answer gives, where one is likely. A refusal is told for another reason only when that alone is likely:
    /// between the two it is one for an answer, which the run looks for as before.
    fn of(answer: &Answer) -> Outcome {
        let likely = |outcome: Outcome| answer.likely(outcome.option()).unwrap_or(0.0);
        let (answers, other) = (likely(Outcome::Answers), likely(Outcome::Other));
        if likely(Outcome::Working) >= LIKELY {
            Outcome::Working
        } else if likely(Outcome::Accepted) >= LIKELY {
            Outcome::Accepted
        } else if other >= LIKELY {
            Outcome::Other
        } else if answers + other >= LIKELY {
            Outcome::Answers
        } else {
            Outcome::Silent
        }
    }
}

/// The lines that may say what became of the click: what the page puts forward as a message, what the last refusal said if it
/// still shows, and what is new since the click.
pub(super) fn lines_to_ask(pressed: &Pressed, now: &PageWords, earlier: Option<&Refusal>) -> Vec<String> {
    let again = earlier.and_then(|refusal| now.still(&refusal.said)).cloned();
    let fresh = now.new_since(&pressed.before);
    let mut lines: Vec<String> = Vec::new();
    for line in now.loud.iter().cloned().chain(again).chain(fresh) {
        if lines.len() < MAX_LINES && !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines
}

/// What was done to the page, and what is new on it and gone from it since, for the decision model.
pub(super) fn since_the_click(pressed: &Pressed, now: &PageWords, earlier: Option<&Refusal>) -> String {
    let mut text = format!("The helper that works this page just made {}, to send the page or to go on to the next step.\n", pressed.click);
    if !now.lines.is_empty() {
        text.push_str(&format!("Lines that are new on the page since that click: {}\n", listed(&now.new_since(&pressed.before), MAX_LINES)));
        text.push_str(&format!("Lines that were there before that click and are gone: {}\n", listed(&now.gone_since(&pressed.before), MAX_LINES)));
        text.push_str(&format!("Fields the page itself marks as wrong now: {}\n", listed(&now.marked, MAX_LINES)));
    }
    if let Some(refusal) = earlier.filter(|refusal| !refusal.said.is_empty()) {
        text.push_str(&match now.still(&refusal.said) {
            Some(line) => format!("The page refused the click before this one, saying {:?}. It still says so after this one: it refused this one too.\n", clip(line, MAX_LINE_CHARS)),
            None => format!("The page refused the click before this one, saying {:?}. It no longer says that.\n", clip(&refusal.said, MAX_LINE_CHARS)),
        });
    }
    text
}

/// The questions, by key.
pub(super) fn questions(click: &str, lines: &[String]) -> BTreeMap<String, Question> {
    let options = OUTCOMES.iter().map(|(option, _, meaning)| (option.to_string(), meaning.to_string())).collect();
    let mut questions = BTreeMap::from([(
        ASK_OUTCOME.to_string(),
        Question::choice(format!("What became of {click}? Judge by what the page says now, and by what is new on it and gone from it since the click. A message that was there before the click and says nothing of it is not about it."), options),
    )]);
    if !lines.is_empty() {
        let mut options: BTreeMap<String, String> = lines.iter().enumerate().map(|(at, line)| (line_key(at), clip(line, MAX_LINE_CHARS))).collect();
        options.insert(NO_LINE.to_string(), "None of these lines says so.".to_string());
        questions.insert(ASK_LINE.to_string(), Question::choice(format!("Which of these lines of the page says that {click} was refused, or why? Take the one that says the most about it, not its heading."), options));
    }
    questions
}

/// What the answers say: the outcome, and the line that says so when it is a refusal, empty when none does. Nothing when the first
/// question was not answered.
pub(super) fn read(verdicts: &Verdicts, lines: &[String]) -> Option<(Outcome, String)> {
    let outcome = Outcome::of(verdicts.answers.get(ASK_OUTCOME)?);
    let refused = matches!(outcome, Outcome::Answers | Outcome::Other);
    let line = verdicts.answers.get(ASK_LINE).filter(|_| refused).and_then(|answer| {
        let sure = |key: &str| answer.likely(key).unwrap_or(0.0);
        let any: f64 = (0..lines.len()).map(|at| sure(&line_key(at))).sum();
        let (_, line) = lines.iter().enumerate().max_by(|a, b| sure(&line_key(a.0)).total_cmp(&sure(&line_key(b.0))))?;
        (any > sure(NO_LINE)).then(|| line.clone())
    });
    Some((outcome, line.unwrap_or_default()))
}

fn line_key(at: usize) -> String {
    format!("{LINE_PREFIX}{}", at + 1)
}

/// The first `most` of some lines, in quotes, with how many more there are.
pub(super) fn listed(lines: &[String], most: usize) -> String {
    if lines.is_empty() {
        return "(none)".to_string();
    }
    let mut text = lines.iter().take(most).map(|line| format!("{:?}", clip(line, MAX_LINE_CHARS))).collect::<Vec<_>>().join("; ");
    if lines.len() > most {
        text.push_str(&format!("; and {} more", lines.len() - most));
    }
    text
}
