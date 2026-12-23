//! A map as it was written for the model, and what of it differs at a later look. A run that stays on a page is not sent the page again: of all
//! the words that the looks of 2026-12-22 and 23 brought, 71 in a hundred were lines of the look before.
//!
//! What differs is told against the one map that stands whole in the history, never against the look before, so that the page is always that
//! map with one list of changes. Nodes are told by their numbers, which the page keeps (`page.js`); were they to begin anew, on a page loaded
//! again, a line that is no longer the same is told as changed, whatever it is now of.

use std::collections::{HashMap, HashSet};

use super::*;

/// How much of the map what differs may take. Past that the map is sent whole.
const MOST_OF_IT: f64 = 0.5;
/// A map shorter than this is sent whole: it is read sooner than what has changed in another.
const SHORT: usize = 1_500;
/// The most characters of a line that only says which one is meant.
const NAMED_BY: usize = 60;

/// A map in words, with what they say of each node.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub text: String,
    /// Its first line: what part of the page is on the screen.
    view: String,
    /// The numbers on the screen, the first and the last in the page's order.
    on_view: Option<(u32, u32)>,
    /// Its lines, in the page's order.
    lines: Vec<Told>,
    /// Every node of the page, listed or not, with what a line of it says.
    page: HashMap<u32, String>,
    /// What it sums up in place of listing it.
    summed_up: Vec<String>,
    /// Whether every node has a number of its own: only then can one be told by it.
    numbered: bool,
}

/// One line of a map.
#[derive(Clone, Debug, PartialEq)]
struct Told {
    /// The nodes it is of, the first of them the one it is known by.
    of: Vec<u32>,
    /// Whether it says all there is to say of its node, and is not a block folded into one line.
    whole: bool,
    /// Words, which have no number to be named by.
    words: bool,
    /// Whether it is of what is on the screen.
    shown: bool,
    /// The nearest thing with a number that the node stands in.
    within: Option<u32>,
    /// The line as it is written, and what it says without where the node stands and that it has the keyboard, which is told apart.
    line: String,
    said: String,
}

impl Written {
    /// `lines`: the nodes each is of, whether it is whole, and its words. `on_view`: the nodes on the screen.
    pub(super) fn new(map: &PageMap, text: String, view: String, lines: Vec<(Vec<u32>, bool, String)>, on_view: Vec<u32>, summed_up: Vec<String>) -> Self {
        let mut open: Vec<(u32, u32)> = Vec::new();
        // For each node its place in the page's order, whether it is words, and what it stands in.
        let mut known: HashMap<u32, (usize, bool, Option<u32>)> = HashMap::new();
        for (at, node) in map.nodes.iter().enumerate() {
            while open.last().is_some_and(|(depth, _)| *depth >= node.depth) {
                open.pop();
            }
            known.insert(node.id, (at, node.is_text(), open.last().map(|(_, id)| *id)));
            if !node.is_text() {
                open.push((node.depth, node.id));
            }
        }
        let page: HashMap<u32, String> = map.nodes.iter().map(|node| (node.id, said(node))).collect();
        let place = |id: &u32| known.get(id).map_or(usize::MAX, |(at, ..)| *at);
        let screen: HashSet<u32> = on_view.iter().copied().collect();
        let mut lines: Vec<Told> = lines
            .into_iter()
            .filter_map(|(of, whole, line)| {
                let first = *of.first()?;
                let (_, words, within) = known.get(&first).copied().unwrap_or_default();
                let said = if whole { page.get(&first).cloned().unwrap_or_default() } else { line.trim_start().to_string() };
                Some(Told { shown: of.iter().any(|id| screen.contains(id)), of, whole, words: words && whole, within, line, said })
            })
            .collect();
        lines.sort_by_key(|line| place(&line.of[0]));
        let mut on_view: Vec<u32> = on_view.into_iter().filter(|id| known.get(id).is_some_and(|(_, words, _)| !words)).collect();
        on_view.sort_by_key(place);
        Written { numbered: page.len() == map.nodes.len(), on_view: on_view.first().copied().zip(on_view.last().copied()), text, view, lines, page, summed_up }
    }

    /// The same, written of `page` with some of its nodes left out: they are on the page, and are not told as gone.
    pub fn cut_from(mut self, page: &PageMap) -> Self {
        for node in &page.nodes {
            self.page.entry(node.id).or_insert_with(|| said(node));
        }
        self
    }

    /// What a run that has `base` before it is to be told of this look: the lines that say something else now, those that are new, and what is
    /// gone. None when the map is better sent whole: it is short, most of it differs, or its nodes cannot be told by their numbers.
    pub fn since(&self, base: &Written) -> Option<String> {
        if !self.numbered || !base.numbered || self.text.len() < SHORT {
            return None;
        }
        let whole: HashSet<u32> = base.lines.iter().filter(|line| line.whole).map(|line| line.of[0]).collect();
        let told: HashSet<u32> = base.lines.iter().flat_map(|line| line.of.iter().copied()).collect();
        let mut out = vec![match self.on_view {
            Some((first, last)) => format!("{}, from [{first}] to [{last}]", self.view),
            None => self.view.clone(),
        }];
        // The line before in the page's order, and whether it was a new one, which the next new one follows with no word on where it stands.
        let (mut before, mut in_new): (Option<&Told>, bool) = (None, false);
        for line in &self.lines {
            // A block that was told, whole or as one line, is told by those of its nodes that say something else. One that was one line and is on
            // the screen now is told whole.
            let known = if line.whole && line.shown { whole.contains(&line.of[0]) } else { line.of.iter().all(|id| told.contains(id)) };
            if known {
                out.extend(line.of.iter().filter_map(|id| self.changed(base, *id, line.whole.then_some(line.line.as_str()))));
            } else {
                if !in_new {
                    out.push(before.map_or("at the top:".to_string(), |line| format!("after {}:", cut(&line.said, NAMED_BY))));
                }
                out.push(format!("+ {}", line.line));
            }
            in_new = !known;
            before = Some(line);
        }
        // What was listed then and is not now, for want of room, and says something else.
        let listed: HashSet<u32> = self.lines.iter().flat_map(|line| line.of.iter().copied()).collect();
        let unlisted = base.lines.iter().flat_map(|line| line.of.iter()).filter(|id| !listed.contains(id));
        out.extend(unlisted.filter_map(|id| self.changed(base, *id, None)));
        let gone = self.gone(base);
        if !gone.is_empty() {
            out.push(format!("gone: {}", gone.join(", ")));
        }
        if self.summed_up != base.summed_up && !self.summed_up.is_empty() {
            out.push("not listed:".to_string());
            out.extend(self.summed_up.iter().cloned());
        }
        let out = out.join("\n");
        (out.len() as f64 <= self.text.len() as f64 * MOST_OF_IT).then_some(out)
    }

    /// The line of a node that says something else than in `base`, as it is written now where it has a line of its own.
    fn changed(&self, base: &Written, id: u32, line: Option<&str>) -> Option<String> {
        let (then, now) = (base.page.get(&id)?, self.page.get(&id)?);
        let was = if now.starts_with('"') { format!(" (was {})", cut(then, NAMED_BY)) } else { String::new() };
        (then != now).then(|| format!("~ {}{was}", line.unwrap_or(now).trim_start()))
    }

    /// What `base` told of that the page has no more: numbers, those in a row as one, and words that stood in what is still there.
    fn gone(&self, base: &Written) -> Vec<String> {
        let there = |id: &u32| self.page.contains_key(id);
        let has_a_number = |id: &&u32| base.page.get(id).is_some_and(|said| !said.starts_with('"'));
        let mut told: Vec<(u32, bool)> = base.lines.iter().flat_map(|line| line.of.iter().filter(has_a_number).map(|id| (*id, there(id)))).collect();
        told.sort_unstable();
        told.dedup();
        let mut out = Vec::new();
        for run in told.chunk_by(|(_, one), (_, next)| one == next).filter(|run| !run[0].1) {
            let (first, last) = (run[0].0, run[run.len() - 1].0);
            out.push(if first == last { format!("[{first}]") } else { format!("[{first}]-[{last}]") });
        }
        let words = base.lines.iter().filter(|line| line.words && !there(&line.of[0]) && line.within.as_ref().is_none_or(there));
        out.extend(words.map(|line| cut(&line.said, NAMED_BY)));
        out
    }
}

/// What a line of the node says, but for where it stands and that it has the keyboard.
fn said(node: &PageNode) -> String {
    let states: Vec<String> = node.states.iter().filter(|state| *state != "focused").cloned().collect();
    node.said(&states)
}

/// A line cut to say which one is meant, its quote closed again.
fn cut(said: &str, most: usize) -> String {
    if said.chars().count() <= most {
        return said.to_string();
    }
    let kept: String = said.chars().take(most - 1).collect();
    format!("{}…{}", kept.trim_end(), if kept.matches('"').count() % 2 == 1 { "\"" } else { "" })
}

#[cfg(test)]
mod tests;
