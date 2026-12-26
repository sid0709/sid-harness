//! What a style sheet puts before and after what an element holds (`content`), as words: its own, those of an attribute, and
//! the numbers that a page counts by itself (`counter-increment`).

use super::{
    css::{Set, quoted, split, words},
    tree::{At, Element, Tree},
};

/// The words that are put there.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Put {
    pub(crate) words: String,
    /// The number among them, when there is one alone: so a page numbers its items by itself.
    pub(crate) number: Option<Number>,
}

/// A number that the page counts: the way it is written, by its name in a sheet, and what stands before it and after it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Number {
    pub(crate) value: i32,
    pub(crate) way: String,
    pub(crate) before: String,
    pub(crate) after: String,
}

/// What a page has counted so far, the innermost last.
#[derive(Default)]
pub(super) struct Counts(Vec<Count>);

struct Count {
    name: String,
    value: i32,
    /// What holds the element that began it: it counts as far as that goes.
    within: Option<At>,
}

impl Counts {
    /// Goes on to an element, and counts what is said there. What was begun in something that the element is not in is over.
    pub(super) fn go(&mut self, tree: &Tree, at: At, said: &[&Set]) {
        self.0.retain(|count| count.within.is_none_or(|within| std::iter::successors(tree.parent(at), |up| tree.parent(*up)).any(|up| up == within)));
        self.count(tree.parent(at), said);
    }

    /// Counts what is said of something that stands in `within`.
    pub(super) fn count(&mut self, within: Option<At>, said: &[&Set]) {
        for (property, usual) in [("counter-reset", 0), ("counter-increment", 1), ("counter-set", 0)] {
            let Some(set) = said.iter().rev().find(|set| set.name == property) else { continue };
            for (name, value) in numbers(&set.value, usual) {
                match self.0.iter_mut().rev().find(|count| count.name == name) {
                    Some(known) if property == "counter-increment" => known.value = known.value.saturating_add(value),
                    // One that begins anew beside the one before it takes its place; deeper in, it counts for itself.
                    Some(known) if property == "counter-set" || known.within == within => known.value = value,
                    _ => self.0.push(Count { name, value, within }),
                }
            }
        }
    }

    /// The words of a `content`, none when it puts nothing there.
    pub(super) fn put(&self, content: &str, element: Option<&Element>) -> Option<Put> {
        let mut out = String::new();
        let mut counted: Vec<(usize, i32, String)> = Vec::new();
        for word in words(content) {
            if let Some(said) = quoted(word) {
                out.push_str(&said);
                continue;
            }
            let (kind, inside) = word.strip_suffix(')').and_then(|word| word.split_once('(')).unwrap_or((word, ""));
            let parts = split(inside, ',');
            let way = |at: usize| parts.get(at).map_or("decimal".to_owned(), |way| way.to_ascii_lowercase());
            let values = || self.0.iter().filter(|count| count.name == parts[0]).map(|count| count.value);
            match kind.to_ascii_lowercase().as_str() {
                "none" | "normal" => return None,
                "attr" => out.push_str(&element.and_then(|element| element.attribute(parts[0])).unwrap_or_default()),
                "open-quote" => out.push('\u{201C}'),
                "close-quote" => out.push('\u{201D}'),
                "counter" => {
                    let value = values().last().unwrap_or(0);
                    counted.push((out.len(), value, way(1)));
                    out.push_str(&spelled(value, &way(1)));
                }
                "counters" => {
                    let between = parts.get(1).and_then(|between| quoted(between)).unwrap_or_default();
                    // At the top there is one alone, which is a number as any other.
                    if values().count() == 1 {
                        counted.push((out.len(), values().sum(), way(2)));
                    }
                    out.push_str(&values().map(|value| spelled(value, &way(2))).collect::<Vec<_>>().join(&between));
                }
                // What follows is for whoever hears the page.
                "/" => break,
                // A picture has no words.
                _ => {}
            }
        }
        let number = if let [(at, value, way)] = counted.as_slice() {
            let after = at + spelled(*value, way).len();
            Some(Number { value: *value, way: way.clone(), before: out[..*at].to_owned(), after: out[after..].to_owned() })
        } else {
            None
        };
        Some(Put { words: out, number })
    }
}

/// The names of what is counted, each with its number: `section 2 item`.
fn numbers(text: &str, usual: i32) -> Vec<(String, i32)> {
    let mut out: Vec<(String, i32)> = Vec::new();
    for word in words(text).into_iter().filter(|word| *word != "none") {
        match (word.parse(), out.last_mut()) {
            (Ok(number), Some((_, value))) => *value = number,
            _ => out.push((word.to_owned(), usual)),
        }
    }
    out
}

/// The ways of counting that Word has too: the name of each in a style sheet, and in a Word file.
pub(crate) const WORD: &[(&str, &str)] = &[
    ("decimal", "decimal"),
    ("decimal-leading-zero", "decimalZero"),
    ("lower-alpha", "lowerLetter"),
    ("lower-latin", "lowerLetter"),
    ("upper-alpha", "upperLetter"),
    ("upper-latin", "upperLetter"),
    ("lower-roman", "lowerRoman"),
    ("upper-roman", "upperRoman"),
    ("circled-decimal", "decimalEnclosedCircle"),
    ("hangul", "ganada"),
    ("hangul-consonant", "chosung"),
    ("cjk-decimal", "chineseCounting"),
    ("cjk-ideographic", "chineseCounting"),
    ("simp-chinese-informal", "chineseCounting"),
    ("hiragana-iroha", "iroha"),
    ("katakana-iroha", "iroha"),
    ("katakana", "aiueo"),
    ("hiragana", "aiueo"),
];

/// A number written in the way a sheet names. One that the way has no signs for is written in digits, as a browser does.
pub(crate) fn spelled(value: i32, way: &str) -> String {
    let (kind, large) = way.strip_prefix("upper-").map_or((way.strip_prefix("lower-").unwrap_or(way), false), |kind| (kind, true));
    let words = match kind {
        "none" => String::new(),
        "disc" => "•".into(),
        "circle" => "◦".into(),
        "square" => "▪".into(),
        "decimal-leading-zero" => format!("{value:02}"),
        "hangul" | "hangul-consonant" | "circled-decimal" => {
            let signs = match kind {
                "hangul" => "\u{AC00}\u{B098}\u{B2E4}\u{B77C}\u{B9C8}\u{BC14}\u{C0AC}\u{C544}\u{C790}\u{CC28}\u{CE74}\u{D0C0}\u{D30C}\u{D558}",
                "hangul-consonant" => "\u{3131}\u{3134}\u{3137}\u{3139}\u{3141}\u{3142}\u{3145}\u{3147}\u{3148}\u{314A}\u{314B}\u{314C}\u{314D}\u{314E}",
                _ => "①②③④⑤⑥⑦⑧⑨⑩⑪⑫⑬⑭⑮⑯⑰⑱⑲⑳",
            };
            usize::try_from(value - 1).ok().and_then(|at| signs.chars().nth(at)).map_or(value.to_string(), String::from)
        }
        "alpha" | "latin" if value > 0 => {
            let (mut left, mut signs) = (value as u32, Vec::new());
            while left > 0 {
                left -= 1;
                signs.push(char::from(b'a' + (left % 26) as u8));
                left /= 26;
            }
            signs.iter().rev().collect()
        }
        "roman" if (1..4_000).contains(&value) => {
            const SIGNS: [(i32, &str); 13] = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
            let mut left = value;
            SIGNS.iter().map(|(worth, sign)| {
                let times = left / worth;
                left %= worth;
                sign.repeat(times as usize)
            }).collect()
        }
        _ => value.to_string(),
    };
    if large { words.to_uppercase() } else { words }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(name: &str, value: &str) -> Set {
        Set { name: name.into(), value: value.into(), important: false }
    }

    #[test]
    fn a_page_counts_as_far_as_what_holds_the_beginning_goes() {
        // html 0, body 1, section 2 (h 3 "a" 4, h 5 "b" 6), section 7 (h 8 "c" 9)
        let tree = Tree::of("<section><h2>a</h2><h2>b</h2></section><section><h2>c</h2></section>");
        let (chapter, begin, part) = (said("counter-increment", "chapter"), said("counter-reset", "part"), said("counter-increment", "part"));
        let mut counts = Counts::default();
        let mut told = Vec::new();
        for at in 0..tree.len() {
            let sets: Vec<&Set> = match tree.name(at) {
                "section" => vec![&chapter, &begin],
                "h2" => vec![&part],
                _ => vec![],
            };
            counts.go(&tree, at, &sets);
            if tree.name(at) == "h2" {
                told.push(counts.put("counter(chapter) \".\" counter(part) \" \"", None).unwrap().words);
            }
        }
        assert_eq!(told, ["1.1 ", "1.2 ", "2.1 "]);
        assert_eq!(counts.put("counter(nothing)", None).unwrap().words, "0");
    }

    #[test]
    fn a_list_within_a_list_counts_for_itself_and_both_are_told() {
        let tree = Tree::of("<ol><li>a<ol><li>b</li></ol></li><li>c</li></ol>");
        let (begin, item) = (said("counter-reset", "item"), said("counter-increment", "item"));
        let mut counts = Counts::default();
        let mut told = Vec::new();
        for at in 0..tree.len() {
            let sets: Vec<&Set> = match tree.name(at) {
                "ol" => vec![&begin],
                "li" => vec![&item],
                _ => vec![],
            };
            counts.go(&tree, at, &sets);
            if tree.name(at) == "li" {
                let put = counts.put("counters(item, \".\") \") \"", None).unwrap();
                told.push((put.words, put.number.map(|number| number.value)));
            }
        }
        assert_eq!(told, [("1) ".into(), Some(1)), ("1.1) ".into(), None), ("2) ".into(), Some(2))]);
    }

    #[test]
    fn what_is_put_there_is_its_words_an_attribute_and_one_number_apart() {
        let tree = Tree::of("<td data-label=\"Price &amp; tax\">5");
        let cell = (0..tree.len()).find(|at| tree.name(*at) == "td").unwrap();
        let mut counts = Counts::default();
        counts.count(None, &[&said("counter-reset", "step 3 other")]);
        let put = |content: &str| counts.put(content, tree.element(cell));
        assert_eq!(put("attr(data-label) ': '").unwrap(), Put { words: "Price & tax: ".into(), number: None });
        let number = Number { value: 3, way: "upper-roman".into(), before: "Step ".into(), after: " –".into() };
        assert_eq!(put("\"Step \" counter(step, upper-roman) \" \\2013\"").unwrap(), Put { words: "Step III –".into(), number: Some(number) });
        assert_eq!(put("counter(step) counter(other)").unwrap(), Put { words: "30".into(), number: None }, "two numbers are no item's");
        assert_eq!((put("none"), put("\"\"").unwrap().words, put("url(dot.png)").unwrap().words, put("\"→\" / \"to\"").unwrap().words), (None, String::new(), String::new(), "→".into()));
    }

    #[test]
    fn a_number_is_written_in_the_way_that_is_named() {
        let all = |way: &str, values: &[i32]| values.iter().map(|value| spelled(*value, way)).collect::<Vec<_>>().join(" ");
        assert_eq!(all("lower-alpha", &[1, 26, 27, 52, 703, 0]), "a z aa az aaa 0");
        assert_eq!(all("upper-roman", &[1, 4, 9, 14, 40, 1994, 4000]), "I IV IX XIV XL MCMXCIV 4000");
        assert_eq!((all("decimal-leading-zero", &[7, 12]), all("decimal", &[-2]), all("none", &[1])), ("07 12".into(), "-2".into(), String::new()));
    }
}
