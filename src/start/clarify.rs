//! Whether a request must be asked about before it is carried out: it can be read in two ways, the readings come to different
//! results, and nothing the run is given or could look up settles which was meant.
//!
//! Two judges have to agree, since one alone asks too much. A small call of its own reads the request beside the sheet's, by the
//! same model, and answers with the questions it would put to the person, most often none. Only when there are some is the
//! decision model asked whether they matter. Neither changes a word of what the sheet and the route are asked, and no run waits
//! for them (`conduct::unclear`).
//!
//! The same call writes the answers to pick from for a run that stopped because only the person can choose (`choices`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::intake::{in_view, tools_text};
use crate::model::{clip_text, parse_json};
use crate::ports::{Decider, Decision, Error, ErrorKind, Message, Model, ModelRequest, Part, Question as Judged, Role};
use crate::prompt::render;
use crate::run::{Choice, MAX_CHOICES, Question, offered};
use crate::tools::Tool;

const CLARIFY_TEMPLATE: &str = concat!(include_str!("../llm/prompts/shared/sid.md"), include_str!("prompts/clarify.md"));

/// How sure the decision model must be that the person would mind a wrong guess, for them to be asked.
pub const UNCLEAR_AT: f64 = 0.6;
/// The most questions one card asks.
pub const MAX_QUESTIONS: usize = 3;
/// The fewest answers a question has to pick from before the start: with one there is nothing to choose.
const MIN_CHOICES: usize = 2;
/// The most characters of a question, of the reason for it, and of the line that says what was asked.
const MAX_QUESTION_CHARS: usize = 300;
const MAX_LINE_CHARS: usize = 80;
const ASK_MATTERS: &str = "matters";

/// What the person is asked at once, with answers to pick from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unclear {
    /// What was asked, in a few words of the person's language: the first line of the run their answer begins.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    /// One, two or three, to be asked one after the other. They have no ids of their own yet.
    pub questions: Vec<Question>,
}

impl Unclear {
    /// The questions with their answers in words, as the record keeps them and a view with no card for them shows them.
    pub fn words(&self) -> String {
        let mut lines = Vec::new();
        for question in &self.questions {
            lines.push([question.text.as_str(), question.why.as_str()].join(" ").trim().to_owned());
            lines.extend(question.options.iter().map(|choice| match choice.detail.as_str() {
                "" => format!("- {}", choice.label),
                detail => format!("- {}: {detail}", choice.label),
            }));
        }
        lines.join("\n")
    }
}

/// What the small call is shown: what the sheet's call is, and what is remembered of the person, which may settle the request.
#[derive(Clone, Default)]
pub struct Seen {
    pub request: String,
    /// The chat before the request, as the sheet is told it (`thread::Rendered::intake`).
    pub conversation: String,
    /// What the person says of themselves (`Profile::facts`).
    pub profile: String,
    /// The memories, as a run is told them (`memories::prompt::block`).
    pub memories: String,
    pub tools: Vec<Tool>,
    /// The page the person asked from: its address and title.
    pub page: Option<(String, String)>,
    /// The language they chose, by its name; empty for the one they wrote in.
    pub language: String,
}

/// What must be asked of the person before the request is carried out; none for most requests. An error when it could not be
/// judged, and then nobody is asked.
pub fn unclear(model: &dyn Model, decider: &dyn Decider, seen: &Seen) -> Result<Option<Unclear>, Error> {
    let mut unclear = asked(model, seen, "")?;
    unclear.questions.retain(|question| question.options.len() >= MIN_CHOICES);
    if unclear.questions.is_empty() {
        return Ok(None);
    }
    match matters(decider, seen, &unclear) {
        Some(sure) if sure < UNCLEAR_AT => return Ok(None),
        Some(_) => {}
        // Nobody to ask a second time: the list decides alone, and asks one thing at the most.
        None => unclear.questions.truncate(1),
    }
    Ok(Some(named(unclear)))
}

/// The answers to pick from for a run that stopped for a choice only the person can make: `problem` is what the run says is in the
/// way, `action` what it asks of the person. When they cannot be written the question stands alone, for the person's own words.
pub fn choices(model: &dyn Model, seen: &Seen, problem: &str, action: &str) -> Unclear {
    let stopped = [problem, action].map(str::trim).join("\n").trim().to_owned();
    let mut unclear = asked(model, seen, &stopped).unwrap_or_default();
    unclear.questions.truncate(1);
    match unclear.questions.first_mut() {
        Some(question) if question.options.len() < MIN_CHOICES => question.options.clear(),
        Some(_) => {}
        None => {
            let text = if action.trim().is_empty() { problem } else { action };
            unclear.questions.push(Question { text: clip_text(text.trim(), MAX_QUESTION_CHARS), ..Question::default() });
        }
    }
    named(unclear)
}

/// The line that says what was asked is there for every card.
fn named(mut unclear: Unclear) -> Unclear {
    if unclear.line.is_empty()
        && let Some(first) = unclear.questions.first()
    {
        unclear.line = clip_text(&first.text, MAX_LINE_CHARS);
    }
    unclear
}

/// The small call: before the start, or, with what a run `stopped` for, for its answers.
fn asked(model: &dyn Model, seen: &Seen, stopped: &str) -> Result<Unclear, Error> {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    let (own, connected): (Vec<Tool>, Vec<Tool>) = seen.tools.iter().cloned().partition(crate::work::own);
    values.insert(if stopped.is_empty() { "before" } else { "stopped" }, if stopped.is_empty() { "1".into() } else { stopped.into() });
    values.insert("request", seen.request.trim().into());
    values.insert("conversation", seen.conversation.trim().into());
    values.insert("profile", seen.profile.trim().into());
    values.insert("memories", seen.memories.trim().into());
    values.insert("abilities", crate::work::abilities(&own));
    values.insert("tools", tools_text(&connected));
    values.insert("today", crate::prompt::today().unwrap_or_default());
    if let Some((address, title)) = &seen.page {
        values.insert("in_view", in_view::text(address, title));
    }
    let mut text = render(CLARIFY_TEMPLATE, &values);
    if !seen.language.trim().is_empty() {
        text = text.replace("in the language they wrote in", &format!("in {}", seen.language.trim()));
    }
    let response = model.complete(ModelRequest {
        messages: vec![Message { role: Role::User, text, ..Default::default() }],
        schema_name: "unclear".to_string(),
        schema: schema(),
    })?;
    let raw: RawUnclear = parse_json(&response.content)
        .map_err(|why| Error::new(ErrorKind::Server, format!("whether the request is clear could not be read: {why}")))?;
    Ok(cleaned(raw))
}

/// How sure the decision model is that these questions matter; none when it cannot be asked.
fn matters(decider: &dyn Decider, seen: &Seen, unclear: &Unclear) -> Option<f64> {
    let mut state = vec![Part::Text(format!("A person asked an agent to do something for them in their browser:\n{}", seen.request.trim()))];
    let mut shown = |what: &str, text: &str| {
        if !text.trim().is_empty() {
            state.push(Part::Text([what, text.trim()].join("\n").trim().to_owned()));
        }
    };
    shown("What was said before:", &seen.conversation);
    shown("What the agent knows of the person:", &seen.profile);
    shown("", &seen.memories);
    if let Some((address, title)) = &seen.page {
        shown("The page they asked from:", &in_view::text(address, title));
    }
    shown("Before it begins, the agent thinks of asking them:", &unclear.words());
    let asks = "Would two careful readers of this request, shown the same, come to different results, and would the person mind getting the one they did not mean? They would not mind a result that they can see at a glance and have changed at no cost, and nothing is unclear that the agent can find out by itself.";
    let questions = BTreeMap::from([(ASK_MATTERS.to_string(), Judged::yes_no(asks))]);
    decider.decide(Decision { state, questions, rule: "unclear" }).ok()?.yes(ASK_MATTERS)
}

#[derive(Deserialize)]
struct RawUnclear {
    #[serde(default)]
    line: String,
    #[serde(default)]
    questions: Vec<RawQuestion>,
}

#[derive(Deserialize)]
struct RawQuestion {
    #[serde(default)]
    text: String,
    #[serde(default)]
    why: String,
    #[serde(default)]
    several: bool,
    #[serde(default)]
    options: Vec<Choice>,
}

/// The questions made fit to show, as a run's own are (`run::offered`): the empty ones and those asked twice dropped, their answers
/// clipped and told apart, and one of them recommended, the first when the model recommends none: it is told to put the likeliest
/// first, and "Let Sid choose" has to take one.
fn cleaned(raw: RawUnclear) -> Unclear {
    let mut seen = std::collections::HashSet::new();
    let questions = raw.questions.into_iter().filter_map(|raw| {
        let text = clip_text(one_line(&raw.text).as_str(), MAX_QUESTION_CHARS);
        if text.is_empty() || !seen.insert(text.to_lowercase()) {
            return None;
        }
        let mut options = offered(raw.options, MAX_CHOICES, false);
        if !options.iter().any(|choice| choice.recommended)
            && let Some(first) = options.first_mut()
        {
            first.recommended = true;
        }
        Some(Question { text, why: clip_text(one_line(&raw.why).as_str(), MAX_QUESTION_CHARS), several: raw.several, options, ..Question::default() })
    });
    let questions = questions.take(MAX_QUESTIONS).collect();
    Unclear { line: clip_text(one_line(&raw.line).as_str(), MAX_LINE_CHARS), questions }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["line", "questions"],
        "properties": {
            "line": {"type": "string"},
            "questions": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["text", "why", "several", "options"],
                    "properties": {
                        "text": {"type": "string"},
                        "why": {"type": "string"},
                        "several": {"type": "boolean"},
                        "options": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "additionalProperties": false,
                                "required": ["label", "detail", "recommended"],
                                "properties": {
                                    "label": {"type": "string"},
                                    "detail": {"type": "string"},
                                    "recommended": {"type": "boolean"}
                                }
                            }
                        }
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests;
