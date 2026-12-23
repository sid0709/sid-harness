//! The numbers of a document's lists, counted as Word counts them: the file says how a list counts, and which list and level
//! an item is of, and nowhere what number it has.

use std::collections::{HashMap, HashSet};

use crate::work::{
    markup::{Piece, attribute, xml},
    page::counts::{WORD, spelled},
};

/// How items at one level of a list are marked.
#[derive(Clone)]
struct Level {
    kind: String,
    /// The mark, with the numbers of the levels in it: `%1.%2`.
    words: String,
    start: i32,
}

impl Default for Level {
    fn default() -> Self {
        Self { kind: "decimal".into(), words: String::new(), start: 1 }
    }
}

type Levels = [Level; 9];

/// A list: the sort it is of, how it differs from it, and the numbers its levels begin anew with.
#[derive(Default)]
struct List {
    sort: String,
    own: HashMap<usize, Level>,
    anew: HashMap<usize, i32>,
}

#[derive(Default)]
pub(super) struct Numbers {
    sorts: HashMap<String, Levels>,
    lists: HashMap<String, List>,
    /// The last number of each level, by the sort: lists of one sort go on counting where the one before ended.
    counts: HashMap<String, [Option<i32>; 9]>,
    /// The levels of the lists that have begun anew already.
    begun: HashSet<(String, usize)>,
}

impl Numbers {
    pub(super) fn read(text: &str) -> Self {
        let mut numbers = Self::default();
        // Sorts that are kept as a style: the style each is, and the style that each is taken from.
        let (mut kept, mut taken) = (HashMap::new(), Vec::new());
        let (mut sort, mut list, mut at) = (String::new(), None::<String>, 0);
        for piece in xml(text) {
            let (name, attributes) = match piece {
                Piece::Open { name, attributes, .. } => (name, attributes),
                Piece::Close("num") => {
                    list = None;
                    continue;
                }
                _ => continue,
            };
            let said = |name: &str| attribute(attributes, name).unwrap_or_default().into_owned();
            let number = || said("val").parse::<i32>().unwrap_or(1);
            match name {
                "abstractNum" => {
                    sort = said("abstractNumId");
                    numbers.sorts.insert(sort.clone(), Levels::default());
                }
                "styleLink" => drop(kept.insert(said("val"), sort.clone())),
                "numStyleLink" => taken.push((sort.clone(), said("val"))),
                "num" => {
                    let id = said("numId");
                    numbers.lists.insert(id.clone(), List::default());
                    list = Some(id);
                }
                "abstractNumId" => {
                    if let Some(list) = list.as_ref().and_then(|id| numbers.lists.get_mut(id)) {
                        list.sort = said("val");
                    }
                }
                "lvl" | "lvlOverride" => at = said("ilvl").parse::<usize>().unwrap_or(0).min(8),
                "startOverride" => {
                    if let Some(list) = list.as_ref().and_then(|id| numbers.lists.get_mut(id)) {
                        list.anew.insert(at, number());
                    }
                }
                "start" | "numFmt" | "lvlText" => {
                    let level = match list.as_ref().and_then(|id| numbers.lists.get_mut(id)) {
                        Some(list) => Some(list.own.entry(at).or_default()),
                        None => numbers.sorts.get_mut(&sort).map(|levels| &mut levels[at]),
                    };
                    let Some(level) = level else { continue };
                    match name {
                        "start" => level.start = number(),
                        "numFmt" => level.kind = said("val"),
                        _ => level.words = said("val"),
                    }
                }
                _ => {}
            }
        }
        for (sort, style) in taken {
            if let Some(levels) = kept.get(&style).and_then(|of| numbers.sorts.get(of)).cloned() {
                numbers.sorts.insert(sort, levels);
            }
        }
        numbers
    }

    /// What stands before the next item at this level of a list: its number, or the sign for an item that has none. Nothing
    /// for a paragraph that is in no list, or whose list marks nothing.
    pub(super) fn next(&mut self, id: &str, level: usize) -> Option<String> {
        // The list that is none: it takes a paragraph out of the one its style puts it in.
        if id == "0" {
            return None;
        }
        let level = level.min(8);
        let deep = "  ".repeat(level);
        // A list that the document says nothing of is one all the same.
        let Some((list, sort)) = self.lists.get(id).and_then(|list| Some((list, self.sorts.get(&list.sort)?))) else { return Some(format!("{deep}-")) };
        let of = |at: usize| list.own.get(&at).unwrap_or(&sort[at]);
        let counts = self.counts.entry(list.sort.clone()).or_default();
        let anew = list.anew.get(&level).copied().filter(|_| self.begun.insert((id.to_owned(), level)));
        counts[level] = Some(anew.unwrap_or_else(|| counts[level].map_or(of(level).start, |last| last + 1)));
        counts[level + 1..].fill(None);
        match of(level).kind.as_str() {
            "bullet" => return Some(format!("{deep}-")),
            "none" if of(level).words.is_empty() => return None,
            _ => {}
        }
        let mut words = of(level).words.clone();
        for (at, count) in counts.iter().enumerate() {
            let place = format!("%{}", at + 1);
            if words.contains(&place) {
                words = words.replace(&place, &spelled(count.unwrap_or(of(at).start), way(&of(at).kind)));
            }
        }
        Some(format!("{deep}{}", words.trim())).filter(|words| !words.trim().is_empty())
    }
}

/// How a style sheet calls one of Word's ways of counting.
fn way(kind: &str) -> &'static str {
    let kind = if kind.starts_with("decimalEnclosedCircle") { "decimalEnclosedCircle" } else { kind };
    WORD.iter().find(|(_, word)| *word == kind).map_or(if kind == "none" { "none" } else { "decimal" }, |(name, _)| name)
}
