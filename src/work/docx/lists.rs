//! The marks and the numbers of lists. Word keeps them apart from the words, so that a list goes on counting when an item is
//! put into it.

use std::collections::HashMap;

use crate::work::page::{
    counts::{Put, WORD, spelled},
    css::quoted,
    tree::{At, Tree},
};

/// What stands before the items of a list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Mark {
    /// The same for each.
    Words(String),
    /// Its number, in the way of counting that Word calls so, with what stands before it and after it.
    Count { kind: &'static str, before: String, after: String },
}

impl Mark {
    /// The mark a style sheet names; none when the items have none.
    pub(super) fn of(name: &str) -> Option<Self> {
        if let Some(words) = quoted(name) {
            return Some(Self::Words(words.trim().to_owned())).filter(|mark| *mark != Self::Words(String::new()));
        }
        let name = name.to_ascii_lowercase();
        Some(match name.as_str() {
            "none" => return None,
            "circle" => Self::Words("◦".into()),
            "square" => Self::Words("▪".into()),
            name => match way(name) {
                Some(kind) => Self::Count { kind, before: String::new(), after: ".".into() },
                None => Self::Words("•".into()),
            },
        })
    }

    /// The mark a page puts before an item with words of its own, and the number in it: a sign, or a number that it counts by
    /// itself. What is more than that is said as words, for no list counts so, and so is a number that is only written there:
    /// whoever reads the document without its marks would miss it.
    pub(super) fn own(put: &Put) -> Option<(Self, Option<i32>)> {
        let words = put.words.trim();
        match &put.number {
            Some(number) => {
                let mark = Self::Count { kind: way(&number.way)?, before: number.before.trim_start().into(), after: number.after.trim_end().into() };
                Some((mark, Some(number.value)))
            }
            None => ((1..=2).contains(&words.chars().count()) && !words.chars().any(char::is_alphanumeric)).then(|| (Self::Words(words.into()), None)),
        }
    }

    pub(super) fn counts(&self) -> bool {
        matches!(self, Self::Count { .. })
    }

    /// As it is read with this number in it.
    pub(super) fn said(&self, number: i32) -> String {
        match self {
            Self::Words(words) => words.clone(),
            Self::Count { kind, before, after } => format!("{before}{}{after}", spelled(number, WORD.iter().find(|(_, word)| word == kind).map_or("decimal", |(name, _)| name))),
        }
    }
}

/// How many sorts of lists a document has at most before lists that are alike share one.
const MOST: usize = 400;

/// How the items of a list are marked.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Sign {
    pub(super) mark: Mark,
    /// It is the first word of the item's first line, and does not stand before the lines.
    pub(super) within: bool,
    /// What its letters are that the item's are not, as Word writes it.
    pub(super) letters: String,
}

/// How Word calls a way of counting that a style sheet names.
fn way(name: &str) -> Option<&'static str> {
    WORD.iter().find(|(known, _)| *known == name).map(|(_, word)| *word)
}

/// A kind of list: how it is marked, how deep the lists are that are so, and the number they begin with.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sort {
    pub(super) sign: Sign,
    pub(super) depth: u8,
    pub(super) start: i32,
}

/// The lists of a document.
#[derive(Default)]
pub(super) struct Lists {
    pub(super) sorts: Vec<Sort>,
    /// Every list, by the place of its sort among them.
    pub(super) lists: Vec<usize>,
    /// The list that the items of each element go on in, and the number of the last of them.
    begun: HashMap<(At, Sign), (usize, i32)>,
}

impl Lists {
    /// The list the item `at` is of, by its place among them. `number` is the one the page counts for it.
    pub(super) fn of(&mut self, tree: &Tree, at: At, sign: Sign, depth: u8, number: Option<i32>) -> usize {
        let depth = depth.min(8);
        let holder = tree.parent(at).unwrap_or(at);
        let counts = sign.mark.counts();
        // The same marks need no list of their own; numbers begin again with each.
        let key = (if counts { holder + 16 } else { usize::from(depth) }, sign.clone());
        let number = number.or_else(|| counted(tree, holder, at)).filter(|_| counts);
        if let Some((list, last)) = self.begun.get_mut(&key).filter(|(_, last)| number.is_none_or(|number| number == *last + 1)) {
            *last += 1;
            return *list;
        }
        let start = if counts { number.unwrap_or(1).max(0) } else { 1 };
        let sort = Sort { sign, depth, start };
        // A reader that knows of no list beginning anew counts on through all of one sort: what counts is a sort for itself.
        let of = self.sorts.iter().position(|known| *known == sort).filter(|_| !counts || self.sorts.len() > MOST).unwrap_or_else(|| {
            self.sorts.push(sort);
            self.sorts.len() - 1
        });
        self.lists.push(of);
        self.begun.insert(key, (self.lists.len() - 1, start));
        self.lists.len() - 1
    }
}

/// The number that an item's own element or that of its list says it has, none when it is the next one.
fn counted(tree: &Tree, list: At, item: At) -> Option<i32> {
    let said = |at: At, name: &str| tree.element(at)?.attribute(name)?.trim().parse::<i32>().ok();
    let items = || tree.beside(item).filter(|at| tree.name(*at) == "li");
    let backwards = tree.element(list).is_some_and(|list| list.has("reversed"));
    said(item, "value").or_else(|| {
        let before = items().take_while(|at| *at != item).count() as i32;
        match (said(list, "start"), backwards) {
            (start, true) => Some(start.unwrap_or(items().count() as i32) - before),
            (Some(start), false) if before == 0 => Some(start),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::page::counts::Number;

    fn sign(name: &str) -> Sign {
        Sign { mark: Mark::of(name).unwrap(), within: false, letters: String::new() }
    }

    /// Every item of a page's lists as the list it is of and its number there, as Word would count it.
    fn told(text: &str, own: &dyn Fn(usize) -> Option<i32>) -> Vec<(usize, i32)> {
        let tree = Tree::of(text);
        let mut lists = Lists::default();
        let mut last: HashMap<usize, i32> = HashMap::new();
        let items: Vec<At> = (0..tree.len()).filter(|at| tree.name(*at) == "li").collect();
        items.iter().enumerate().map(|(place, at)| {
            let list = lists.of(&tree, *at, sign("decimal"), 0, own(place));
            let number = last.get(&list).map_or(lists.sorts[lists.lists[list]].start, |last| last + 1);
            last.insert(list, number);
            (list, number)
        }).collect()
    }

    #[test]
    fn every_list_counts_for_itself_from_the_number_it_says() {
        assert_eq!(told("<ol><li>a<li>b</ol><ol><li>c</ol>", &|_| None), [(0, 1), (0, 2), (1, 1)]);
        assert_eq!(told("<ol start=7><li>a<li>b</ol>", &|_| None), [(0, 7), (0, 8)]);
        assert_eq!(told("<ol><li>a<li value=5>b<li>c</ol>", &|_| None), [(0, 1), (1, 5), (1, 6)]);
        assert_eq!(told("<ol reversed><li>a<li>b<li>c</ol>", &|_| None).iter().map(|(_, number)| *number).collect::<Vec<_>>(), [3, 2, 1]);
        let own = [3, 4, 9];
        assert_eq!(told("<ol><li>a<li>b<li>c</ol>", &|place| Some(own[place])), [(0, 3), (0, 4), (1, 9)], "a page that counts by itself");
    }

    #[test]
    fn the_same_marks_are_one_list_as_deep_as_they_are() {
        let tree = Tree::of("<ul><li>a<ul><li>b</ul></ul><ul><li>c</ul>");
        let items: Vec<At> = (0..tree.len()).filter(|at| tree.name(*at) == "li").collect();
        let mut lists = Lists::default();
        let of: Vec<usize> = [0, 1, 0].iter().zip(&items).map(|(depth, at)| lists.of(&tree, *at, sign("disc"), *depth, None)).collect();
        assert_eq!(of, [0, 1, 0]);
    }

    #[test]
    fn a_mark_is_a_sign_or_one_number_and_nothing_longer() {
        let put = |words: &str, number: Option<Number>| Mark::own(&Put { words: words.into(), number });
        let number = |way: &str| Some(Number { value: 2, way: way.into(), before: "Step ".into(), after: ": ".into() });
        assert_eq!(put("→ ", None), Some((Mark::Words("→".into()), None)));
        assert_eq!(put("Step 2: ", number("decimal")), Some((Mark::Count { kind: "decimal", before: "Step ".into(), after: ":".into() }, Some(2))));
        assert_eq!([put("1.2 ", None), put("7", None), put("a)", None), put("Note: ", None), put("Step 2: ", number("georgian")), put("", None)], [const { None }; 6]);
        assert_eq!([Mark::of("none"), Mark::of("\" \""), Mark::of("\"-\""), Mark::of("tibetan")], [None, None, Some(Mark::Words("-".into())), Some(Mark::Words("•".into()))]);
    }
}
