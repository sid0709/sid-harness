//! What a connected tool that fails is told to do, and when a run stops asking it.
//!
//! A tool is a shortcut to an end, not the only way to it. What a site's API answers can change from one day to
//! the next, and a tool that worked yesterday may fail today; the end is still what the person asked for, and the
//! site's own pages still lead to it. A tool that fails is told at once what to do (change the call if its answer
//! says what to change, else take the page route to the same end), and a tool that fails the same way twice, or
//! three times, with no answer between, is withdrawn for the run: it is not called again, and the person is not
//! asked about it. A run of 2026-12-08 asked to write a page was answered HTTP 404 five times, asked the person five
//! times to allow the same kind of call, and ended without once opening the page, which would have done it.

use std::collections::BTreeMap;

use super::Tool;
use crate::model::clip_text;

/// A tool that fails this many times with the same words, or this many times whatever the words, with no answer
/// between, is withdrawn. A first failure may be a call to change; the second the same way is the tool.
const SAME_WAY: u32 = 2;
const IN_A_ROW: u32 = 3;
/// How much of a failure tells one cause from another, and how much of it a note repeats.
const CAUSE_CHARS: usize = 160;
const SHOWN_CHARS: usize = 200;

/// What the note of a withdrawn tool allows before the run goes to the page: one search of the web, to learn why the tool failed or how
/// the page does the step. The search goes to a search engine, so its words are the site's and the error's, never the person's.
const LEARN: &str = "If you do not know why it failed, or how the page does the step, one web search for it is allowed first: \
     word it with the site's name and the error's own words only, never a name, a title or a text from the person's pages; \
     read what the results say, then go.";

#[derive(Debug, Default)]
pub(crate) struct ToolHealth {
    /// By tool ID: how it has failed since it last answered.
    failing: BTreeMap<String, Failing>,
    /// By tool ID: what it was withdrawn for.
    withdrawn: BTreeMap<String, Withdrawn>,
    /// Calls of withdrawn tools refused since a call went through: a run that goes on asking is ended (`run::look`).
    pub(crate) refused: u32,
}

#[derive(Debug, Default)]
struct Failing {
    in_a_row: u32,
    same_way: u32,
    cause: String,
}

#[derive(Debug)]
struct Withdrawn {
    /// What tells this failure from others (`cause_of`), and its words as the tool said them, clipped.
    cause: String,
    words: String,
}

impl ToolHealth {
    /// The words a tool was withdrawn for, when it was.
    pub(crate) fn withdrawn_words(&self, id: &str) -> Option<&str> {
        self.withdrawn.get(id).map(|withdrawn| withdrawn.words.as_str())
    }

    /// A tool answered: its failures in a row end.
    pub(crate) fn answered(&mut self, id: &str) {
        self.failing.remove(id);
    }

    /// A tool failed with `text`: what it is told to do next. It is withdrawn when it failed the same way twice or three times
    /// in a row, or failed as a tool of the same site did that is withdrawn already (one cause, two doors: the tools of a
    /// site often write through the same request).
    pub(crate) fn failed(&mut self, tool: &Tool, text: &str, catalog: &[Tool]) -> String {
        let cause = cause_of(text);
        let shared = catalog.iter().any(|other| {
            other.id != tool.id
                && same_site(other, tool)
                && self.withdrawn.get(&other.id).is_some_and(|withdrawn| withdrawn.cause == cause)
        });
        let failing = self.failing.entry(tool.id.clone()).or_default();
        failing.in_a_row += 1;
        if failing.cause == cause {
            failing.same_way += 1;
        } else {
            failing.cause = cause.clone();
            failing.same_way = 1;
        }
        if !(shared || failing.same_way >= SAME_WAY || failing.in_a_row >= IN_A_ROW) {
            return format!(
                "{:?} failed. If its answer says what to change, or to try again, do that once. If it says nothing of the kind, do not call it again: reach the same end by {}; that way does not depend on the tool. {WRITTEN_TWICE}",
                tool.title,
                route(&[tool]),
            );
        }
        self.failing.remove(&tool.id);
        self.withdrawn.insert(tool.id.clone(), Withdrawn { cause: cause.clone(), words: clip_text(&one_line(text), SHOWN_CHARS) });
        let group: Vec<&Tool> = catalog
            .iter()
            .filter(|other| other.id == tool.id || (same_site(other, tool) && self.withdrawn.get(&other.id).is_some_and(|withdrawn| withdrawn.cause == cause)))
            .collect();
        let titles: Vec<String> = group.iter().map(|tool| format!("{:?}", tool.title.trim())).collect();
        let (names, verb) = (titles.join(", "), if group.len() > 1 { "are" } else { "is" });
        format!(
            "{names} failed the same way and {verb} withdrawn for the rest of this run: asking for {} again is refused, and the person is not asked. A tool is a shortcut to the end, not the only way to it (what a site's API answers can change from one day to the next): reach the same end by {}. It is slower and it is still the job: do not stop, and do not hand it to the person, while the page can do it. {WRITTEN_TWICE} {LEARN}",
            if group.len() > 1 { "them" } else { "it" },
            route(&group),
        )
    }

    /// The note for a call of a withdrawn tool that was not made.
    pub(crate) fn refusal(&mut self, tool: &Tool, catalog: &[Tool]) -> String {
        self.refused += 1;
        let words = self.withdrawn_words(&tool.id).unwrap_or_default();
        let group: Vec<&Tool> = catalog.iter().filter(|other| other.id == tool.id || same_site(other, tool)).collect();
        format!(
            "{:?} is withdrawn for this run, because it failed ({words}); the call was not made and the person was not asked. Reach the same end by {}.",
            tool.title,
            route(&group),
        )
    }
}

const WRITTEN_TWICE: &str = "A failure may have left the work half done: look at the destination before you add to it, so that nothing is written twice.";

/// Whether two tools give the pages of a common site.
fn same_site(a: &Tool, b: &Tool) -> bool {
    a.reaches.iter().any(|site| b.reaches.iter().any(|other| other.eq_ignore_ascii_case(site)))
}

/// The way to the same end that a failed tool leaves: the pages of the sites it reaches, or else another way.
fn route(tools: &[&Tool]) -> String {
    let mut sites: Vec<String> = tools.iter().flat_map(|tool| tool.reaches.iter().map(|site| site.to_lowercase())).collect();
    sites.sort_unstable();
    sites.dedup();
    if sites.is_empty() {
        "another way: the pages of the site or service the tool stands for, in the browser, a web search, or another tool".to_string()
    } else {
        format!("the pages of {} in the browser: open the page the tool was for, then click and type in it as a person would", sites.join(" and "))
    }
}

/// A failure told apart from others by its words, without what names one thing (a long token with a digit in it: an ID, a hash).
fn cause_of(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().filter(|word| !(word.len() >= 12 && word.chars().any(|c| c.is_ascii_digit()))).collect();
    clip_text(&words.join(" ").to_lowercase(), CAUSE_CHARS)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resource::ResourceKind;

    fn tool(id: &str, title: &str, sites: &[&str]) -> Tool {
        Tool { id: id.into(), title: title.into(), description: String::new(), kind: ResourceKind::App, reaches: sites.iter().map(|site| site.to_string()).collect() }
    }

    #[test]
    fn what_names_one_thing_does_not_make_two_failures_two_causes() {
        let a = cause_of("Notion has no page 42ffe99a-5d3f-8190-ba4b-e9f54914c8e7 visible to this session");
        let b = cause_of("Notion has no page 0a1b2c3d-1111-4222-8333-444455556666 visible to this session");
        assert_eq!(a, b);
        assert_ne!(cause_of("HTTP 404 for save"), cause_of("HTTP 403 for save"));
    }

    #[test]
    fn a_failure_is_told_once_and_the_same_failure_again_withdraws_the_tool() {
        let catalog = vec![tool("write", "Notes · create a page", &["notion.so"]), tool("read", "Notes · read a page", &["notion.so"])];
        let mut health = ToolHealth::default();
        let first = health.failed(&catalog[0], "answered HTTP 404 for save", &catalog);
        assert!(first.contains("If its answer says what to change, or to try again, do that once"), "{first}");
        assert!(first.contains("the pages of notion.so in the browser"), "{first}");
        assert!(health.withdrawn_words("write").is_none());
        let second = health.failed(&catalog[0], "answered HTTP 404 for save", &catalog);
        assert!(second.contains("is withdrawn for the rest of this run"), "{second}");
        assert!(second.contains("one web search for it is allowed first"), "{second}");
        assert_eq!(health.withdrawn_words("write"), Some("answered HTTP 404 for save"));
        // The tool that reads is not the one that failed.
        assert!(health.withdrawn_words("read").is_none());
    }

    #[test]
    fn different_words_each_time_withdraw_a_tool_only_at_the_third_failure_and_an_answer_starts_the_count_again() {
        let catalog = vec![tool("t", "Tool", &[])];
        let mut health = ToolHealth::default();
        health.failed(&catalog[0], "bad id", &catalog);
        health.failed(&catalog[0], "bad title", &catalog);
        assert!(health.withdrawn_words("t").is_none(), "a call being corrected is not a tool that fails");
        health.answered("t");
        health.failed(&catalog[0], "bad id", &catalog);
        health.failed(&catalog[0], "bad title", &catalog);
        assert!(health.withdrawn_words("t").is_none(), "an answer between ends the count");
        let note = health.failed(&catalog[0], "bad body", &catalog);
        assert!(health.withdrawn_words("t").is_some());
        assert!(note.contains("another way: the pages of the site or service the tool stands for"), "{note}");
    }

    #[test]
    fn a_sibling_of_the_same_site_that_fails_as_a_withdrawn_tool_did_is_withdrawn_at_once() {
        let catalog = vec![
            tool("create", "Notes · create a page", &["notion.so"]),
            tool("insert", "Notes · add to a page", &["notion.so"]),
            tool("other", "Mail · send", &["mail.example"]),
        ];
        let mut health = ToolHealth::default();
        health.failed(&catalog[0], "HTTP 404 for save", &catalog);
        health.failed(&catalog[0], "HTTP 404 for save", &catalog);
        let note = health.failed(&catalog[1], "HTTP 404 for save", &catalog);
        assert!(note.starts_with("\"Notes · create a page\", \"Notes · add to a page\" failed the same way"), "{note}");
        assert!(note.contains("are withdrawn"), "{note}");
        // A tool of another site, failing the same way, is its own.
        let note = health.failed(&catalog[2], "HTTP 404 for save", &catalog);
        assert!(note.contains("If its answer says what to change"), "{note}");
    }

    #[test]
    fn a_refused_call_is_counted_and_says_what_the_tool_failed_with() {
        let catalog = vec![tool("write", "Notes · create a page", &["notion.so"])];
        let mut health = ToolHealth::default();
        health.failed(&catalog[0], "HTTP 404\nfor save", &catalog);
        health.failed(&catalog[0], "HTTP 404\nfor save", &catalog);
        let note = health.refusal(&catalog[0], &catalog);
        assert!(note.contains("failed (HTTP 404 for save)") && note.contains("the person was not asked"), "{note}");
        health.refusal(&catalog[0], &catalog);
        assert_eq!(health.refused, 2);
    }
}
