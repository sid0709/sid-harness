//! The elements of a page, as a browser builds them from its HTML: one that is not closed ends where HTML ends it, and the page
//! has a body whether it says so or not.

use std::borrow::Cow;

use crate::work::markup::{Piece, attribute, decode, whole};

/// An element or words, by their place in the tree. What holds another stands before it.
pub(crate) type At = usize;

/// The page itself, and its body.
pub(crate) const PAGE: At = 0;
pub(crate) const BODY: At = 1;

pub(crate) enum What<'a> {
    Element(Element<'a>),
    Words(Cow<'a, str>),
    /// A drawing written within the page, as the file it would be.
    Drawing(String),
}

pub(crate) struct Element<'a> {
    pub(crate) name: String,
    attributes: &'a str,
    pub(crate) id: Option<String>,
    pub(crate) classes: Vec<String>,
}

impl<'a> Element<'a> {
    fn new(name: String, attributes: &'a str) -> Self {
        let id = attribute(attributes, "id").map(Cow::into_owned).filter(|id| !id.is_empty());
        let classes = attribute(attributes, "class").map(|classes| classes.split_whitespace().map(str::to_owned).collect()).unwrap_or_default();
        Self { name, attributes, id, classes }
    }

    pub(crate) fn attribute(&self, name: &str) -> Option<Cow<'a, str>> {
        attribute(self.attributes, name)
    }

    /// Whether the element has the attribute, with a value or without one (`<input checked>`).
    pub(crate) fn has(&self, name: &str) -> bool {
        self.attribute(name).is_some() || self.attributes.split_whitespace().any(|word| word.eq_ignore_ascii_case(name))
    }
}

struct Node<'a> {
    parent: Option<At>,
    children: Vec<At>,
    what: What<'a>,
}

/// A style sheet of the page: its words, or the name of the file they are in.
#[derive(Debug, PartialEq)]
pub(crate) enum Sheet<'a> {
    Written { words: &'a str, media: String },
    Named { name: String, media: String },
}

pub(crate) struct Tree<'a> {
    nodes: Vec<Node<'a>>,
    pub(crate) sheets: Vec<Sheet<'a>>,
    pub(crate) title: String,
}

/// How deep elements lie in others. What is deeper stands beside its own holder: a browser ends somewhere too, and whoever
/// goes down the tree goes no deeper than this.
const DEEPEST: usize = 160;
/// The elements that hold nothing and are never closed.
const EMPTY: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
/// The elements that end a paragraph left open before them.
const BLOCKS: &[&str] = &[
    "address", "article", "aside", "blockquote", "center", "details", "dialog", "div", "dl", "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2", "h3",
    "h4", "h5", "h6", "header", "hgroup", "hr", "main", "menu", "nav", "ol", "p", "pre", "section", "summary", "table", "ul",
];
const HEADINGS: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6"];
const OF_TABLES: &[&str] = &["table", "caption", "colgroup", "thead", "tbody", "tfoot", "tr", "td", "th"];

/// The open elements that a new one ends, and those it does not reach out of.
fn ends(name: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match name {
        "li" => (&["li"], &["ul", "ol", "menu", "table", "td", "th"]),
        "dt" | "dd" => (&["dt", "dd"], &["dl", "table", "td", "th"]),
        "td" | "th" => (&["td", "th"], &["tr", "table"]),
        "tr" => (&["tr", "caption", "colgroup"], &["table"]),
        "thead" | "tbody" | "tfoot" => (&["thead", "tbody", "tfoot", "tr", "caption", "colgroup"], &["table"]),
        "option" | "optgroup" => (&["option"], &["select"]),
        name if BLOCKS.contains(&name) => (&["p"], &["table", "td", "th", "caption", "button"]),
        _ => (&[], &[]),
    }
}

impl<'a> Tree<'a> {
    pub(crate) fn of(text: &'a str) -> Self {
        let mut tree = Self { nodes: Vec::new(), sheets: Vec::new(), title: String::new() };
        tree.add(None, What::Element(Element::new("html".into(), "")));
        tree.add(Some(PAGE), What::Element(Element::new("body".into(), "")));
        let mut open = vec![BODY];
        let mut pieces = whole(text);
        while let Some(piece) = pieces.next() {
            let holder = open.last().copied();
            match piece {
                Piece::Words(words) => {
                    let words = read(words);
                    // The end of the line that `<pre>` stands on is no line of its words.
                    let begins = holder.is_some_and(|at| tree.nodes[at].children.is_empty() && tree.is(at, &["pre", "textarea"]));
                    tree.add(holder, What::Words(if begins && words.starts_with(['\n', '\r']) { words.trim_start_matches('\r').strip_prefix('\n').unwrap_or(&words).to_owned().into() } else { words }));
                }
                Piece::Close(name) => tree.close(&mut open, &name.to_ascii_lowercase()),
                Piece::Open { name, attributes, closed } => {
                    let name = name.to_ascii_lowercase();
                    match name.as_str() {
                        "html" | "body" => {
                            let at = if name == "html" { PAGE } else { BODY };
                            tree.nodes[at].what = What::Element(Element::new(name, attributes));
                        }
                        "head" | "meta" | "base" => {}
                        "title" => tree.title = decode(pieces.inside("title")).split_whitespace().collect::<Vec<_>>().join(" "),
                        "style" => {
                            let media = attribute(attributes, "media").unwrap_or_default().into_owned();
                            tree.sheets.push(Sheet::Written { words: pieces.inside("style"), media });
                        }
                        "link" => {
                            let is_sheet = attribute(attributes, "rel").is_some_and(|rel| rel.split_whitespace().any(|word| word.eq_ignore_ascii_case("stylesheet")));
                            if let Some(name) = attribute(attributes, "href").filter(|_| is_sheet) {
                                let media = attribute(attributes, "media").unwrap_or_default().into_owned();
                                tree.sheets.push(Sheet::Named { name: name.into_owned(), media });
                            }
                        }
                        "svg" => {
                            let drawn = if closed { "" } else { pieces.inside("svg") };
                            // A drawing in a page need not say what kind of file it is; one that is a file must.
                            let kind = if attribute(attributes, "xmlns").is_some() { "" } else { " xmlns=\"http://www.w3.org/2000/svg\"" };
                            tree.add(holder, What::Drawing(format!("<svg{kind} {attributes}>{drawn}</svg>")));
                        }
                        _ => {
                            tree.end(&mut open, &name);
                            let empty = EMPTY.contains(&name.as_str());
                            let at = tree.add(open.last().copied(), What::Element(Element::new(name, attributes)));
                            if !empty && open.len() < DEEPEST {
                                open.push(at);
                            }
                        }
                    }
                }
            }
        }
        tree
    }

    fn add(&mut self, parent: Option<At>, what: What<'a>) -> At {
        let at = self.nodes.len();
        self.nodes.push(Node { parent, children: Vec::new(), what });
        if let Some(parent) = parent {
            self.nodes[parent].children.push(at);
        }
        at
    }

    /// Puts words that a style sheet writes into an element, before all it holds or after it, as an element of their own:
    /// `::before` or `::after`.
    pub(crate) fn put(&mut self, holder: At, name: &str, words: String) -> At {
        let at = self.add(None, What::Element(Element::new(name.into(), "")));
        self.add(Some(at), What::Words(words.into()));
        self.nodes[at].parent = Some(holder);
        let among = &mut self.nodes[holder].children;
        among.insert(if name == "::before" { 0 } else { among.len() }, at);
        at
    }

    fn is(&self, at: At, names: &[&str]) -> bool {
        self.element(at).is_some_and(|element| names.contains(&element.name.as_str()))
    }

    /// Ends what the new element ends. The body stays open to the end.
    fn end(&self, open: &mut Vec<At>, name: &str) {
        let (ended, within) = ends(name);
        let reach = open.iter().skip(1).rposition(|at| self.is(*at, within)).map_or(1, |at| at + 2);
        if let Some(from) = (reach..open.len()).find(|at| self.is(open[*at], ended)) {
            open.truncate(from);
        }
    }

    fn close(&self, open: &mut Vec<At>, name: &str) {
        let same: &[&str] = if HEADINGS.contains(&name) { HEADINGS } else { &[name] };
        // What is closed in a cell was opened in it.
        let cell = if OF_TABLES.contains(&name) { None } else { open.iter().rposition(|at| self.is(*at, &["td", "th", "caption"])) };
        let from = cell.map_or(1, |cell| cell + 1);
        if let Some(at) = (from..open.len()).rfind(|at| self.is(open[*at], same)) {
            open.truncate(at);
        }
    }

    /// How many elements and words there are.
    pub(crate) fn len(&self) -> usize {
        self.nodes.len()
    }

    pub(crate) fn what(&self, at: At) -> &What<'a> {
        &self.nodes[at].what
    }

    pub(crate) fn element(&self, at: At) -> Option<&Element<'a>> {
        match &self.nodes[at].what {
            What::Element(element) => Some(element),
            _ => None,
        }
    }

    pub(crate) fn name(&self, at: At) -> &str {
        self.element(at).map_or("", |element| &element.name)
    }

    pub(crate) fn parent(&self, at: At) -> Option<At> {
        self.nodes[at].parent
    }

    pub(crate) fn children(&self, at: At) -> &[At] {
        &self.nodes[at].children
    }

    /// The elements beside this one and itself, in order.
    pub(crate) fn beside(&self, at: At) -> impl DoubleEndedIterator<Item = At> {
        let all: &[At] = self.parent(at).map_or(&[], |parent| self.children(parent));
        all.iter().copied().filter(|at| self.element(*at).is_some())
    }
}

/// Words as they are read, a space that no line breaks at still one.
fn read(words: Cow<'_, str>) -> Cow<'_, str> {
    if !words.contains('&') {
        return words;
    }
    let kept = ["&nbsp;", "&#160;", "&#xA0;", "&#xa0;"].iter().fold(words.into_owned(), |words, written| words.replace(written, "\u{A0}"));
    Cow::Owned(decode(&kept).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tree as names with what is in them.
    fn drawn(tree: &Tree, at: At) -> String {
        match tree.what(at) {
            What::Words(words) => words.trim().to_string(),
            What::Drawing(_) => "drawing".into(),
            What::Element(element) => {
                let inside: Vec<String> = tree.children(at).iter().map(|at| drawn(tree, *at)).filter(|child| !child.is_empty()).collect();
                format!("{}({})", element.name, inside.join(" "))
            }
        }
    }

    fn body(text: &str) -> String {
        drawn(&Tree::of(text), BODY)
    }

    #[test]
    fn what_is_not_closed_ends_where_a_browser_ends_it() {
        assert_eq!(body("<p>one<p>two<div>three</div>four"), "body(p(one) p(two) div(three) four)");
        assert_eq!(body("<ul><li>a<ul><li>b<li>c</ul><li>d</ul>"), "body(ul(li(a ul(li(b) li(c))) li(d)))");
        assert_eq!(body("<table><tr><td>a<td>b<tr><td>c</table>x"), "body(table(tr(td(a) td(b)) tr(td(c))) x)");
        assert_eq!(body("<table><caption>t<thead><tr><th>h<tbody><tr><td><p>c</div></table>"), "body(table(caption(t) thead(tr(th(h))) tbody(tr(td(p(c))))))");
        assert_eq!(body("<dl><dt>a<dd>b<dt>c</dl>"), "body(dl(dt(a) dd(b) dt(c)))");
        assert_eq!(body("<h2>one</h3><b>two"), "body(h2(one) b(two))");
        assert_eq!(body("a<br>b<img src=x>c</span>d"), "body(a br() b img() c d)");
    }

    #[test]
    fn a_page_has_its_body_title_sheets_and_drawings_however_it_is_written() {
        let text = "<!DOCTYPE html><html lang=ko><head><title> A &amp;\n B </title><style media=print>p > b{color:red}</style>\
            <link rel=\"stylesheet\" href=\"look.css\"><script>var x = '<p>';</script></head><body class='a b' id=top>\
            <p>x&nbsp;y &lt;z&gt;</p><svg viewBox='0 0 1 1'><path d='M0 0'/></svg></body></html>";
        let tree = Tree::of(text);
        assert_eq!(tree.title, "A & B");
        assert_eq!(tree.element(PAGE).unwrap().attribute("lang").unwrap(), "ko");
        assert_eq!((tree.element(BODY).unwrap().classes.join(" "), tree.element(BODY).unwrap().id.as_deref()), ("a b".into(), Some("top")));
        assert_eq!(drawn(&tree, BODY), "body(p(x\u{A0}y <z>) drawing)");
        assert_eq!(tree.sheets, [Sheet::Written { words: "p > b{color:red}", media: "print".into() }, Sheet::Named { name: "look.css".into(), media: String::new() }]);
        let drawing = (0..tree.len()).find_map(|at| if let What::Drawing(words) = tree.what(at) { Some(words.clone()) } else { None });
        assert_eq!(drawing.unwrap(), "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox='0 0 1 1'><path d='M0 0'/></svg>");
        assert_eq!(body("only words"), "body(only words)");
        for broken in ["<", "<p", "<table><p>", "</p></p>", "<svg>", "<style>", "<li><td>", ""] {
            let _ = body(broken);
        }
    }
}
