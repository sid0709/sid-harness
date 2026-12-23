//! Which elements a rule of a style sheet is for.

use super::tree::{At, PAGE, Tree};

/// What a rule is for besides the elements themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    /// The words a sheet puts before what the element holds, and after it.
    Before,
    After,
    /// The mark of an item.
    Marker,
}

#[derive(Debug)]
pub(crate) struct Selector {
    /// The parts, the element's own last.
    steps: Vec<Step>,
    pub(crate) edge: Option<Edge>,
    /// By which of two rules the stronger is known: its ids, its classes and their like, its names.
    pub(crate) weight: [u16; 3],
}

#[derive(Debug)]
struct Step {
    joint: Joint,
    /// The element's name; none for any.
    name: Option<String>,
    tests: Vec<Test>,
}

/// How a part stands to the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Joint {
    Within,
    Child,
    Next,
    After,
}

#[derive(Debug)]
enum Test {
    Id(String),
    Class(String),
    Has { name: String, how: char, value: String },
    /// Every `step`th from `from`, counted from one, among those beside it or those of its name.
    Nth { step: i32, from: i32, last: bool, alike: bool },
    Page,
    Empty,
    /// One of these takes it, or none does.
    Any { of: Vec<Selector>, not: bool },
}

impl Selector {
    /// Reads one selector; none when it asks for what is not known here or is never so on paper (`:hover`).
    pub(crate) fn read(text: &str) -> Option<Self> {
        let mut read = Self { steps: Vec::new(), edge: None, weight: [0; 3] };
        let mut rest = text.trim();
        let mut joint = Joint::Within;
        while !rest.is_empty() {
            let mut step = Step { joint, name: None, tests: Vec::new() };
            let from = rest;
            if let Some(after) = rest.strip_prefix('*') {
                rest = after;
            } else if let Some(name) = name(&mut rest) {
                step.name = Some(name.to_ascii_lowercase());
                read.weight[2] += 1;
            }
            while let Some(sign) = rest.chars().next().filter(|sign| "#.[:".contains(*sign)) {
                rest = &rest[1..];
                match sign {
                    '#' => {
                        step.tests.push(Test::Id(name(&mut rest)?));
                        read.weight[0] += 1;
                    }
                    '.' => {
                        step.tests.push(Test::Class(name(&mut rest)?));
                        read.weight[1] += 1;
                    }
                    '[' => {
                        let (inside, after) = rest.split_once(']')?;
                        step.tests.push(has(inside));
                        rest = after;
                        read.weight[1] += 1;
                    }
                    _ => read.state(&mut rest, &mut step.tests)?,
                }
            }
            if from.len() == rest.len() {
                return None;
            }
            read.steps.push(step);
            let after = rest.trim_start();
            let spaced = after.len() < rest.len();
            let sign = after.chars().next();
            joint = match sign {
                Some('>') => Joint::Child,
                Some('+') => Joint::Next,
                Some('~') => Joint::After,
                Some(_) if !spaced => return None,
                _ => Joint::Within,
            };
            rest = if joint == Joint::Within { after } else { after[1..].trim_start() };
            // What stands beside an edge's words has none to stand beside.
            if read.edge.is_some() && !rest.is_empty() {
                return None;
            }
        }
        (!read.steps.is_empty()).then_some(read)
    }

    /// Reads what stands after a colon: a state of the element, or one of its edges.
    fn state(&mut self, rest: &mut &str, tests: &mut Vec<Test>) -> Option<()> {
        *rest = rest.strip_prefix(':').unwrap_or(rest);
        let state = name(rest)?.to_ascii_lowercase();
        let mut asked = "";
        if let Some(inside) = rest.strip_prefix('(') {
            let end = closed(inside)?;
            asked = inside[..end].trim();
            *rest = &inside[end + 1..];
        }
        let nth = |last, alike| {
            let (step, from) = steps(asked)?;
            Some(Test::Nth { step, from, last, alike })
        };
        let one = |last, alike| Test::Nth { step: 0, from: 1, last, alike };
        match state.as_str() {
            "before" | "after" | "marker" => {
                self.edge = Some(match state.as_str() {
                    "before" => Edge::Before,
                    "after" => Edge::After,
                    _ => Edge::Marker,
                });
                self.weight[2] += 1;
                return Some(());
            }
            "first-child" => tests.push(one(false, false)),
            "last-child" => tests.push(one(true, false)),
            "first-of-type" => tests.push(one(false, true)),
            "last-of-type" => tests.push(one(true, true)),
            "only-child" => tests.extend([one(false, false), one(true, false)]),
            "nth-child" => tests.push(nth(false, false)?),
            "nth-last-child" => tests.push(nth(true, false)?),
            "nth-of-type" => tests.push(nth(false, true)?),
            "nth-last-of-type" => tests.push(nth(true, true)?),
            "root" => tests.push(Test::Page),
            "empty" => tests.push(Test::Empty),
            "link" | "any-link" => tests.push(Test::Has { name: "href".into(), how: ' ', value: String::new() }),
            "not" | "is" | "where" => {
                let of: Vec<Selector> = super::css::split(asked, ',').into_iter().filter_map(Selector::read).collect();
                if state != "where" {
                    let most = of.iter().map(|one| one.weight).max().unwrap_or_default();
                    self.weight = std::array::from_fn(|at| self.weight[at] + most[at]);
                }
                tests.push(Test::Any { of, not: state == "not" });
                return Some(());
            }
            _ => return None,
        }
        self.weight[1] += 1;
        Some(())
    }

    pub(crate) fn takes(&self, tree: &Tree, at: At) -> bool {
        self.steps.len().checked_sub(1).is_some_and(|last| self.reaches(tree, last, at))
    }

    fn reaches(&self, tree: &Tree, step: usize, at: At) -> bool {
        if !self.steps[step].fits(tree, at) {
            return false;
        }
        let Some(before) = step.checked_sub(1) else { return true };
        let earlier = || tree.beside(at).take_while(|other| *other != at);
        match self.steps[step].joint {
            Joint::Child => tree.parent(at).is_some_and(|up| self.reaches(tree, before, up)),
            Joint::Within => std::iter::successors(tree.parent(at), |up| tree.parent(*up)).any(|up| self.reaches(tree, before, up)),
            Joint::Next => earlier().last().is_some_and(|other| self.reaches(tree, before, other)),
            Joint::After => earlier().any(|other| self.reaches(tree, before, other)),
        }
    }
}

impl Step {
    fn fits(&self, tree: &Tree, at: At) -> bool {
        let Some(element) = tree.element(at) else { return false };
        self.name.as_ref().is_none_or(|name| *name == element.name)
            && self.tests.iter().all(|test| match test {
                Test::Id(id) => element.id.as_ref() == Some(id),
                Test::Class(class) => element.classes.contains(class),
                Test::Has { name, how: ' ', .. } => element.has(name),
                Test::Has { name, how, value } => element.attribute(name).is_some_and(|there| match how {
                    '^' => there.starts_with(value),
                    '$' => there.ends_with(value),
                    '*' => there.contains(value),
                    '~' => there.split_whitespace().any(|word| word == value),
                    '|' => there.strip_prefix(value.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('-')),
                    _ => there == value.as_str(),
                }),
                Test::Page => at == PAGE,
                Test::Empty => tree.children(at).is_empty(),
                Test::Any { of, not } => of.iter().any(|one| one.takes(tree, at)) != *not,
                Test::Nth { step, from, last, alike } => {
                    let counted = |other: &At| !alike || tree.name(*other) == element.name;
                    let place = if *last { tree.beside(at).rev().filter(counted).position(|other| other == at) } else { tree.beside(at).filter(counted).position(|other| other == at) };
                    let ahead = place.map_or(0, |place| place as i32 + 1) - from;
                    if *step == 0 { ahead == 0 } else { ahead % step == 0 && ahead / step >= 0 }
                }
            })
    }
}

/// The name that starts the text, taken off it; a sign written with `\` before it is that sign.
fn name(rest: &mut &str) -> Option<String> {
    let mut out = String::new();
    let mut signs = rest.char_indices();
    let mut end = rest.len();
    while let Some((at, sign)) = signs.next() {
        match sign {
            '\\' => out.extend(signs.next().map(|(_, sign)| sign)),
            sign if sign.is_alphanumeric() || sign == '-' || sign == '_' || !sign.is_ascii() => out.push(sign),
            _ => {
                end = at;
                break;
            }
        }
    }
    *rest = &rest[end..];
    (!out.is_empty()).then_some(out)
}

/// `type="a"` as it stands between square brackets.
fn has(inside: &str) -> Test {
    let Some((name, value)) = inside.split_once('=') else { return Test::Has { name: inside.trim().to_ascii_lowercase(), how: ' ', value: String::new() } };
    let how = name.chars().last().filter(|sign| "^$*~|".contains(*sign));
    let name = name.trim_end_matches(['^', '$', '*', '~', '|']).trim().to_ascii_lowercase();
    Test::Has { name, how: how.unwrap_or('='), value: value.trim().trim_matches(['"', '\'']).to_owned() }
}

/// Where the bracket that is open at the start of the text is closed.
fn closed(text: &str) -> Option<usize> {
    let mut deep = 0;
    text.char_indices().find_map(|(at, sign)| match sign {
        '(' => {
            deep += 1;
            None
        }
        ')' if deep == 0 => Some(at),
        ')' => {
            deep -= 1;
            None
        }
        _ => None,
    })
}

/// `2n + 1`, `odd`, `even` or a number: every how many, from which.
fn steps(asked: &str) -> Option<(i32, i32)> {
    let asked: String = asked.to_ascii_lowercase().chars().filter(|sign| !sign.is_whitespace()).collect();
    match asked.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let Some((step, from)) = asked.split_once('n') else { return Some((0, asked.parse().ok()?)) };
    let step = match step {
        "" | "+" => 1,
        "-" => -1,
        step => step.parse().ok()?,
    };
    Some((step, if from.is_empty() { 0 } else { from.parse().ok()? }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::page::tree::BODY;

    /// The ids of the elements that a selector takes.
    fn taken(page: &str, selector: &str) -> String {
        let tree = Tree::of(page);
        let Some(selector) = Selector::read(selector) else { return "none is read".into() };
        let ids = (PAGE..tree.len()).filter(|at| tree.element(*at).is_some() && selector.takes(&tree, *at));
        ids.map(|at| tree.element(at).unwrap().id.clone().unwrap_or_else(|| if at == PAGE { "page" } else if at == BODY { "body" } else { "?" }.into())).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_selector_takes_the_elements_a_browser_would() {
        let page = "<div id=a class='x y'><p id=b>1</p><p id=c class=x>2</p><span id=d><b id=e lang=en-US>3</b></span><p id=f></p></div><p id=g title='A b'>4</p>";
        for (selector, ids) in [
            ("p", "b c f g"),
            ("P.x", "c"),
            (".x.y", "a"),
            ("div p", "b c f"),
            ("div > b", ""),
            ("div b", "e"),
            ("#b + p", "c"),
            ("#b ~ p", "c f"),
            ("body>p", "g"),
            ("*", "page body a b c d e f g"),
            (":root", "page"),
            ("p:first-child", "b"),
            ("p:last-child", "f g"),
            ("p:nth-child(2n+1)", "b"),
            ("div :nth-child(even)", "c f"),
            ("p:nth-of-type(3)", "f"),
            ("p:last-of-type", "f g"),
            ("p:not(.x, #g)", "b f"),
            (":is(#a, #g) > *", "b c d f"),
            ("p:empty", "f"),
            ("[title]", "g"),
            ("[title~=b]", "g"),
            ("[lang|=en]", "e"),
            ("p[title^='A']", "g"),
            ("p:hover", "none is read"),
            ("p::first-line", "none is read"),
            ("p,", "none is read"),
            (">", "none is read"),
            ("", "none is read"),
        ] {
            assert_eq!(taken(page, selector), ids, "{selector:?}");
        }
    }

    #[test]
    fn the_stronger_of_two_is_known_and_an_edge_is_told_from_its_element() {
        let read = |text: &str| Selector::read(text).map(|selector| (selector.weight, selector.edge)).unwrap();
        assert_eq!(read("#a .b[c]:first-child d e"), ([1, 3, 2], None));
        assert_eq!(read(":not(#a, b)"), ([1, 0, 0], None));
        assert_eq!(read(":where(#a)"), ([0, 0, 0], None));
        assert_eq!(read("li:before"), ([0, 0, 2], Some(Edge::Before)));
        assert_eq!(read(".md\\:x::after"), ([0, 1, 1], Some(Edge::After)));
        assert!(Selector::read("li::before b").is_none());
        for (asked, steps_of) in [("odd", Some((2, 1))), ("3n - 1", Some((3, -1))), ("-n+3", Some((-1, 3))), ("n", Some((1, 0))), ("4", Some((0, 4))), ("x", None)] {
            assert_eq!(steps(asked), steps_of, "{asked}");
        }
    }
}
