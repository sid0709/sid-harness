//! Searches written for a request the run has decided to search for.
//!
//! The web search used to be asked the request as the person worded it. A request that describes what
//! it wants through several clues is worded as no page is: a page names the thing and its figures, and
//! neither the request's own words nor a quoted paraphrase of them match one. So, once a run is to begin
//! with a search engine (the sheet took the request for a search, `intake.rs`), a model reads the request,
//! splits it into its clues and writes a few searches of different angles (`plan`). A web search is asked
//! each of them (`search_online`); and when what is wanted must be identified from several clues, a
//! second reading names the candidates the pages point to, each with the search that checks it
//! (`candidates`). What comes back goes to the run as pages and leads, to be checked on the pages
//! themselves: a search's own words are never the answer (`lookup.rs` keeps that rule for a fact).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::lookup::tidy;
use crate::model::{clip_text, parse_json};
use crate::ports::{Error, ErrorKind, Hit, Message, Model, ModelRequest, Role, Usage};
use crate::prompt::render;

const PLAN_TEMPLATE: &str = include_str!("prompts/queries.md");
const CANDIDATES_TEMPLATE: &str = include_str!("prompts/candidates.md");
const SEARCH_TEMPLATE: &str = include_str!("prompts/search-query.md");

/// The most searches a plan holds: enough to come at a request from different sides, few enough
/// to be asked together in the time of one.
pub const MAX_QUERIES: usize = 4;
/// The most candidates one reading names, each with a search of its own.
pub const MAX_CANDIDATES: usize = 3;
const MAX_CLUES: usize = 8;
/// The longest a search is, in characters: a search engine takes no more than a few words to heart.
const MAX_QUERY_CHARS: usize = crate::TEXT_CHARS;
const MAX_CLUE_CHARS: usize = crate::TEXT_CHARS;
const MAX_WHY_CHARS: usize = crate::TEXT_CHARS;
/// The most characters of a search's own summary kept.
const MAX_SUMMARY_CHARS: usize = crate::TEXT_CHARS;

/// The searches for a request, with the clues they were written from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// The separate facts the request gives, the most searchable first.
    pub clues: Vec<String>,
    /// Whether what is wanted must be identified from several clues, so that what a search turns up
    /// has to be checked against the others (`candidates`).
    pub investigation: bool,
    /// The searches, the best first.
    pub queries: Vec<String>,
    pub usage: Usage,
}

#[derive(Deserialize)]
struct RawPlan {
    #[serde(default)]
    clues: Vec<String>,
    #[serde(default)]
    investigation: bool,
    #[serde(default)]
    queries: Vec<String>,
}

/// Asks the model for the searches of a request. `done_when` is what the sheet says the answer must
/// give, empty when it says nothing.
pub fn plan(model: &dyn Model, request: &str, done_when: &str) -> Result<Plan, Error> {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("request", request.trim().to_string());
    values.insert("done_when", done_when.trim().to_string());
    let response = model.complete(ModelRequest {
        messages: vec![Message { role: Role::User, text: render(PLAN_TEMPLATE, &values), images: vec![], cache: false }],
        schema_name: "search_plan".to_string(),
        schema: plan_schema(),
    })?;
    let raw: RawPlan = parse_json(&response.content).map_err(|why| Error::new(ErrorKind::Server, format!("the searches could not be read: {why}")))?;
    Ok(Plan {
        clues: short_lines(raw.clues, MAX_CLUES, MAX_CLUE_CHARS),
        investigation: raw.investigation,
        queries: clean_queries(raw.queries, request),
        usage: response.usage,
    })
}

/// The clues come first so that the model writes them before the searches that lean on them, and
/// the judgement of whether it is an investigation after them.
fn plan_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["clues", "investigation", "queries"],
        "properties": {
            "clues": {"type": "array", "items": {"type": "string"}},
            "investigation": {"type": "boolean"},
            "queries": {"type": "array", "items": {"type": "string"}}
        }
    })
}

/// One candidate the pages point to, and the search that would check it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Candidate {
    pub name: String,
    /// Which of the facts it seems to fit, and where it was seen.
    pub why: String,
    pub query: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Candidates {
    pub list: Vec<Candidate>,
    pub usage: Usage,
}

#[derive(Deserialize)]
struct RawCandidates {
    #[serde(default)]
    candidates: Vec<RawCandidate>,
}

#[derive(Deserialize)]
struct RawCandidate {
    #[serde(default)]
    name: String,
    #[serde(default)]
    why: String,
    #[serde(default)]
    query: String,
}

/// Asks the model which candidates the leads (what the searches turned up: their summaries and the
/// titles of the pages) point to, each with the search that would check it against the clues it is
/// not yet known to fit. It names only what a lead names.
pub fn candidates(model: &dyn Model, request: &str, clues: &[String], leads: &str) -> Result<Candidates, Error> {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("request", request.trim().to_string());
    values.insert("clues", clues.iter().map(|clue| format!("- {}", clue.trim())).collect::<Vec<_>>().join("\n"));
    values.insert("leads", leads.trim().to_string());
    let response = model.complete(ModelRequest {
        messages: vec![Message { role: Role::User, text: render(CANDIDATES_TEMPLATE, &values), images: vec![], cache: false }],
        schema_name: "search_candidates".to_string(),
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["candidates"],
            "properties": {
                "candidates": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["name", "why", "query"],
                        "properties": {"name": {"type": "string"}, "why": {"type": "string"}, "query": {"type": "string"}}
                    }
                }
            }
        }),
    })?;
    let raw: RawCandidates = parse_json(&response.content).map_err(|why| Error::new(ErrorKind::Server, format!("the candidates could not be read: {why}")))?;
    Ok(Candidates { list: clean_candidates(raw.candidates), usage: response.usage })
}

fn clean_candidates(raw: Vec<RawCandidate>) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for item in raw {
        let name = squeezed(&item.name);
        let query = clean_query(&item.query);
        // A candidate with no search cannot be checked, and one named twice is checked once.
        if name.is_empty() || query.is_empty() || out.iter().any(|kept| kept.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        out.push(Candidate { name: clip_text(&name, MAX_CLUE_CHARS), why: clip_text(&squeezed(&item.why), MAX_WHY_CHARS), query });
        if out.len() == MAX_CANDIDATES {
            break;
        }
    }
    out
}

/// What one search of a model that searches the web brought: its own few lines on what the pages
/// say, and the pages it cited.
#[derive(Clone, Debug, Default)]
pub struct Searched {
    pub summary: String,
    pub hits: Vec<Hit>,
    pub usage: Usage,
}

/// Asks a model that searches the web (Perplexity's Sonar, through OpenRouter, on the key the run
/// already has) for what the pages say of a search, in a few lines, and the pages it cited. Unlike
/// `lookup::draft_online` it does not look for one page that settles a request: it reports what the
/// pages say, which is what a lead is made of.
pub fn search_online(model: &dyn Model, query: &str) -> Result<Searched, Error> {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("query", query.trim().to_string());
    let response = model.complete(ModelRequest {
        messages: vec![Message { role: Role::User, text: render(SEARCH_TEMPLATE, &values), images: vec![], cache: false }],
        // Asked for in words: a model that searches the web takes no schema.
        schema_name: String::new(),
        schema: Value::Null,
    })?;
    Ok(Searched { summary: clip_text(&tidy(&response.content), MAX_SUMMARY_CHARS), hits: response.citations, usage: response.usage })
}

/// The pages of several searches in one list: the best page of each search in turn, then the
/// second of each, and so on, every address once, at most `max`. A list is the pages of one search.
pub fn merge_hits(lists: &[Vec<Hit>], max: usize) -> Vec<Hit> {
    let mut out: Vec<Hit> = Vec::new();
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    for rank in 0..longest {
        for list in lists {
            let Some(hit) = list.get(rank) else { continue };
            if hit.url.trim().is_empty() || out.iter().any(|kept| kept.url == hit.url) {
                continue;
            }
            out.push(hit.clone());
            if out.len() >= max {
                return out;
            }
        }
    }
    out
}

/// What the model wrote as searches, made fit to ask: no quotes round the whole of one, no question
/// mark, no more than a search holds, no repeat, and none that is only the request itself (that is
/// searched already). At most `MAX_QUERIES`, in the order written.
pub fn clean_queries(raw: Vec<String>, request: &str) -> Vec<String> {
    let mut seen = vec![key_of(request)];
    let mut out = Vec::new();
    for query in raw {
        let query = clean_query(&query);
        let key = key_of(&query);
        if query.is_empty() || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(query);
        if out.len() == MAX_QUERIES {
            break;
        }
    }
    out
}

fn clean_query(text: &str) -> String {
    let mut text = squeezed(text);
    // A search wrapped whole in quotes asks for exactly those words, which a paraphrase never has.
    let quote = |c: char| matches!(c, '"' | '“' | '”');
    if text.chars().next().is_some_and(quote) && text.chars().last().is_some_and(quote) && text.chars().filter(|c| quote(*c)).count() == 2 {
        text = squeezed(text.trim_matches(quote));
    }
    let text = text.trim_end_matches('?').trim_end().to_string();
    if text.chars().count() <= MAX_QUERY_CHARS {
        return text;
    }
    // Cut between words.
    let cut: String = text.chars().take(MAX_QUERY_CHARS).collect();
    match cut.rsplit_once(' ') {
        Some((head, _)) => head.to_string(),
        None => cut,
    }
}

/// A search as it is compared with another: its words in lower case, with no quotes.
fn key_of(text: &str) -> String {
    squeezed(text).to_lowercase().replace(['"', '“', '”'], "")
}

fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn short_lines(raw: Vec<String>, max: usize, chars: usize) -> Vec<String> {
    raw.iter().map(|line| squeezed(line)).filter(|line| !line.is_empty()).map(|line| clip_text(&line, chars)).take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ModelResponse;

    /// Answers whatever is asked with one fixed reply, after checking the prompt holds the marker.
    struct Fixed(&'static str);

    impl Model for Fixed {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            assert!(request.messages[0].text.contains("MARKER"), "{}", request.messages[0].text);
            Ok(ModelResponse { content: self.0.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "fixed"
        }
    }

    fn hit(url: &str) -> Hit {
        Hit { title: url.to_string(), url: url.to_string(), ..Default::default() }
    }

    #[test]
    fn searches_are_made_fit_to_ask() {
        let raw = vec![
            "  \"A company that made four deals?\" ".to_string(),
            "a company that made   four deals".to_string(),
            "Four supply deals 2023 \"exact name\"".to_string(),
            String::new(),
            "The request itself".to_string(),
            "x ".repeat(MAX_QUERY_CHARS / 2 + 2),
        ];
        let cleaned = clean_queries(raw, "the request itself");
        // The quotes round the whole and the question mark go; the repeat, the empty one and the request
        // itself are dropped; a quoted name inside a search stays; a long one is cut between words.
        assert_eq!(cleaned[0], "A company that made four deals");
        assert_eq!(cleaned[1], "Four supply deals 2023 \"exact name\"");
        assert!(cleaned[2].chars().count() <= MAX_QUERY_CHARS && cleaned[2].ends_with('x'));
        assert_eq!(cleaned.len(), 3);
        let many: Vec<String> = (0..10).map(|n| format!("search number {n}")).collect();
        assert_eq!(clean_queries(many, "another request").len(), MAX_QUERIES);
    }

    #[test]
    fn a_plan_is_read_from_the_models_object_and_cleaned() {
        let model = Fixed(r#"{"clues":["a firm"," four deals in one year ",""],"investigation":true,"queries":["firm four supply deals announcement","\"firm four supply deals announcement\"","Exact Name year"]}"#);
        let plan = plan(&model, "MARKER find the firm", "the firm is named").unwrap();
        assert!(plan.investigation);
        assert_eq!(plan.clues, vec!["a firm", "four deals in one year"]);
        assert_eq!(plan.queries, vec!["firm four supply deals announcement", "Exact Name year"]);
        assert!(plan_schema().to_string().find("clues").unwrap() < plan_schema().to_string().find("queries").unwrap());
        // The prompt says what is done only when the sheet did.
        let mut values: BTreeMap<&str, String> = BTreeMap::new();
        values.insert("request", "MARKER".to_string());
        let alone = render(PLAN_TEMPLATE, &values);
        assert!(!alone.contains("It is done when") && !alone.contains("{{"), "{alone}");
        values.insert("done_when", "the firm is named".to_string());
        assert!(render(PLAN_TEMPLATE, &values).contains("It is done when: the firm is named"));
    }

    #[test]
    fn a_candidate_with_no_name_or_no_search_is_dropped_and_each_name_is_kept_once() {
        let model = Fixed(
            r#"{"candidates":[
                {"name":"","why":"none","query":"a search"},
                {"name":"Alpha","why":"fits two facts","query":"Alpha 2023 deals?"},
                {"name":"alpha","why":"again","query":"Alpha again"},
                {"name":"Beta","why":"seen in a summary","query":""},
                {"name":"Gamma","why":"fits one","query":"Gamma year"},
                {"name":"Delta","why":"fits one","query":"Delta year"},
                {"name":"Epsilon","why":"fits one","query":"Epsilon year"}]}"#,
        );
        let named = candidates(&model, "MARKER request", &["a clue".to_string()], "a lead").unwrap();
        let names: Vec<&str> = named.list.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Alpha", "Gamma", "Delta"]);
        assert_eq!(named.list[0].query, "Alpha 2023 deals");
        let mut values: BTreeMap<&str, String> = BTreeMap::new();
        values.insert("request", "MARKER".to_string());
        values.insert("leads", "a lead".to_string());
        assert!(!render(CANDIDATES_TEMPLATE, &values).contains("The facts the request gives"), "no clues, no heading");
    }

    #[test]
    fn the_pages_of_several_searches_are_taken_in_turn_each_address_once() {
        let lists = vec![vec![hit("a"), hit("b")], vec![hit("a"), hit("c"), hit("d")], vec![]];
        let urls = |max| merge_hits(&lists, max).into_iter().map(|h| h.url).collect::<Vec<_>>();
        assert_eq!(urls(10), vec!["a", "b", "c", "d"]);
        assert_eq!(urls(3), vec!["a", "b", "c"]);
        assert!(merge_hits(&[], 5).is_empty());
    }

    #[test]
    fn a_search_online_keeps_its_few_lines_without_citation_marks() {
        let model = Fixed("Firm X signed deals[1].\n\nNo more[2]  than that.");
        let searched = search_online(&model, "MARKER query").unwrap();
        assert_eq!(searched.summary, "Firm X signed deals.\nNo more than that.");
        assert!(searched.hits.is_empty());
    }
}
