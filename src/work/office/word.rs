//! A Word document: its headers first (a letter's address and the name on a résumé are often kept there), its body, then
//! its notes and footers. The numbers of its lists and the addresses of its links are told with the words, for the file keeps
//! both apart from them.

mod numbers;

use std::collections::HashMap;

use super::{
    super::{
        markup::{Piece, attribute, new_line, tell_address, xml},
        zip::Zip,
    },
    told::Told,
};
use numbers::Numbers;

pub(super) fn words(zip: &Zip) -> Result<String, String> {
    let main = super::main_part(zip).ok_or("The file has no text in it.")?;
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
    for name in parts("header").into_iter().chain([main]).chain(parts("footnotes")).chain(parts("endnotes")).chain(parts("footer")) {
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

/// Begins a paragraph as what it is.
fn begin(told: &mut Told, setting: Setting, numbers: &mut Numbers) {
    let mark = setting.list.and_then(|(list, level)| numbers.next(&list, level));
    let heading = setting.heading.map(|level| "#".repeat(level.clamp(1, 6)));
    let cell = told.cell();
    if !cell.words.is_empty() && !cell.words.ends_with('\n') {
        return;
    }
    cell.is_page |= mark.is_some() || heading.is_some();
    for start in heading.into_iter().chain(mark) {
        cell.words.push_str(&start);
        cell.words.push(' ');
    }
}

/// Says where a link leads, after its words.
fn tell(told: &mut Told, link: Option<(Option<String>, usize)>) {
    if let Some((Some(address), from)) = link {
        tell_address(told.out(), from, &address);
    }
}

/// The words of one part of the document.
fn part(text: &str, styles: &Styles, numbers: &mut Numbers, links: &HashMap<String, String>) -> String {
    let mut told = Told::new();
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
                        setting.heading = styles.heading(&style);
                        setting.list = styles.said(&style, |style| style.list.clone());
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
                        _ => tell(&mut told, fields.pop()),
                    },
                    "tr" if !closed => told.begin_row(),
                    "tc" if !closed => told.begin_cell(),
                    _ => {}
                }
            }
            Piece::Close(name) => match name {
                "t" => words = false,
                "instrText" => is_order = false,
                "pPr" => {
                    is_set = false;
                    begin(&mut told, std::mem::take(&mut setting), numbers);
                }
                "p" => new_line(told.out()),
                "hyperlink" => tell(&mut told, leads.pop()),
                "tc" => told.end_cell(1),
                "tr" => told.end_row(1),
                "tbl" => told.cell().is_page = true,
                _ => {}
            },
        }
    }
    told.close()
}

/// The address in what a field is told to do: `HYPERLINK "https://example.com"`. A place in the document (`\l`) is none.
fn ordered(said: &str) -> Option<String> {
    let rest = said.trim().strip_prefix("HYPERLINK")?.trim_start().strip_prefix('"')?;
    rest.split_once('"').map(|(address, _)| address.to_owned())
}

#[cfg(test)]
mod tests;
