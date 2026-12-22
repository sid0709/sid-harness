//! The words of an office document, read from the XML it is made of: Word, Excel and PowerPoint, OpenDocument, and an
//! e-book. A table comes a row a line with its cells apart, a sheet with the numbers of its rows, a slide by its number.

mod sheet;
mod slides;
mod word;

use super::{
    markup::{Piece, attribute, new_line, tidy, words_of_html, xml},
    sheets::Table,
    zip::Zip,
};

/// What an archive is, by what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Office {
    Word,
    Sheet,
    Slides,
    /// OpenDocument's text, sheet and slides, which are written alike.
    Open,
    Book,
}

/// Which office document the archive is, if it is one.
pub(crate) fn kind(zip: &Zip) -> Option<Office> {
    let main = |name: &str| zip.holds(name);
    if main("word/document.xml") {
        Some(Office::Word)
    } else if main("xl/workbook.xml") {
        Some(Office::Sheet)
    } else if main("ppt/presentation.xml") {
        Some(Office::Slides)
    } else if main("META-INF/container.xml") {
        Some(Office::Book)
    } else if main("content.xml") && main("mimetype") {
        Some(Office::Open)
    } else {
        None
    }
}

/// The words of the document, in the order they are read.
pub(crate) fn words(zip: &Zip, kind: Office) -> Result<String, String> {
    let words = match kind {
        Office::Word => word::words(zip)?,
        Office::Sheet => sheet::words(zip)?,
        Office::Slides => slides::words(zip)?,
        Office::Open => open(&zip.text("content.xml")?),
        Office::Book => book(zip)?,
    };
    Ok(tidy(&words))
}

/// The sheets of an Excel file as tables.
pub(super) fn tables(zip: &Zip) -> Result<Vec<Table>, String> {
    if kind(zip) != Some(Office::Sheet) {
        return Err("Only the sheets of an Excel file are read as tables here.".into());
    }
    sheet::tables(zip)
}

/// The files a part of the document points to, by the ids it names them with: `(id, path in the archive)`.
fn links(zip: &Zip, folder: &str, part: &str) -> Result<Vec<(String, String)>, String> {
    let text = zip.text(&format!("{folder}/_rels/{part}.rels"))?;
    Ok(xml(&text)
        .filter_map(|piece| match piece {
            Piece::Open { name: "Relationship", attributes, .. } => {
                let target = attribute(attributes, "Target")?;
                Some((attribute(attributes, "Id")?.into_owned(), inside(folder, &target)))
            }
            _ => None,
        })
        .collect())
}

/// A path in the archive as one of its parts names it: from the part's folder, or from the top with a leading `/`.
fn inside(folder: &str, target: &str) -> String {
    let mut path: Vec<&str> = if target.starts_with('/') { Vec::new() } else { folder.split('/').filter(|part| !part.is_empty()).collect() };
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            part => path.push(part),
        }
    }
    path.join("/")
}

/// The words of an OpenDocument's content: its headings, paragraphs, lists, tables and slides.
fn open(text: &str) -> String {
    let mut out = String::new();
    // The cell being read is one of a row: its paragraphs do not begin lines of their own. A cell written once for many
    // (the empty end of a sheet's row) is told once.
    let (mut cells, mut slide, mut paragraphs) = (0, 0, 0);
    for piece in xml(text) {
        match piece {
            // What stands between the paragraphs is how the file is laid out, not words.
            Piece::Words(words) if paragraphs > 0 => out.push_str(&words),
            Piece::Words(_) => {}
            Piece::Open { name: "p" | "h", closed: true, .. } => new_line(&mut out),
            Piece::Open { name, attributes, closed } => match name {
                "h" => {
                    paragraphs += 1;
                    new_line(&mut out);
                    let level = attribute(attributes, "outline-level").and_then(|level| level.parse().ok()).unwrap_or(1);
                    out.push_str(&format!("{} ", "#".repeat(usize::clamp(level, 1, 6))));
                }
                "p" => {
                    paragraphs += 1;
                    if cells == 0 && !out.ends_with("- ") {
                        new_line(&mut out);
                    } else if cells > 0 && !out.ends_with(['|', ' ', '\n']) {
                        out.push(' ');
                    }
                }
                "list-item" => {
                    new_line(&mut out);
                    out.push_str("- ");
                }
                "table" => {
                    new_line(&mut out);
                    if let Some(name) = attribute(attributes, "name") {
                        out.push_str(&format!("## {name}\n"));
                    }
                }
                "table-row" => new_line(&mut out),
                "table-cell" => {
                    if !out.ends_with('\n') && !out.is_empty() {
                        out.push_str(" | ");
                    }
                    if !closed {
                        cells += 1;
                    }
                }
                "page" => {
                    new_line(&mut out);
                    slide += 1;
                    out.push_str(&format!("## Slide {slide}\n"));
                }
                "tab" => out.push('\t'),
                "line-break" => out.push('\n'),
                "s" => out.push(' '),
                _ => {}
            },
            Piece::Close("table-cell") => cells -= 1i32.min(cells),
            Piece::Close("table-row") => new_line(&mut out),
            Piece::Close(name @ ("h" | "p")) => {
                paragraphs -= 1i32.min(paragraphs);
                if name == "h" || cells == 0 {
                    new_line(&mut out);
                }
            }
            Piece::Close(_) => {}
        }
    }
    // The empty cells at the end of a row say nothing.
    out.lines().map(|line| line.trim_end_matches([' ', '|'])).collect::<Vec<_>>().join("\n")
}

/// The words of an e-book: its chapters in the order they are read.
fn book(zip: &Zip) -> Result<String, String> {
    let container = zip.text("META-INF/container.xml")?;
    let package = xml(&container)
        .find_map(|piece| match piece {
            Piece::Open { name: "rootfile", attributes, .. } => attribute(attributes, "full-path").map(|path| path.into_owned()),
            _ => None,
        })
        .ok_or("The e-book does not say where its chapters are.")?;
    let folder = package.rsplit_once('/').map_or("", |(folder, _)| folder);
    let text = zip.text(&package)?;
    let mut parts: Vec<(String, String)> = Vec::new();
    let mut out = String::new();
    for piece in xml(&text) {
        let Piece::Open { name, attributes, .. } = piece else { continue };
        match name {
            "item" => {
                if let (Some(id), Some(path)) = (attribute(attributes, "id"), attribute(attributes, "href")) {
                    parts.push((id.into_owned(), inside(folder, &path)));
                }
            }
            "itemref" => {
                let Some(id) = attribute(attributes, "idref") else { continue };
                if let Some((_, path)) = parts.iter().find(|(known, _)| *known == id) {
                    new_line(&mut out);
                    out.push('\n');
                    out.push_str(&words_of_html(&zip.text(path)?));
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
