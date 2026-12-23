//! A web page kept as a file, as a browser knows it before it lays it out: its elements, and how each looks once every rule of
//! its style sheets is taken together. What is made of it is another's work (`docx`).

pub(crate) mod counts;
pub(crate) mod css;
pub(crate) mod look;
mod said;
mod select;
pub(crate) mod tree;
pub(crate) mod value;

use std::collections::HashMap;

use counts::{Counts, Put};
use css::{Css, Set};
use look::{Look, Shown};
use select::{Edge, Selector};
use tree::{At, BODY, PAGE, Sheet, Tree, What};
use value::{Length, Letters, length};

/// How a browser draws a page that says nothing of it.
const BROWSER: &str = "html,body,address,article,aside,blockquote,center,details,dialog,dd,div,dl,dt,fieldset,figcaption,figure,footer,form,h1,h2,h3,h4,h5,h6,\
    header,hgroup,hr,legend,main,menu,nav,ol,p,pre,search,section,summary,ul{display:block}\
    [hidden],area,audio,canvas,datalist,embed,iframe,map,object,param,rp,source,track,video{display:none}\
    body{margin:8px}h1,h2,h3,h4,h5,h6,b,strong,th,optgroup{font-weight:bold}h1{font-size:2em;margin:.67em 0}h2{font-size:1.5em;margin:.83em 0}\
    h3{font-size:1.17em;margin:1em 0}h4{margin:1.33em 0}h5{font-size:.83em;margin:1.67em 0}h6{font-size:.67em;margin:2.33em 0}\
    p,dl,ol,ul,menu,pre{margin:1em 0}blockquote,figure{margin:1em 40px}dd{margin-inline-start:40px}hr{margin:.5em 0;border-top:1px solid gray}\
    ol,ul,menu{padding-inline-start:40px}:is(ol,ul,menu) :is(ol,ul,menu){margin:0}li{display:list-item}ol{list-style-type:decimal}ul,menu{list-style-type:disc}\
    :is(ol,ul,menu) :is(ul,menu){list-style-type:circle}:is(ol,ul,menu) :is(ol,ul,menu) :is(ul,menu){list-style-type:square}\
    i,em,cite,dfn,var,address{font-style:italic}u,ins{text-decoration:underline}s,strike,del{text-decoration:line-through}small{font-size:smaller}big{font-size:larger}\
    sub{vertical-align:sub;font-size:smaller}sup{vertical-align:super;font-size:smaller}mark{background:yellow}center{text-align:center}\
    code,kbd,samp,tt,pre{font-family:monospace;font-size:.8125em}pre code,pre kbd,pre samp,pre tt{font-size:1em}pre,textarea{white-space:pre}\
    a:link{color:#0000ee;text-decoration:underline}q::before{content:\"\u{201C}\"}q::after{content:\"\u{201D}\"}rt::before{content:\"(\"}rt::after{content:\")\"}\
    table{display:table}caption{display:table-caption;text-align:center}thead{display:table-header-group}\
    tbody,tfoot{display:table-row-group}tr{display:table-row}td,th{display:table-cell;padding:1px;vertical-align:middle}th{text-align:center}col,colgroup{display:none}\
    fieldset{margin:0 2px;padding:.35em .75em .625em;border:2px solid gray}";

pub(crate) struct Page<'a> {
    pub(crate) tree: Tree<'a>,
    looks: Vec<Look>,
    /// What a sheet puts before what an element holds, by the element.
    before: HashMap<At, (At, Put)>,
    /// How a sheet draws the mark of an item, and what it says there in place of the usual one.
    marks: HashMap<At, (Look, Option<Put>)>,
    paper: Vec<Set>,
    /// What stands at the edges of every page, by the edge, in the look it has there.
    pub(crate) running: Vec<(String, Look)>,
}

impl<'a> Page<'a> {
    /// Reads a page. `named` gives the words of a style sheet that it names.
    pub(crate) fn read(text: &'a str, named: &dyn Fn(&str) -> Option<String>) -> Self {
        let tree = Tree::of(text);
        let mut browser = Css::default();
        browser.read(BROWSER, "");
        let mut own = Css::default();
        for sheet in &tree.sheets {
            match sheet {
                Sheet::Written { words, media } => own.read(words, media),
                Sheet::Named { name, media } => own.read(&named(name).unwrap_or_default(), media),
            }
        }
        let mut page = Self { looks: Vec::with_capacity(tree.len()), before: HashMap::new(), marks: HashMap::new(), paper: std::mem::take(&mut own.paper), running: Vec::new(), tree };
        page.draw([&browser, &own]);
        let (body, size) = (page.look(BODY).within(), page.look(PAGE).letters.size);
        page.running = own.edges.iter().map(|(edge, sets)| (edge.clone(), body.within().with(&sets.iter().collect::<Vec<_>>(), &body, size))).collect();
        page
    }

    /// Finds how every element looks, one after another: what holds one stands before it.
    fn draw(&mut self, sheets: [&Css; 2]) {
        let start = Look::plain();
        let mut counts = Counts::default();
        let mut put: Vec<(At, Edge, Look, Put)> = Vec::new();
        for at in 0..self.tree.len() {
            let around = self.tree.parent(at).map_or(&start, |parent| &self.looks[parent]).clone();
            let size = if at == PAGE { start.letters.size } else { self.looks[PAGE].letters.size };
            let hints = self.hints(at);
            let written = self.tree.element(at).and_then(|element| element.attribute("style")).map(|style| css::sets(&style)).unwrap_or_default();
            let mut found: Vec<(Rank, &Set)> = Vec::new();
            let mut edges: [Vec<(Rank, &Set)>; 3] = Default::default();
            for (origin, sheet) in sheets.iter().enumerate() {
                for (order, rule) in sheet.rules.iter().enumerate().filter(|(_, rule)| rule.chosen.takes(&self.tree, at)) {
                    let to = rule.chosen.edge.map_or(&mut found, |edge| &mut edges[edge as usize]);
                    to.extend(rule.sets.iter().map(|set| (rank(set, origin * 2, &rule.chosen, order), set)));
                }
            }
            // What an attribute says is weaker than any rule of the page, and its own style is stronger than all of them.
            found.extend(hints.iter().map(|set| ((false, 1, [0; 3], 0), set)));
            found.extend(written.iter().map(|set| ((set.important, 3, [0; 3], 0), set)));
            let found = sorted(found);
            let look = around.within().with(&found, &around, size);
            self.looks.push(look);
            let look = &self.looks[at];
            // What is not shown is not counted.
            let is_counted = found.iter().any(|set| set.name.starts_with("counter-")) && std::iter::successors(Some(at), |up| self.tree.parent(*up)).all(|up| self.looks[up].shown != Shown::None);
            counts.go(&self.tree, at, if is_counted { &found } else { &[] });
            for (edge, said) in [Edge::Before, Edge::After, Edge::Marker].into_iter().zip(edges).filter(|(_, said)| !said.is_empty()) {
                let said = sorted(said);
                let own = look.within().with(&said, look, size);
                if edge == Edge::Marker {
                    let words = own.content.as_deref().and_then(|content| counts.put(content, self.tree.element(at)));
                    self.marks.insert(at, (own, words));
                    continue;
                }
                counts.count(Some(at), &said);
                let words = own.content.as_deref().filter(|_| own.shown != Shown::None && !HOLD_NOTHING.contains(&self.tree.name(at))).and_then(|content| counts.put(content, self.tree.element(at)));
                put.extend(words.filter(|words| !words.words.is_empty() || is_drawn(&own, look)).map(|words| (at, edge, own, words)));
            }
        }
        for (at, edge, look, words) in put {
            let name = if edge == Edge::Before { "::before" } else { "::after" };
            let own = self.tree.put(at, name, words.words.clone());
            let within = look.within();
            self.looks.extend([look, within]);
            if edge == Edge::Before {
                self.before.insert(at, (own, words));
            }
        }
    }

    /// What the attributes of an element say of its look, as pages wrote it before they had style sheets, and still do.
    fn hints(&self, at: At) -> Vec<Set> {
        let Some(element) = self.tree.element(at) else { return Vec::new() };
        let mut out = Vec::new();
        let mut say = |name: &str, value: String| out.push(Set { name: name.into(), value, important: false });
        let said = |name: &str| element.attribute(name).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
        let long = |value: String| if value.parse::<f32>().is_ok() { format!("{value}px") } else { value };
        if let Some(way) = said("dir") {
            say("direction", way.to_ascii_lowercase());
        }
        match element.name.as_str() {
            "font" => {
                const SIZES: [&str; 7] = ["x-small", "small", "medium", "large", "x-large", "xx-large", "3em"];
                if let Some(colour) = said("color") {
                    say("color", colour);
                }
                if let Some(face) = said("face") {
                    say("font-family", face);
                }
                if let Some(size) = said("size").and_then(|size| SIZES.get(size.parse::<usize>().ok()?.checked_sub(1)?)) {
                    say("font-size", (*size).into());
                }
            }
            "table" | "td" | "th" | "tr" | "col" | "thead" | "tbody" | "tfoot" | "hr" | "div" | "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "caption" => {
                let whole = matches!(element.name.as_str(), "table" | "hr");
                match said("align").map(|align| align.to_ascii_lowercase()).as_deref() {
                    Some("center") if whole => say("margin", "0 auto".into()),
                    Some("right") if whole => say("margin-left", "auto".into()),
                    Some(align) if !whole => say("text-align", align.into()),
                    _ => {}
                }
                for (attribute, name) in [("bgcolor", "background-color"), ("valign", "vertical-align")] {
                    if let Some(value) = said(attribute) {
                        say(name, value);
                    }
                }
                if let Some(width) = said("width") {
                    say("width", long(width));
                }
                // The width of a table's lines is that of each of its cells.
                let table = std::iter::successors(Some(at), |up| self.tree.parent(*up)).find(|up| self.tree.name(*up) == "table");
                let of_table = |name: &str| table.and_then(|table| self.tree.element(table)?.attribute(name)).and_then(|value| value.trim().parse::<f32>().ok());
                if matches!(element.name.as_str(), "td" | "th") {
                    if of_table("border").is_some_and(|width| width > 0.) {
                        say("border", "1px solid gray".into());
                    }
                    if let Some(padding) = of_table("cellpadding") {
                        say("padding", format!("{padding}px"));
                    }
                }
            }
            "img" => {
                for name in ["width", "height"] {
                    if let Some(value) = said(name) {
                        say(name, long(value));
                    }
                }
            }
            "ol" | "ul" | "li" => {
                let kind = match said("type").as_deref() {
                    Some("a") => "lower-alpha",
                    Some("A") => "upper-alpha",
                    Some("i") => "lower-roman",
                    Some("I") => "upper-roman",
                    Some("1") => "decimal",
                    Some("disc" | "circle" | "square") => return vec![Set { name: "list-style-type".into(), value: said("type").unwrap_or_default(), important: false }],
                    _ => return out,
                };
                say("list-style-type", kind.into());
            }
            _ => {}
        }
        out
    }

    pub(crate) fn look(&self, at: At) -> &Look {
        &self.looks[at]
    }

    /// What a sheet puts before what the element holds: the element it is in the tree, and its words.
    pub(crate) fn before(&self, at: At) -> Option<&(At, Put)> {
        self.before.get(&at)
    }

    /// How a sheet draws the mark of an item, when it says so, and the words it has for it.
    pub(crate) fn mark(&self, at: At) -> Option<&(Look, Option<Put>)> {
        self.marks.get(&at)
    }

    /// The size of the paper, and its margins as a sheet names them, in points: letter paper with a browser's own margins when
    /// the page does not say.
    pub(crate) fn paper(&self) -> ([f32; 2], [f32; 4]) {
        let mut size = [612., 792.];
        let letters = self.look(PAGE).letters.size;
        let measure = Letters { own: letters, page: letters };
        for set in self.paper.iter().filter(|set| set.name == "size") {
            let low = set.value.to_ascii_lowercase();
            let mut sides = css::words(&low).into_iter().filter_map(|word| length(word, measure)).map(|long| long.of(0.)).filter(|long| *long > 0.);
            if let Some(wide) = sides.next() {
                size = [wide, sides.next().unwrap_or(wide)];
            }
            for word in css::words(&low) {
                match PAPERS.iter().find(|(name, _)| *name == word) {
                    Some((_, paper)) => size = *paper,
                    None if word == "landscape" => size = [size[0].max(size[1]), size[0].min(size[1])],
                    None if word == "portrait" => size = [size[0].min(size[1]), size[0].max(size[1])],
                    None => {}
                }
            }
        }
        let own = Look { margin: [look::Margin::Room(Length::Points(28.8)); 4], ..Look::plain() };
        let said: Vec<&Set> = self.paper.iter().filter(|set| set.name.starts_with("margin")).collect();
        let margins = own.clone().with(&said, &own, letters).margin;
        // A part of the paper is one of its width at the sides and of its height at the ends.
        let margin = |at: usize| if let look::Margin::Room(long) = margins[at] { long.of(size[(at + 1) % 2]).max(0.) } else { 0. };
        (size, std::array::from_fn(margin))
    }

    /// The words an element holds, as they are written.
    pub(crate) fn words(&self, at: At) -> String {
        match self.tree.what(at) {
            What::Words(words) => words.to_string(),
            What::Drawing(_) => String::new(),
            What::Element(_) => self.tree.children(at).iter().map(|at| self.words(*at)).collect(),
        }
    }
}

/// The elements that nothing is put into, for what they show is not theirs to say.
const HOLD_NOTHING: &[&str] = &["area", "br", "col", "hr", "img", "input", "select", "option", "textarea"];

/// Whether something with no words in it is seen all the same: a bar of colour or a line under a title. What is taken out of
/// its place, or stands beside others, is an ornament that a document does without.
fn is_drawn(look: &Look, holder: &Look) -> bool {
    look.shown == Shown::Block && !look.lifted && !matches!(holder.shown, Shown::Row | Shown::Grid) && look.aside.is_none() && (look.height.is_some() && look.ground.is_some() || look.lines.iter().any(Option::is_some))
}

/// The papers that have names, in points.
const PAPERS: &[(&str, [f32; 2])] = &[
    ("letter", [612., 792.]),
    ("legal", [612., 1008.]),
    ("ledger", [792., 1224.]),
    ("tabloid", [792., 1224.]),
    ("a3", [841.9, 1190.55]),
    ("a4", [595.3, 841.9]),
    ("a5", [419.55, 595.3]),
    ("a6", [297.65, 419.55]),
    ("b4", [708.65, 1000.65]),
    ("b5", [498.9, 708.65]),
];

/// By what the stronger of two rules is known: whether it is told to be, whose it is, how closely it is meant, and which came
/// later. A browser's own rule that is told to be the stronger is, which none here is.
type Rank = (bool, usize, [u16; 3], usize);

fn rank(set: &Set, origin: usize, chosen: &Selector, order: usize) -> Rank {
    (set.important, origin, chosen.weight, order)
}

fn sorted(mut said: Vec<(Rank, &Set)>) -> Vec<&Set> {
    said.sort_by_key(|(rank, _)| *rank);
    said.into_iter().map(|(_, set)| set).collect()
}

#[cfg(test)]
#[path = "page/tests/page.rs"]
mod tests;
