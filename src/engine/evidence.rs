//! Where the lines an answer was read from are found, among the pages the run saw.
//!
//! A run keeps the map of each page it looked at (`Session::seen_pages`, a bounded ledger), beside the pages it read out of sight
//! and the maps of its tabs. A line the model quotes as its source is searched for in all of them, by the words it shares with
//! a node's words: the search finds the lines that may be the quoted one, with the lines beside them, and no more. Whether such a
//! line says what the quote says is the decision model's to say (`Agent::source_supported`); no word of a page is compared here
//! with a word of the quote to decide that it does. The quote may be written as the page says it, as a line of the map
//! (`clickable "4.7"`), or as a line out of sight in the map (`role "name"`): the words it shares are what is searched.

use std::{borrow::Cow, collections::BTreeSet};

use crate::observe::{Observation, ReadPage, without_fragment};
use crate::page::PageMap;
use crate::session::Session;

/// The pages kept in the ledger of what the run looked at.
pub const MAX_SEEN_PAGES: usize = 80;
/// The results of tools kept for the same lookup. A long job reads one file after another, and its answer quotes them all.
const MAX_TOOL_ANSWERS: usize = 400;
/// The most candidate lines a quote is put to the decision model with.
pub const MAX_CANDIDATES: usize = 3;
/// The share of a quote's words a node must hold to be a candidate for it.
const MIN_SHARE: f64 = 0.34;
/// The most characters of a candidate line, with its neighbours.
const MAX_LINE_CHARS: usize = 320;
/// Where a line too long to be shown whole is cut, before it is cut between two words: after a sentence, or after a value of data.
const ENDS: [&str; 6] = [". ", "? ", "! ", "。", "\",", "},"];

/// A page a quote may be found in.
pub enum Pages<'a> {
    Map(&'a PageMap),
    /// The words of a page read as a document (`ReadPage::text`).
    Words(&'a str),
    /// What a script of the run returned (`Session::script_answers`): no page, and so none the run shows at its end.
    Answer(&'a str),
    /// What a tool of the run returned (`Session::tool_answers`), the words of a file it read among them: no page either.
    Tool(&'a str),
}

/// What gave a line that was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Page,
    Script,
    Tool,
}

/// A page of the run and where it is; for what a tool returned, the tool's title.
pub struct Seen<'a> {
    pub url: String,
    pub pages: Pages<'a>,
    /// Whether it is the page in view.
    pub here: bool,
}

/// A line that may be the one a quote was read from.
#[derive(Clone, Debug, PartialEq)]
pub struct Located {
    pub url: String,
    /// The node the line is on the map of, for a page that was mapped.
    pub node: Option<u32>,
    /// The line, with the lines beside it on the page.
    pub line: String,
    pub here: bool,
    /// Whether it is on a page, or in what a script or a tool returned.
    pub by: By,
    /// The share of the quote's words the line holds.
    pub share: f64,
}

/// The words of a text, lowercase, as a set; the words of a script that writes none apart (Chinese, Japanese) as their pairs of
/// characters, so that a quote in one can still share something with a line.
fn words_of(text: &str) -> BTreeSet<String> {
    let lower = text.to_lowercase();
    let mut out = BTreeSet::new();
    for word in lower.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()) {
        if word.is_ascii() {
            out.insert(word.to_string());
            continue;
        }
        let chars: Vec<char> = word.chars().collect();
        if chars.len() < 2 {
            out.insert(word.to_string());
        } else {
            for pair in chars.windows(2) {
                out.insert(pair.iter().collect());
            }
        }
    }
    out
}

/// The share of the `wanted` words that `have` holds.
fn share_of(wanted: &BTreeSet<String>, have: &BTreeSet<String>) -> f64 {
    if wanted.is_empty() || have.is_empty() {
        return 0.0;
    }
    wanted.intersection(have).count() as f64 / wanted.len() as f64
}

/// The pages of the run a quote is looked for in, the one in view first, then the ledger of pages looked at, the pages read out
/// of sight (the newest first) and the maps of the other tabs; then what the run's scripts and its tools returned (the newest
/// first).
pub fn sources<'a>(s: &'a Session, obs: &'a Observation, page: &'a PageMap) -> Vec<Seen<'a>> {
    let here_url = without_fragment(&obs.url).to_string();
    let mut out = vec![Seen { url: here_url.clone(), pages: Pages::Map(page), here: true }];
    let kept = |read: &'a ReadPage, out: &mut Vec<Seen<'a>>| {
        let url = without_fragment(if read.url.is_empty() { &read.asked } else { &read.url }).to_string();
        if url == here_url && read.page.is_some() {
            return;
        }
        if let Some(page) = &read.page {
            out.push(Seen { url, pages: Pages::Map(page), here: false });
        } else if !read.text.is_empty() {
            out.push(Seen { url, pages: Pages::Words(&read.text), here: false });
        }
    };
    for read in s.read_pages.iter().rev() {
        kept(read, &mut out);
    }
    for read in s.seen_pages.iter().rev() {
        kept(read, &mut out);
    }
    for (number, read) in s.tab_maps.iter().rev() {
        if Some(*number) != obs.tab_here() {
            kept(read, &mut out);
        }
    }
    for read in s.script_answers.iter().rev() {
        out.push(Seen { url: read.url.clone(), pages: Pages::Answer(&read.text), here: false });
    }
    for (title, text) in s.tool_answers.iter().rev() {
        out.push(Seen { url: title.clone(), pages: Pages::Tool(text), here: false });
    }
    out
}

/// A quote as the page says it: a line copied whole from the map loses what the map adds to the page's words, the role and
/// number before them (`heading[61]`) and the place and size after them (`#1 @151,1104 150x31`). A quote of 2026-12-08 kept
/// them, held too few of the page's words to be found, and its "done" was sent back for a source the page holds.
pub fn unmarked(quote: &str) -> String {
    let mut words: Vec<&str> = quote.split_whitespace().collect();
    let n = words.len();
    if n >= 2 && is_place(words[n - 2]) && is_size(words[n - 1]) {
        words.truncate(n - 2);
        if words.last().is_some_and(|last| last.strip_prefix('#').is_some_and(is_number)) {
            words.pop();
        }
    }
    let numbered_role = |word: &str| {
        word.strip_suffix(']').and_then(|rest| rest.split_once('[')).is_some_and(|(role, id)| {
            !role.is_empty() && role.bytes().all(|byte| byte.is_ascii_alphabetic() || byte == b'_') && is_number(id)
        })
    };
    if words.first().is_some_and(|first| numbered_role(first)) {
        words.remove(0);
    }
    words.join(" ")
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The map's place of a line, `@151,1104`.
fn is_place(word: &str) -> bool {
    word.strip_prefix('@').and_then(|rest| rest.split_once(',')).is_some_and(|(x, y)| is_number(x) && is_number(y))
}

/// The map's size of a line, `150x31`.
fn is_size(word: &str) -> bool {
    word.split_once('x').is_some_and(|(width, height)| is_number(width) && is_number(height))
}

/// The lines of a text a quote is looked for in: its own, and a long one in pieces that can be shown whole. What a script or a tool
/// returns is often data on one line, with the line breaks of its texts written in it (`\n`): they are taken for the breaks they are.
/// Of 173 runs up to 2026-12-28 nine quoted such a line rightly and were sent back for a source the page did not hold: only the
/// beginning of the line was shown to the decision model. One of them then went to look for its words in a tab the person had open.
fn lines_of(text: &str) -> Vec<Cow<'_, str>> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if line.chars().count() <= MAX_LINE_CHARS {
            out.push(Cow::Borrowed(line));
        } else if line.starts_with(['{', '[', '"']) {
            out.extend(unescaped(line).lines().flat_map(pieces).map(|piece| Cow::Owned(piece.to_string())));
        } else {
            out.extend(pieces(line).into_iter().map(Cow::Borrowed));
        }
    }
    out
}

/// A line of data as the characters it stands for: what is written in its texts as `\n`, `\"` or `\u00e9` is read as JSON reads it. Data that
/// was cut short, which no reader of JSON takes, is read as far as it goes.
fn unescaped(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut units: Vec<u16> = Vec::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        let read = match c {
            '\\' => match chars.next() {
                Some('n' | 'r') => '\n',
                Some('t') => ' ',
                Some('u') => {
                    let four: String = chars.by_ref().take(4).collect();
                    // A character may be written in two of them: they are read together, once something else follows.
                    units.extend(u16::from_str_radix(&four, 16));
                    continue;
                }
                Some(other) => other,
                None => break,
            },
            c => c,
        };
        out.extend(char::decode_utf16(units.drain(..)).flatten());
        out.push(read);
    }
    out.extend(char::decode_utf16(units).flatten());
    out
}

/// A line in pieces of at most `MAX_LINE_CHARS`, each cut after a sentence or a value (`ENDS`) when one ends in its second half, else
/// between two words, else where it is full.
fn pieces(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line.trim();
    while let Some((full, _)) = rest.char_indices().nth(MAX_LINE_CHARS) {
        let half = rest.char_indices().nth(MAX_LINE_CHARS / 2).map_or(0, |(at, _)| at);
        let after = |end: &str| rest[..full].rfind(end).map(|at| at + end.len()).filter(|at| *at > half);
        let cut = ENDS.iter().filter_map(|end| after(end)).max().or_else(|| after(" ")).unwrap_or(full);
        out.push(rest[..cut].trim_end());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

/// A line with those beside it, which say what it is about, as far as they fit: the line itself is always whole.
fn with_neighbours(lines: &[Cow<'_, str>], at: usize) -> String {
    let (first, last) = (at.saturating_sub(1), (at + 1).min(lines.len() - 1));
    [first..=last, first..=at, at..=last]
        .into_iter()
        .map(|near| lines[near].join(" | "))
        .find(|near| near.chars().count() <= MAX_LINE_CHARS)
        .unwrap_or_else(|| lines[at].to_string())
}

/// The lines of the pages that may be the quote: the nodes (or lines of a document) that hold at least `MIN_SHARE` of its words,
/// the best first and the page in view before another when they are alike, each with the lines beside it. Nothing for a quote with
/// no words. This is a search; what it finds is not taken for an answer.
pub fn locate(quote: &str, seen: &[Seen<'_>]) -> Vec<Located> {
    let wanted = words_of(&crate::page::squeeze(quote));
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<Located> = Vec::new();
    for source in seen {
        match &source.pages {
            Pages::Map(page) => {
                for (at, node) in page.nodes.iter().enumerate() {
                    if node.name.is_empty() && node.value.is_empty() {
                        continue;
                    }
                    let share = share_of(&wanted, &words_of(&format!("{} {}", node.name, node.value)));
                    if share < MIN_SHARE {
                        continue;
                    }
                    let near: Vec<String> = (at.saturating_sub(1)..=(at + 1).min(page.nodes.len() - 1)).map(|k| page.nodes[k].plain_line()).collect();
                    all.push(Located { url: source.url.clone(), node: Some(node.id), line: crate::ask::clip(&near.join(" | "), MAX_LINE_CHARS), here: source.here, by: By::Page, share });
                }
            }
            Pages::Words(text) | Pages::Answer(text) | Pages::Tool(text) => {
                let by = match source.pages {
                    Pages::Answer(_) => By::Script,
                    Pages::Tool(_) => By::Tool,
                    _ => By::Page,
                };
                let lines = lines_of(text);
                for (at, line) in lines.iter().enumerate() {
                    let share = share_of(&wanted, &words_of(line));
                    if share < MIN_SHARE {
                        continue;
                    }
                    all.push(Located { url: source.url.clone(), node: None, line: with_neighbours(&lines, at), here: source.here, by, share });
                }
            }
        }
    }
    all.sort_by(|a, b| b.share.partial_cmp(&a.share).unwrap_or(std::cmp::Ordering::Equal).then(b.here.cmp(&a.here)));
    let mut kept: Vec<Located> = Vec::new();
    for found in all {
        if kept.iter().any(|have| have.url == found.url && have.node == found.node && have.line == found.line) {
            continue;
        }
        kept.push(found);
        if kept.len() == MAX_CANDIDATES {
            break;
        }
    }
    kept
}

impl Session {
    /// Keeps what a tool returned, whole, for the lines of an answer to be looked up in.
    pub(crate) fn keep_tool_answer(&mut self, title: &str, text: &str) {
        self.tool_answers.push((title.to_owned(), text.to_owned()));
        let over = self.tool_answers.len().saturating_sub(MAX_TOOL_ANSWERS);
        self.tool_answers.drain(..over);
    }

    /// Keeps the map of the page this look is of in the ledger of what the run looked at, a page seen again replacing its map, the
    /// newest `MAX_SEEN_PAGES` of them. Nothing for a look with no map.
    pub(crate) fn keep_page_seen(&mut self, obs: &Observation) {
        let Some(page) = obs.page.as_ref() else { return };
        let url = without_fragment(&obs.url).to_string();
        self.seen_pages.retain(|read| without_fragment(&read.url) != url);
        self.seen_pages.push(ReadPage { asked: obs.url.clone(), url: obs.url.clone(), title: obs.title.clone(), page: Some(page.clone()), ..Default::default() });
        let over = self.seen_pages.len().saturating_sub(MAX_SEEN_PAGES);
        self.seen_pages.drain(..over);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::PageNode;

    fn node(id: u32, role: &str, name: &str) -> PageNode {
        PageNode { id, role: role.into(), name: name.into(), ..Default::default() }
    }

    #[test]
    fn a_quote_is_found_by_the_words_it_shares_however_it_is_written() {
        let page = PageMap { nodes: vec![node(1, "heading", "Simple Pancake Stack"), node(2, "text", "Total time: 2 hrs 15 mins"), node(3, "clickable", "4.7"), node(4, "text", "Ratings")] };
        let seen = vec![Seen { url: "https://shop.test/recipe".into(), pages: Pages::Map(&page), here: true }];
        // The words as the page has them.
        let found = locate("Total time: 2 hrs 15 mins", &seen);
        assert_eq!(found[0].node, Some(2));
        assert!(found[0].line.contains("Simple Pancake Stack") && found[0].line.contains("Total time"), "{}", found[0].line);
        // A line as the map writes a node out of sight, which the page's own words do not include.
        let found = locate("clickable \"4.7\"", &seen);
        assert_eq!(found[0].node, Some(3));
        // A quote that shares no word with any line finds nothing.
        assert!(locate("Shipping and returns policy", &seen).is_empty());
        // A line copied whole from the map, with its role and number before it and its place and size after it: two words of
        // the page among six of the map's are too few to find it by, and the page's words alone find it.
        assert!(locate("heading[4] \"Ratings\" @151,1104 150x31", &seen).is_empty());
        let found = locate(&unmarked("heading[4] \"Ratings\" @151,1104 150x31"), &seen);
        assert_eq!(found[0].node, Some(4));
        assert_eq!(unmarked("link \"4.7\" in \"Ratings\" #1 @783,773 344x269"), "link \"4.7\" in \"Ratings\"");
        // What the page itself says stays, a size among its words too.
        assert_eq!(unmarked("A 2560x1600 screen, 16 GB"), "A 2560x1600 screen, 16 GB");
    }

    #[test]
    fn the_page_in_view_comes_before_another_page_that_holds_the_line_as_well() {
        let here = PageMap { nodes: vec![node(1, "text", "Open 9:00 to 17:00")] };
        let other = PageMap { nodes: vec![node(7, "text", "Open 9:00 to 17:00")] };
        let seen = vec![Seen { url: "https://a.test/".into(), pages: Pages::Map(&here), here: true }, Seen { url: "https://b.test/".into(), pages: Pages::Map(&other), here: false }];
        let found = locate("Open 9:00 to 17:00", &seen);
        assert_eq!((found[0].url.as_str(), found[0].here), ("https://a.test/", true));
        assert_eq!(found[1].url, "https://b.test/");
    }

    #[test]
    fn a_document_read_as_words_is_searched_by_its_lines_and_a_script_without_spaces_by_pairs_of_characters() {
        let seen = vec![Seen { url: "https://docs.test/a.pdf".into(), pages: Pages::Words("Annual report\nRevenue grew 12% in 2023\nOutlook"), here: false }];
        let found = locate("Revenue grew 12% in 2023", &seen);
        assert_eq!(found[0].node, None);
        assert!(found[0].line.contains("Annual report") && found[0].line.contains("Outlook"), "{}", found[0].line);
        let page = PageMap { nodes: vec![node(1, "text", "営業時間は午前九時から午後五時まで")] };
        let seen = vec![Seen { url: "https://jp.test/".into(), pages: Pages::Map(&page), here: true }];
        assert_eq!(locate("午前九時から", &seen)[0].node, Some(1));
    }

    /// What a script returned as data is one line, its texts' own lines written in it. The line a quote is from is shown whole, wherever it is.
    #[test]
    fn a_line_deep_in_data_on_one_line_is_found_and_shown() {
        let parts: Vec<String> = (0..400).map(|n| format!("[{:02}:{:02} - {:02}:{:02}] part {n} says \"so\" of layer {}", n / 60, n % 60, n / 60, n % 60 + 1, n * 7)).collect();
        let data = serde_json::json!({"meta": {"title": "A film", "about": "long ".repeat(200)}, "transcript": parts.join("\n")}).to_string();
        assert_eq!(data.lines().count(), 1);
        // Whole, and cut short as a long result is.
        for text in [data.as_str(), &data[..data.len() * 3 / 4]] {
            let seen = vec![Seen { url: "https://film.test".into(), pages: Pages::Answer(text), here: false }];
            let found = locate("part 203 says \"so\" of layer 1421", &seen);
            assert!(found[0].line.contains("[03:23 - 03:24] part 203 says \"so\" of layer 1421"), "{}", found[0].line);
            assert_eq!((found[0].share, found[0].by), (1.0, By::Script));
        }
        assert_eq!(unescaped(r#""C:\\new caf\u00e9 \ud83d\ude00!\tA\nB\"C\"""#), "\"C:\\new café 😀! A\nB\"C\"\"");
    }

    #[test]
    fn a_long_paragraph_is_searched_by_its_sentences_and_a_long_line_beside_a_short_one_does_not_hide_it() {
        let paragraph = (0..60).map(|n| format!("Rule {n} holds for room {}.", n * 3)).collect::<Vec<_>>().join(" ");
        let text = format!("{paragraph}\nOpen until nine\n{paragraph}");
        let seen = vec![Seen { url: "https://docs.test/rules".into(), pages: Pages::Words(&text), here: false }];
        let found = locate("Rule 41 holds for room 123.", &seen);
        assert!(found[0].line.contains("Rule 41 holds for room 123."), "{}", found[0].line);
        assert!(found.iter().all(|found| found.line.chars().count() <= MAX_LINE_CHARS));
        assert!(locate("Open until nine", &seen)[0].line.contains("Open until nine"));
        // A script that writes no spaces is cut where it is full, and nothing of it is lost.
        let unspaced = "営業時間".repeat(300);
        assert_eq!(pieces(&unspaced).concat(), unspaced);
    }

    #[test]
    fn the_ledger_keeps_the_newest_pages_and_one_map_for_a_page_seen_again() {
        let mut s = Session::new(crate::task::Task::new("x"), crate::profile::Profile::default());
        for n in 0..(MAX_SEEN_PAGES + 3) {
            let mut obs = Observation { url: format!("https://p.test/{n}#top"), ..Default::default() };
            obs.page = Some(PageMap { nodes: vec![node(1, "text", &format!("page {n}"))] });
            s.keep_page_seen(&obs);
        }
        assert_eq!(s.seen_pages.len(), MAX_SEEN_PAGES);
        assert!(s.seen_pages[0].url.ends_with("/3#top"));
        let mut again = Observation { url: "https://p.test/5#other".into(), ..Default::default() };
        again.page = Some(PageMap { nodes: vec![node(1, "text", "page five, again")] });
        s.keep_page_seen(&again);
        assert_eq!(s.seen_pages.len(), MAX_SEEN_PAGES);
        assert!(s.seen_pages.last().unwrap().url.ends_with("/5#other"));
    }
}
