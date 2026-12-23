//! A Word document: its headers first (a letter's address and the name on a résumé are often kept there), its body, then
//! its notes and footers. The numbers of its lists and the addresses of its links are told with the words, for the file keeps
//! both apart from them.

mod numbers;

use std::collections::HashMap;

use super::super::{
    markup::{Piece, attribute, new_line, tell_address, xml},
    zip::Zip,
};
use numbers::Numbers;

/// How many lines of a cell are still read as one of a table's row.
const LINES: usize = 3;

pub(super) fn words(zip: &Zip) -> Result<String, String> {
    let parts = |start: &str| -> Vec<String> {
        let mut found: Vec<String> = zip.names().filter(|name| name.strip_prefix("word/").is_some_and(|name| name.starts_with(start) && name.ends_with(".xml"))).map(str::to_owned).collect();
        found.sort();
        found
    };
    // What a document does without is not told: one that names no styles has none.
    let of = |name: &str| zip.text(name).unwrap_or_default();
    let (styles, mut numbers) = (Styles::read(&of("word/styles.xml")), Numbers::read(&of("word/numbering.xml")));
    let mut out = String::new();
    // A document with a header for its first page and one for the rest says the same words in both.
    let mut said: Vec<String> = Vec::new();
    for name in parts("header").into_iter().chain(["word/document.xml".to_owned()]).chain(parts("footnotes")).chain(parts("endnotes")).chain(parts("footer")) {
        let links = addresses(&of(&name.replacen("word/", "word/_rels/", 1).replace(".xml", ".xml.rels")));
        let words = part(&zip.text(&name)?, &styles, &mut numbers, &links);
        let words = words.trim();
        if words.is_empty() || said.iter().any(|earlier| earlier == words) {
            continue;
        }
        said.push(words.to_owned());
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(words);
    }
    Ok(out)
}

/// Where the links of a part lead out of the document, by the ids it names them with.
fn addresses(text: &str) -> HashMap<String, String> {
    xml(text)
        .filter_map(|piece| match piece {
            Piece::Open { name: "Relationship", attributes, .. } if attribute(attributes, "TargetMode").is_some_and(|mode| mode == "External") => {
                let is_link = attribute(attributes, "Type")?.ends_with("/hyperlink");
                is_link.then_some((attribute(attributes, "Id")?.into_owned(), attribute(attributes, "Target")?.into_owned()))
            }
            _ => None,
        })
        .collect()
}

/// What the styles of a document say of its paragraphs. Their ids are Word's own, in the language of whoever wrote it, and
/// their names are the same everywhere.
struct Styles(HashMap<String, Style>);

#[derive(Default)]
struct Style {
    heading: Option<usize>,
    list: Option<(String, usize)>,
    based: Option<String>,
}

impl Styles {
    fn read(text: &str) -> Self {
        let mut styles: HashMap<String, Style> = HashMap::new();
        let mut open = String::new();
        for piece in xml(text) {
            let Piece::Open { name, attributes, .. } = piece else { continue };
            let value = || attribute(attributes, "val").unwrap_or_default().into_owned();
            if name == "style" {
                open = attribute(attributes, "styleId").unwrap_or_default().into_owned();
            }
            let style = styles.entry(open.clone()).or_default();
            match name {
                "name" => style.heading = level_named(&value()).or(style.heading),
                "outlineLvl" => style.heading = style.heading.or(level(&value())),
                "basedOn" => style.based = Some(value()),
                "ilvl" => style.list.get_or_insert_default().1 = value().parse().unwrap_or(0),
                "numId" => style.list.get_or_insert_default().0 = value(),
                _ => {}
            }
        }
        Self(styles)
    }

    /// What the style says, or the first of those it is made from that does.
    fn said<T>(&self, id: &str, find: impl Fn(&Style) -> Option<T>) -> Option<T> {
        let first = self.0.get(id);
        std::iter::successors(first, |style| self.0.get(style.based.as_ref()?)).take(12).find_map(find)
    }

    fn heading(&self, id: &str) -> Option<usize> {
        self.said(id, |style| style.heading).or_else(|| level_named(id))
    }
}

/// The level of a heading by the name of its style.
fn level_named(name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    if name == "title" { Some(1) } else { name.strip_prefix("heading")?.trim().parse().ok().filter(|level| *level > 0) }
}

/// The level of a heading by its place in the outline, which counts from none. The last of them is that of the text.
fn level(outline: &str) -> Option<usize> {
    outline.parse::<usize>().ok().filter(|level| *level < 9).map(|level| level + 1)
}

/// What is said of the paragraph that begins.
#[derive(Default)]
struct Setting {
    heading: Option<usize>,
    list: Option<(String, usize)>,
}

#[derive(Default)]
struct Cell {
    words: String,
    /// It holds more than words: headings, a list, a table of its own.
    is_page: bool,
}

/// The words of a part as they are read, and what is open of it.
struct Told<'a> {
    styles: &'a Styles,
    /// The part itself, and the cells that are open in it, one within another.
    cells: Vec<Cell>,
    /// The rows that are open, with the cells they have so far.
    rows: Vec<Vec<Cell>>,
}

impl Told<'_> {
    fn out(&mut self) -> &mut String {
        &mut self.cells.last_mut().expect("the part itself").words
    }

    /// Begins a paragraph as what it is.
    fn begin(&mut self, setting: Setting, numbers: &mut Numbers) {
        let mark = setting.list.and_then(|(list, level)| numbers.next(&list, level));
        let heading = setting.heading.map(|level| "#".repeat(level.clamp(1, 6)));
        let cell = self.cells.last_mut().expect("the part itself");
        if !cell.words.is_empty() && !cell.words.ends_with('\n') {
            return;
        }
        cell.is_page |= mark.is_some() || heading.is_some();
        for start in heading.into_iter().chain(mark) {
            cell.words.push_str(&start);
            cell.words.push(' ');
        }
    }

    fn end_cell(&mut self) {
        if self.cells.len() > 1 {
            let cell = self.cells.pop().unwrap_or_default();
            match self.rows.last_mut() {
                Some(row) => row.push(cell),
                None => self.out().push_str(&cell.words),
            }
        }
    }

    fn end_row(&mut self) {
        let mut cells = self.rows.pop().unwrap_or_default();
        while cells.last().is_some_and(|cell| cell.words.trim().is_empty()) {
            cells.pop();
        }
        // Columns that a page is laid out in are read one after another, and the cells of a table side by side.
        let is_page = cells.len() == 1 || cells.iter().any(|cell| cell.is_page || cell.words.trim().lines().count() > LINES);
        let words: Vec<String> = cells.iter().map(|cell| if is_page { cell.words.trim().to_owned() } else { cell.words.split('\n').map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ") }).collect();
        let holder = self.cells.last_mut().expect("the part itself");
        new_line(&mut holder.words);
        holder.words.push_str(&if is_page { words.into_iter().filter(|words| !words.is_empty()).collect::<Vec<_>>().join("\n") } else { words.join(" | ") });
        new_line(&mut holder.words);
    }
}

/// The words of one part of the document.
fn part(text: &str, styles: &Styles, numbers: &mut Numbers, links: &HashMap<String, String>) -> String {
    let mut told = Told { styles, cells: vec![Cell::default()], rows: Vec::new() };
    let (mut setting, mut is_set, mut words) = (Setting::default(), false, false);
    // What was taken out or stood there before, and a shape's words for old readers of the format, which stand there twice.
    let mut left_out = 0;
    // The links that are open, and the fields, each with its address and where its words begin.
    let mut leads: Vec<(Option<String>, usize)> = Vec::new();
    let mut fields: Vec<(Option<String>, usize)> = Vec::new();
    let mut is_order = false;
    for piece in xml(text) {
        match piece {
            Piece::Open { name: "Fallback" | "del" | "moveFrom" | "pPrChange" | "rPrChange", closed: false, .. } => left_out += 1,
            Piece::Close("Fallback" | "del" | "moveFrom" | "pPrChange" | "rPrChange") => left_out -= 1i32.min(left_out),
            _ if left_out > 0 => {}
            Piece::Words(said) if words => told.out().push_str(&said),
            Piece::Words(said) if is_order => {
                if let Some(field) = fields.last_mut() {
                    field.0 = field.0.take().or_else(|| ordered(&said));
                }
            }
            Piece::Words(_) => {}
            Piece::Open { name, attributes, closed } => {
                let value = || attribute(attributes, "val").unwrap_or_default().into_owned();
                match name {
                    "t" => words = !closed,
                    "instrText" => is_order = !closed,
                    "p" => {
                        new_line(told.out());
                        setting = Setting::default();
                    }
                    "pPr" => is_set = !closed,
                    "pStyle" => {
                        let style = value();
                        setting.heading = told.styles.heading(&style);
                        setting.list = told.styles.said(&style, |style| style.list.clone());
                    }
                    "outlineLvl" => setting.heading = level(&value()).or(setting.heading),
                    "ilvl" => setting.list.get_or_insert_default().1 = value().parse().unwrap_or(0),
                    "numId" => setting.list.get_or_insert_default().0 = value(),
                    // The places tabs lead to are named like the tabs themselves.
                    "tab" | "ptab" if !is_set && told.out().ends_with(|sign: char| !sign.is_whitespace()) => told.out().push('\t'),
                    "noBreakHyphen" => told.out().push('-'),
                    "br" | "cr" => new_line(told.out()),
                    "hyperlink" if !closed => leads.push((attribute(attributes, "id").and_then(|id| links.get(&*id).cloned()), told.out().len())),
                    "fldChar" => match attribute(attributes, "fldCharType").unwrap_or_default().as_ref() {
                        "begin" => fields.push((None, told.out().len())),
                        "separate" => {
                            let from = told.out().len();
                            fields.last_mut().into_iter().for_each(|field| field.1 = from);
                        }
                        _ => told.tell(fields.pop()),
                    },
                    "tr" if !closed => told.rows.push(Vec::new()),
                    "tc" if !closed => told.cells.push(Cell::default()),
                    _ => {}
                }
            }
            Piece::Close(name) => match name {
                "t" => words = false,
                "instrText" => is_order = false,
                "pPr" => {
                    is_set = false;
                    told.begin(std::mem::take(&mut setting), numbers);
                }
                "p" => new_line(told.out()),
                "hyperlink" => told.tell(leads.pop()),
                "tc" => told.end_cell(),
                "tr" => told.end_row(),
                "tbl" => told.cells.last_mut().into_iter().for_each(|cell| cell.is_page = true),
                _ => {}
            },
        }
    }
    // What is open at the end of a file that breaks off is told all the same.
    let open = told.rows.into_iter().flatten().chain(told.cells.drain(1..)).map(|cell| cell.words).collect::<Vec<_>>();
    let mut out = std::mem::take(&mut told.cells[0].words);
    for words in open {
        new_line(&mut out);
        out.push_str(&words);
    }
    out
}

impl Told<'_> {
    /// Says where a link leads, after its words.
    fn tell(&mut self, link: Option<(Option<String>, usize)>) {
        if let Some((Some(address), from)) = link {
            tell_address(self.out(), from, &address);
        }
    }
}

/// The address in what a field is told to do: `HYPERLINK "https://example.com"`. A place in the document (`\l`) is none.
fn ordered(said: &str) -> Option<String> {
    let rest = said.trim().strip_prefix("HYPERLINK")?.trim_start().strip_prefix('"')?;
    rest.split_once('"').map(|(address, _)| address.to_owned())
}

#[cfg(test)]
mod tests;
