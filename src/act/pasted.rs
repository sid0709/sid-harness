//! A paste found on the page by the harness itself, at the look after it: where it begins and ends among the page's blocks, and
//! whether all of it shows. The browser checks a paste a tenth of a second after it, while the editor is still making its blocks,
//! and said "did not confirm the full insertion" of a paste that had all gone in. The run took the older blocks just above it for
//! a broken paste of its own, and spent eight minutes deleting them (2026-12-10).

use std::collections::HashMap;

use crate::action::{Action, Kind};
use crate::observe::ActionResult;
use crate::page::{PageMap, PageNode, squeeze};

/// The shortest line of a paste that is looked for: a shorter one (a number, a dash) is found anywhere.
const MIN_PIECE_CHARS: usize = 3;
/// The most characters of a block's words a note quotes.
const QUOTE_CHARS: usize = 48;

/// For each paste among `results`, a note on where the page shows it; and a paste the browser could not confirm, that the page
/// shows whole, is a success.
pub(crate) fn check(results: &mut [ActionResult], by_id: &HashMap<String, Action>, page: Option<&PageMap>) -> Vec<String> {
    let Some(page) = page else { return Vec::new() };
    let nodes: Vec<(&PageNode, String)> = page.nodes.iter().map(|node| (node, squeeze(if node.value.is_empty() { &node.name } else { &node.value }))).filter(|(_, words)| !words.is_empty()).collect();
    let mut notes = Vec::new();
    for result in results.iter_mut() {
        let Some(Action { kind: Kind::Paste { text, table, find, .. }, .. }) = by_id.get(&result.id) else { continue };
        // A replacement in place is checked by the browser against the words it replaced.
        if !find.is_empty() {
            continue;
        }
        let pieces = pieces(text, table);
        let found = locate(&pieces, &nodes);
        let (Some(first), Some(last)) = (found.first(), found.last()) else { continue };
        let span = format!("from {} to {}", quote(first), quote(last));
        if found.len() == pieces.len() {
            if !result.ok {
                result.ok = true;
                result.error.clear();
                result.detail = "The page shows all of it: the harness found each of its lines there.".to_string();
            }
            notes.push(format!("Your paste {} shows whole on the page, {span}. The blocks outside that run were on the page before it.", result.id));
        } else {
            notes.push(format!(
                "Of your paste {}, the map shows {} of its {} lines, {span}; the rest is not in it, and may lie below what the map lists: scroll to it before you write any of it again. The blocks outside that run were on the page before it.",
                result.id,
                found.len(),
                pieces.len()
            ));
        }
    }
    notes
}

/// The lines a paste should make, as the page would show their words: Markdown's marks dropped, a table's cells one by one.
fn pieces(text: &str, table: &[Vec<String>]) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |words: &str| {
        let words = squeeze(&plain(words));
        if words.chars().count() >= MIN_PIECE_CHARS {
            out.push(words);
        }
    };
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if line.starts_with('|') {
            if line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                continue;
            }
            line.trim_matches('|').split('|').for_each(&mut add);
        } else {
            add(unmarked(line));
        }
    }
    table.iter().flatten().for_each(|cell| add(cell));
    out
}

/// A line without the mark that makes it a heading, an item, a to-do or a quote. A heading's words are its own, a number too.
fn unmarked(line: &str) -> &str {
    if line.starts_with('#') {
        return line.trim_start_matches('#').trim_start();
    }
    for mark in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "> "] {
        if let Some(rest) = line.strip_prefix(mark) {
            return rest;
        }
    }
    match line.split_once(". ") {
        Some((number, rest)) if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => line,
    }
}

/// Words without Markdown's emphasis and code marks, and a link as its words.
fn plain(words: &str) -> String {
    let mut out = String::new();
    let mut rest = words;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|at| open + at) else { break };
        let Some(end) = rest[close..].find(')').map(|at| close + at) else { break };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "").replace('*', "")
}

/// The blocks that hold the paste's lines, in order: of every place on the page the paste could start, the one where most of them
/// follow each other, the lowest on a tie (an older text with the same headings sits above a new one). A block holds a line when
/// its words have the line's, and are no container of many blocks (a page's whole text).
fn locate<'a>(pieces: &[String], nodes: &[(&'a PageNode, String)]) -> Vec<&'a PageNode> {
    let holds = |words: &str, piece: &str| words.contains(piece) && words.chars().count() <= piece.chars().count() * 3 + 40;
    let mut best: Vec<&PageNode> = Vec::new();
    for start in 0..nodes.len() {
        if !pieces.iter().any(|piece| holds(&nodes[start].1, piece)) {
            continue;
        }
        let (mut found, mut from) = (Vec::new(), start);
        for piece in pieces {
            if let Some(at) = nodes[from..].iter().position(|(_, words)| holds(words, piece)) {
                found.push(nodes[from + at].0);
                from += at;
            }
        }
        if found.len() >= best.len() {
            best = found;
        }
    }
    best
}

/// A block as a note names it: its number and the start of its words.
fn quote(node: &PageNode) -> String {
    let words = if node.value.is_empty() { &node.name } else { &node.value };
    let mut shown: String = words.chars().take(QUOTE_CHARS).collect();
    if words.chars().count() > QUOTE_CHARS {
        shown.push('…');
    }
    format!("{}[{}] {shown:?}", node.role, node.id)
}

#[cfg(test)]
mod tests;
