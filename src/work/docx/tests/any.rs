//! Pages put together by chance, as strange as pages are: each becomes a document that opens, and every word of it is there once.

use super::made;

/// Numbers that look like chance and are the same each time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % most
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

const STYLES: &[&str] = &[
    "", "", "", "display:flex", "display:flex;justify-content:space-between", "display:flex;flex-wrap:wrap;gap:5px", "display:grid;grid-template-columns:1fr 2fr", "display:grid;grid-template-columns:repeat(3,1fr);gap:1em",
    "float:right", "float:left;width:40%", "display:inline-block;width:45%", "display:inline", "display:block", "position:absolute;right:0", "position:absolute;left:0", "display:table", "display:table-cell", "display:list-item",
    "border:1px solid red;padding:9px", "background:#eee", "background:#eee;padding:12px", "border-bottom:2px solid", "margin:2em", "margin:0 auto;width:50%", "max-width:80px", "padding:3px;border-left:4px solid",
    "font-size:0", "font-size:300%", "white-space:pre", "text-align:center", "direction:rtl", "text-indent:-1em", "height:20px", "columns:2", "list-style:none", "list-style:inside", "page-break-before:always", "text-transform:uppercase",
    "width:0", "width:900%", "margin:-20px", "line-height:0", "flex:1", "grid-column:span 9", "vertical-align:super", "break-inside:avoid;border:1px solid",
    "display:contents", "display:inline-flex;justify-content:space-between", "display:inline-table", "display:table-row", "display:table-caption", "display:table-header-group", "position:relative", "margin-left:auto",
    "float:right;width:30%", "float:right;border:1px solid;padding:8px", "white-space:pre-wrap", "display:inline-block;border:1px solid;padding:9px", "display:flex;flex-direction:column",
];
const NAMES: &[&str] = &["div", "div", "p", "span", "b", "a href='#x'", "a href='https://example.org'", "ul", "ol", "li", "li", "table", "tr", "td", "td colspan=2", "th rowspan=2", "tbody", "caption", "h1", "h3", "section", "blockquote", "pre", "dl", "dt", "dd", "button", "label", "fieldset", "center", "font size=7",
    "figure", "figcaption", "details", "summary", "thead", "tfoot", "header", "aside", "sup", "mark", "u", "code", "q", "address", "legend"];

/// Puts elements and words into the page. Every word is a word of its own.
fn fill(chance: &mut Chance, deep: usize, (styles, names): (&[&str], &[&str]), words: &mut usize, out: &mut String) {
    for _ in 0..1 + chance.below(4) {
        match chance.below(8) {
            0..=2 => {
                *words += 1;
                out.push_str(&format!("{}w{words}x{}", chance.one(&["", " ", "\n"]), chance.one(&["", " ", "&nbsp;"])));
            }
            3 => out.push_str(chance.one(&["<br>", "<hr>", "<!-- c -->", "<img src=photo.png>", "<img src=gone.png>", "&amp;", "<input type=checkbox>", "</p>", "</div>"])),
            _ if deep == 0 => {}
            _ => {
                let name = chance.one(names);
                out.push_str(&format!("<{name} style=\"{};{}\">", chance.one(styles), chance.one(styles)));
                fill(chance, deep - 1, (styles, names), words, out);
                // What is left open is closed by what comes after, or never.
                if chance.below(9) > 0 {
                    out.push_str(&format!("</{}>", name.split(' ').next().unwrap()));
                }
            }
        }
    }
}

/// Makes a document of a page by this chance, and gives the numbers of its words as they are read back.
fn read_back(start: u64, of: (&[&str], &[&str])) -> (usize, String, Vec<usize>, String) {
    let (mut words, mut page) = (0, String::from("<style>li::before{content:'+ '}h3::after{content:'';display:block;border-top:1px solid}</style>"));
    fill(&mut Chance(start), 5, of, &mut words, &mut page);
    let said = made(&page).words().to_lowercase();
    // Two that stand without a space between them are read as one.
    let parts = said.split(|sign: char| !sign.is_ascii_alphanumeric()).flat_map(|word| word.split('x'));
    let found = parts.filter_map(|word| word.strip_prefix('w')?.parse().ok()).collect();
    (words, page, found, said)
}

fn starts() -> std::ops::Range<u64> {
    let number = |name: &str, own: u64| std::env::var(name).map_or(own, |number| number.parse().unwrap());
    let from = number("FROM_PAGE", 0);
    from..from + number("PAGES", 300)
}

#[test]
fn no_word_of_any_page_is_lost_or_said_twice() {
    for start in starts() {
        let (words, page, mut found, said) = read_back(start, (STYLES, NAMES));
        found.sort_unstable();
        if let Some(number) = (1..=words).find(|number| found.get(number - 1) != Some(number)) {
            panic!("word {number} of page {start}: {page}\n\nread back: {said}");
        }
    }
}

#[test]
fn words_keep_their_order_where_nothing_takes_them_out_of_it() {
    let keeps = |text: &&&str| !["float", "absolute", "table", "caption", "foot", "td", "th ", "thead", "tr", "tbody"].iter().any(|part| text.contains(part));
    let styles: Vec<&str> = STYLES.iter().filter(keeps).copied().collect();
    let names: Vec<&str> = NAMES.iter().filter(keeps).copied().collect();
    for start in starts() {
        let (words, page, found, said) = read_back(start, (&styles, &names));
        if let Some(number) = (1..=words).find(|number| found.get(number - 1) != Some(number)) {
            panic!("word {number} of page {start}: {page}\n\nread back: {said}");
        }
    }
}

#[test]
fn a_page_that_is_hardly_one_is_a_document_too() {
    let deep = format!("{}deep{}", "<div>".repeat(3_000), "</div>".repeat(3_000));
    let nested = "<table><tr><td>".repeat(60);
    let long = format!("<table>{}</table>", "<tr><td>a<td>b".repeat(3_000));
    for page in ["", "words alone", "<", "<html", "<p", "</p></p>", "&#0;&#xffff;\u{1}\u{b}", "<table></table>", "<table><tr></table>", "<ul></ul>", "<style>p{", "<!--", "<svg", "<td>cell<td>two", "<li>item", &deep, &nested, &long] {
        made(page);
    }
    assert_eq!(made("&#0;a&#x1;b\u{b}c").words(), "a\u{FFFD}bc".replace('\u{FFFD}', ""));
    assert_eq!(made(&deep).words(), "deep");
}
