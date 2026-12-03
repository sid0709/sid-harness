//! A public fact drafted from a web search, to be confirmed on the page itself.
//!
//! When the route allows it (`route.rs`), the run asks a web search for the person's request while the browser opens the site, and a
//! model that searches the web drafts the answer with the lines it read it from and the page's address. The draft is shown to the person
//! at once, marked unconfirmed. A search's copy of a page can be old, from another country's version of the page, or misread; the page
//! as it is now decides, at the end of the run, like any answer (`gate::hold_for_source`: the lines are looked for in the pages the run
//! saw and the decision model says whether a line says what the quote says), and the draft is told to the model as a lead to check.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::parse_json;
use crate::page::squeeze;
use crate::ports::{Decider, Decision, Error, ErrorKind, Hit, Message, Model, ModelRequest, Part, Question, Role, Usage};
use crate::prompt::render;

const DRAFT_ONLINE_TEMPLATE: &str = include_str!("prompts/draft-online.md");
const WRITE_ANSWER_TEMPLATE: &str = include_str!("prompts/write-answer.md");
/// The most lines a draft keeps: a table of four branches on two kinds of day takes ten, its
/// headers four more.
const MAX_SOURCE_LINES: usize = 16;

/// An answer written from a search before the page was read.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// The answer as the person reads it (`prompt::ANSWER_STYLE`).
    pub answer: String,
    /// The page the search found it on, and its title when the search gave one.
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The lines of the search's copy of that page the answer was read from.
    pub source: Vec<String>,
    #[serde(skip)]
    pub usage: Usage,
}

#[derive(Deserialize)]
struct RawDraft {
    #[serde(default)]
    found: bool,
    #[serde(default)]
    answer: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    source: Vec<String>,
}

/// What one call of a model that searches the web brought: the pages it cited, and, when one
/// of them settles the request, a draft of the answer.
#[derive(Clone, Debug, Default)]
pub struct Online {
    pub hits: Vec<Hit>,
    pub draft: Option<Draft>,
    pub usage: Usage,
}

/// Asks a model that searches the web itself (Perplexity's Sonar, through OpenRouter, on the
/// key the run already has) for the answer and the lines it read it from, in one call. Such a
/// model returns no page text to check the lines against, only the pages it cited: the lines
/// are checked on the page alone (`gate::hold_for_source`), which is the check that counts. It reads a page's
/// table as rows of cells joined by bars, so a quoted row becomes its cells (`lines_of`).
///
/// The call is streamed: `on_answer` is handed the answer as far as it has been written, each
/// time it grows, so the person reads it while its lines are still being quoted after it.
pub fn draft_online(model: &dyn Model, request: &str, on_answer: &mut dyn FnMut(&str)) -> Result<Online, Error> {
    let mut values = BTreeMap::new();
    values.insert("request", request.trim().to_string());
    values.insert("answer_style", crate::prompt::ANSWER_STYLE.to_string());
    let mut shown = String::new();
    let response = model.complete_streaming(
        ModelRequest {
            messages: vec![Message { role: Role::User, text: render(DRAFT_ONLINE_TEMPLATE, &values), images: vec![], cache: false }],
            // Asked for in words: these models take no schema.
            schema_name: String::new(),
            schema: Value::Null,
        },
        &mut |text| {
            let answer = tidy(&partial_answer(text).unwrap_or_default());
            if !answer.is_empty() && answer != shown {
                on_answer(&answer);
                shown = answer;
            }
        },
    )?;
    let mut online = Online { hits: response.citations.clone(), draft: None, usage: response.usage };
    let Ok(raw) = parse_json::<RawDraft>(&response.content) else { return Ok(online) };
    let answer = tidy(raw.answer.as_deref().unwrap_or(""));
    let url = raw.url.as_deref().map(str::trim).unwrap_or("").to_string();
    let lower = url.to_ascii_lowercase();
    let source: Vec<String> = lines_of(&raw.source).into_iter().take(MAX_SOURCE_LINES).collect();
    if raw.found && !answer.is_empty() && !source.is_empty() && (lower.starts_with("https://") || lower.starts_with("http://")) {
        // The page the answer is from leads the pages found.
        if !online.hits.iter().any(|hit| hit.url == url) {
            online.hits.insert(0, Hit { title: String::new(), url: url.clone(), text: String::new(), date: String::new() });
        }
        let title = online.hits.iter().find(|hit| hit.url == url).map(|hit| hit.title.trim().to_string()).unwrap_or_default();
        online.draft = Some(Draft { answer, url, title, source, usage: response.usage });
    }
    Ok(online)
}

/// The "answer" of a JSON object that is still being written, as far as it has come: the text
/// of its string up to the closing quote, or to the end of what has arrived. Nothing before the
/// string has begun, or when the answer is null.
fn partial_answer(text: &str) -> Option<String> {
    let after = &text[text.find("\"answer\"")? + "\"answer\"".len()..];
    let mut chars = after.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push(' '),
                Some(c @ ('"' | '\\' | '/')) => out.push(c),
                Some('u') => {
                    let code: String = chars.by_ref().take(4).collect();
                    // Half of a surrogate pair, or a code not yet whole, waits for the rest.
                    match u32::from_str_radix(&code, 16).ok().filter(|_| code.len() == 4).and_then(char::from_u32) {
                        Some(c) => out.push(c),
                        None => break,
                    }
                }
                _ => break,
            },
            c => out.push(c),
        }
    }
    Some(out)
}

/// How sure the decision model must be that an answer says what its lines say, and that a rewritten answer states nothing its lines do not.
const COMPLETE_AT: f64 = 0.7;
const FAITHFUL_AT: f64 = 0.7;

/// Puts one yes/no question about an answer and its lines to the decision model; how sure it is. `None` when it cannot be asked.
fn put(decider: &(dyn Decider + Send + Sync), rule: &'static str, key: &str, question: &str, state: String) -> Option<f64> {
    let mut questions = BTreeMap::new();
    questions.insert(key.to_string(), Question::yes_no(question));
    decider.decide(Decision { state: vec![Part::Text(state)], questions, rule }).ok()?.yes(key)
}

/// What the decision model is shown of a request, the lines an answer was read from and the answer.
fn shown(request: &str, source: &[String], answer: &str) -> String {
    format!("A request: {:?}\n\nThe lines a web search read the answer from:\n{}\nThe answer written from them: {answer:?}", request.trim(), source.iter().map(|line| format!("- {line}\n")).collect::<String>())
}

/// Whether a searching model's answer already says what its lines say about the request, as the decision model reads it: every case, figure
/// and name the lines give for what was asked, and nothing the lines do not say. Such an answer is shown as it is. A terse one ("25 seats
/// (55 chairs)" for a table of four branches) leaves cases of its lines out, and one with a figure the lines lack is not read from them; both
/// are written again (`write_answer`), which costs a second model call. `false` when the decision model cannot be asked: it is written again.
pub fn is_complete(decider: Option<&(dyn Decider + Send + Sync)>, request: &str, draft: &Draft) -> bool {
    let Some(decider) = decider else { return false };
    let question = "Does the answer say what the lines say about what was asked: every case, figure and name they give for it (a table of branches or of days is all of its rows, not one of them), and nothing the lines do not say?";
    put(decider, "answer_complete", "complete", question, shown(request, &draft.source, &draft.answer)).is_some_and(|p| p >= COMPLETE_AT)
}

/// Writes a searching model's answer again for the person (`prompt::ANSWER_STYLE`): such a
/// model answers tersely, "25 seats (55 chairs)" for a table of four branches on two kinds of day, which
/// says nothing of the cases a person must choose between. The run's own model writes it from
/// the lines the draft was read from and what the search answered. Everything it states must be in those
/// lines, as the decision model reads them; when it says otherwise or cannot be asked, or the call fails, the draft keeps the search's answer.
pub fn write_answer(model: &dyn Model, decider: Option<&(dyn Decider + Send + Sync)>, request: &str, draft: &Draft) -> Result<Option<String>, Error> {
    let mut values = BTreeMap::new();
    values.insert("request", request.trim().to_string());
    values.insert("url", draft.url.clone());
    values.insert("lines", draft.source.join("\n"));
    values.insert("said", draft.answer.clone());
    values.insert("answer_style", crate::prompt::ANSWER_STYLE.to_string());
    let response = model.complete(ModelRequest {
        messages: vec![Message { role: Role::User, text: render(WRITE_ANSWER_TEMPLATE, &values), images: vec![], cache: false }],
        schema_name: "answer".to_string(),
        schema: json!({"type": "object", "additionalProperties": false, "required": ["answer"], "properties": {"answer": {"type": "string"}}}),
    })?;
    #[derive(Deserialize)]
    struct Written {
        #[serde(default)]
        answer: String,
    }
    let written: Written = parse_json(&response.content).map_err(|why| Error::new(ErrorKind::Server, format!("the answer could not be read: {why}")))?;
    let answer = tidy(&written.answer);
    if answer.is_empty() {
        return Ok(None);
    }
    let question = "Is everything the answer states (every figure, name and fact) in the lines, and nothing that is not?";
    let faithful = decider.and_then(|decider| put(decider, "answer_faithful", "faithful", question, shown(request, &draft.source, &answer))).is_some_and(|p| p >= FAITHFUL_AT);
    Ok(faithful.then_some(answer))
}

/// An answer as it is shown: citation marks dropped, each line's spaces squeezed, empty lines
/// gone; its lines and its emphasis kept, as the person reads them.
pub fn tidy(text: &str) -> String {
    strip_citations(text).lines().map(|line| line.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

/// The lines a draft quotes, as the map is searched for them: the spaces squeezed, markdown's
/// emphasis and citation marks dropped, and a table row of cells joined by bars
/// (`| Main | 20 seats (44 chairs) |`) taken as its cells, each once.
fn lines_of(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in raw {
        let line = strip_marks(unlisted(line));
        let cells: Vec<&str> = line.split('|').map(str::trim).filter(|cell| !cell.is_empty() && !cell.chars().all(|c| matches!(c, '-' | ':' | ' '))).collect();
        let parts = if line.contains('|') { cells } else { vec![line.as_str()] };
        for part in parts {
            let part = squeeze(part);
            if !part.is_empty() && !out.contains(&part) {
                out.push(part);
            }
        }
    }
    out
}

/// A line without the markdown that starts it: a heading's hashes, a quote's mark, a bullet.
fn unlisted(line: &str) -> &str {
    let line = line.trim_start().trim_start_matches('#').trim_start();
    let line = line.strip_prefix("> ").unwrap_or(line);
    ["- ", "* ", "• "].iter().find_map(|bullet| line.strip_prefix(bullet)).unwrap_or(line)
}

/// A text without markdown's emphasis (`**`, `__`, backticks) and citation marks (`[1]`).
fn strip_marks(text: &str) -> String {
    strip_citations(&text.replace("**", "").replace("__", "").replace('`', ""))
}

/// A text without citation marks (`[1]`), whose numbers are not figures of the answer.
fn strip_citations(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            let digits = chars[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && chars.get(i + 1 + digits) == Some(&']') {
                i += digits + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// What the page made of a draft, as the decision model read it (`Agent::confirm_draft`): no word of the page is compared with a word of the
/// draft here.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Confirmation {
    /// The draft's lines the page bears out, each with the number of the node it was found in.
    pub held: Vec<(u32, String)>,
    /// The draft's lines the page does not bear out.
    pub missing: Vec<String>,
    /// Whether the lines held do not carry everything the answer states: a figure, a name or a fact that none of them holds.
    pub unsupported: bool,
}

impl Confirmation {
    /// Whether the page holds the draft: some of its lines are borne out, and they carry all the answer states. A line the page may not have
    /// drawn yet (a heading) does not stop it.
    pub fn confirmed(&self) -> bool {
        !self.held.is_empty() && !self.unsupported
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ModelResponse;

    /// Answers as Perplexity's Sonar does through OpenRouter: JSON in a code fence, a table
    /// quoted as rows, emphasis and citation marks, and the pages it cited.
    struct Searching(&'static str);

    impl Model for Searching {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            assert!(request.schema.is_null(), "a searching model takes no schema");
            assert!(request.messages[0].text.contains("Search the web") && request.messages[0].text.contains("rooms"));
            let cited = |url: &str| Hit { title: "Rooms".into(), url: url.into(), text: String::new(), date: String::new() };
            Ok(ModelResponse { content: self.0.to_string(), citations: vec![cited("https://library.example/visit/hours.html"), cited("https://library.example/visit/rooms.html")], ..Default::default() })
        }
        fn name(&self) -> &str {
            "searching"
        }
    }

    #[test]
    fn a_searching_model_drafts_in_one_call_and_its_rows_become_cells() {
        let model = Searching("```json\n{\"found\":true,\"answer\":\"Main branch allows **20 seats (44 chairs)**[1] and East branch 25 seats (55 chairs)[2].\",\"url\":\"https://library.example/visit/rooms.html\",\"source\":[\"|Weekdays (all other branches*)|20 seats (44 chairs)|25 seats (55 chairs)|\",\"|---|---|---|\",\"**20 seats (44 chairs)**\"]}\n```\nSources: [1] [2]");
        let online = draft_online(&model, "the weekday seats of the town library's reading rooms", &mut |_| {}).unwrap();
        let draft = online.draft.unwrap();
        assert_eq!(draft.answer, "Main branch allows **20 seats (44 chairs)** and East branch 25 seats (55 chairs).");
        assert_eq!(draft.source, vec!["Weekdays (all other branches*)", "20 seats (44 chairs)", "25 seats (55 chairs)"]);
        assert_eq!(online.hits.len(), 2);
        // Nothing found, or no JSON at all: the pages it cited still come back.
        let none = draft_online(&Searching(r#"{"found":false,"answer":null,"url":null,"source":[]}"#), "the reading rooms", &mut |_| {}).unwrap();
        assert!(none.draft.is_none() && none.hits.len() == 2);
        assert!(draft_online(&Searching("The room holds 20 seats."), "the reading rooms", &mut |_| {}).unwrap().draft.is_none());
        // An address that is not one makes no draft.
        assert!(draft_online(&Searching(r#"{"found":true,"answer":"20 seats","url":"library.example","source":["20 seats (44 chairs)"]}"#), "the rooms", &mut |_| {}).unwrap().draft.is_none());
    }

    /// Writes the answer it is given, and keeps the prompt it was sent.
    struct Writing(&'static str, std::sync::Mutex<String>);

    impl Model for Writing {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            *self.1.lock().unwrap() = request.messages[0].text.clone();
            assert_eq!(request.schema_name, "answer");
            Ok(ModelResponse { content: self.0.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "writing"
        }
    }

    #[test]
    fn a_terse_answer_is_written_again_for_the_person_with_no_figure_the_lines_lack() {
        let draft = Draft {
            answer: "25 seats (55 chairs)".into(),
            url: "https://library.example/visit/rooms.html".into(),
            title: "Reading rooms".into(),
            source: vec!["Main branch".into(), "East branch".into(), "Weekdays (all other branches*)".into(), "20 seats (44 chairs)".into(), "25 seats (55 chairs)".into()],
            usage: Usage::default(),
        };
        let model = Writing(r#"{"answer":"It depends on the day.\n- Main branch: **20 seats** (44 chairs)[1]\n\n-   East branch: **25 seats** (55 chairs)"}"#, Default::default());
        let decider = crate::testing::Sure::of(&[("faithful", 0.95)]);
        let written = write_answer(&model, Some(&*decider), "the weekday seats of the town library's main room", &draft).unwrap();
        assert_eq!(written.as_deref(), Some("It depends on the day.\n- Main branch: **20 seats** (44 chairs)\n- East branch: **25 seats** (55 chairs)"));
        let sent = model.1.lock().unwrap().clone();
        assert!(sent.contains("Main branch\nEast branch\n") && sent.contains("25 seats (55 chairs)") && sent.contains(crate::prompt::ANSWER_STYLE), "{sent}");
        // The decision model says the new answer states what the lines do not hold: the search's answer stays. So it does when it cannot be asked.
        let made_up = Writing(r#"{"answer":"It depends on the day.\n- West branch: **35 seats**"}"#, Default::default());
        let doubting = crate::testing::Sure::of(&[("faithful", 0.05)]);
        assert_eq!(write_answer(&made_up, Some(&*doubting), "the rooms", &draft).unwrap(), None);
        assert_eq!(write_answer(&made_up, None, "the rooms", &draft).unwrap(), None);
    }

    #[test]
    fn an_answer_is_read_from_json_that_is_still_being_written() {
        assert_eq!(partial_answer(r#"{"found":tr"#), None);
        assert_eq!(partial_answer(r#"{"found":true,"answer":"#), None);
        assert_eq!(partial_answer(r#"```json
{"found":true,"answer": "It depends on the da"#), Some("It depends on the da".into()));
        assert_eq!(partial_answer(r#"{"answer":"One.\n- Main **20 seats** \"each\"","url":"x"}"#), Some("One.\n- Main **20 seats** \"each\"".into()));
        // An escape not yet whole is not shown.
        assert_eq!(partial_answer(r#"{"answer":"A\"#), Some("A".into()));
        assert_eq!(partial_answer(r#"{"answer":"A\u00"#), Some("A".into()));
        assert_eq!(partial_answer(r#"{"answer":"\u00e9t\u00e9"#), Some("été".into()));
        assert_eq!(partial_answer(r#"{"found":false,"answer":null,"url":null}"#), None);
    }

    /// Streams the answer in pieces, as a model does.
    struct Streaming(Vec<&'static str>);

    impl Model for Streaming {
        fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
            panic!("a search is streamed")
        }
        fn complete_streaming(&self, _request: ModelRequest, on_text: &mut dyn FnMut(&str)) -> Result<ModelResponse, Error> {
            let mut so_far = String::new();
            for piece in &self.0 {
                so_far.push_str(piece);
                on_text(&so_far);
            }
            Ok(ModelResponse { content: so_far, ..Default::default() })
        }
        fn name(&self) -> &str {
            "streaming"
        }
    }

    #[test]
    fn the_answer_is_shown_as_it_grows_before_its_lines_are_quoted() {
        let model = Streaming(vec![r#"{"found":true,"#, r#""answer":"It depends"#, r#" on the **day**.\n- Ma"#, r#"in 20 seats","url":"https://library.example/visit/rooms.html","#, r#""source":["20 seats (44 chairs)"]}"#]);
        let mut shown: Vec<String> = Vec::new();
        let online = draft_online(&model, "the reading rooms", &mut |answer| shown.push(answer.to_string())).unwrap();
        assert_eq!(shown, ["It depends", "It depends on the **day**.\n- Ma", "It depends on the **day**.\n- Main 20 seats"]);
        assert_eq!(online.draft.unwrap().answer, "It depends on the **day**.\n- Main 20 seats");
    }

    #[test]
    fn an_answer_is_complete_when_the_decision_model_says_it_says_what_its_lines_say() {
        let draft = Draft {
            answer: "It depends on the day.\n- Main **20 seats (44 chairs)**\n- East **25 seats (55 chairs)**".into(),
            source: vec!["Main branch".into(), "East branch".into(), "20 seats (44 chairs)".into(), "25 seats (55 chairs)".into()],
            ..Default::default()
        };
        let sure = crate::testing::Sure::of(&[("complete", 0.95)]);
        let unsure = crate::testing::Sure::of(&[("complete", 0.1)]);
        assert!(is_complete(Some(&*sure), "the seats", &draft));
        assert!(!is_complete(Some(&*unsure), "the seats", &draft));
        // Nothing to ask: the answer is written again.
        assert!(!is_complete(None, "the seats", &draft));
    }

    #[test]
    fn marks_go_and_rows_split_into_cells() {
        assert_eq!(strip_marks("**20 kg**[1] and [note] [12]"), "20 kg and [note] ");
        assert_eq!(lines_of(&["| | Main branch | East branch |".into(), " Main  branch ".into(), "A sentence, plain.".into()]), vec!["Main branch", "East branch", "A sentence, plain."]);
        assert_eq!(lines_of(&["## Seats per branch".into(), "- 20 seats (44 chairs)".into(), "> A quote".into(), "-5% off".into()]), vec!["Seats per branch", "20 seats (44 chairs)", "A quote", "-5% off"]);
    }
}
