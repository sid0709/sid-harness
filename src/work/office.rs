//! The words of an office document, read from the XML it is made of: Word, Excel and PowerPoint, OpenDocument, and an
//! e-book. A table comes a row a line with its cells apart, a sheet with the numbers of its rows, a slide by its number.

mod open;
mod sheet;
mod slides;
mod told;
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

/// The main part of a Word, Excel or PowerPoint file, as the archive names it at its top: `word/document.xml` in most of
/// them, `document2.xml` and others in some. One that does not say has it where most do.
fn main_part(zip: &Zip) -> Option<String> {
    let top = links(zip, "").into_iter().filter(|link| link.kind.ends_with("/officeDocument") && link.path.ends_with(".xml")).map(|link| link.path);
    top.chain(["word/document.xml", "xl/workbook.xml", "ppt/presentation.xml"].map(str::to_owned)).find(|path| zip.holds(path))
}

/// Which office document the archive is, if it is one.
pub(crate) fn kind(zip: &Zip) -> Option<Office> {
    match main_part(zip).as_deref().and_then(|path| path.split('/').next()) {
        Some("word") => Some(Office::Word),
        Some("xl") => Some(Office::Sheet),
        Some("ppt") => Some(Office::Slides),
        _ if zip.holds("META-INF/container.xml") => Some(Office::Book),
        _ if zip.holds("content.xml") && zip.holds("mimetype") => Some(Office::Open),
        _ => None,
    }
}

/// The words of the document, in the order they are read.
pub(crate) fn words(zip: &Zip, kind: Office) -> Result<String, String> {
    let words = match kind {
        Office::Word => word::words(zip)?,
        Office::Sheet => sheet::words(zip)?,
        Office::Slides => slides::words(zip)?,
        Office::Open => open::words(zip)?,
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

/// What a part of the document points to.
struct Link {
    /// What the part names it with.
    id: String,
    kind: String,
    /// Its path in the archive.
    path: String,
}

/// The files that the part at `path` points to; what the archive itself does when it is empty.
fn links(zip: &Zip, path: &str) -> Vec<Link> {
    let (folder, name) = path.rsplit_once('/').map_or(("", path), |(folder, name)| (&path[..folder.len() + 1], name));
    let text = zip.text(&format!("{folder}_rels/{name}.rels")).unwrap_or_default();
    let of = |attributes: &str, name: &str| attribute(attributes, name).map(|value| value.into_owned());
    xml(&text)
        .filter_map(|piece| match piece {
            Piece::Open { name: "Relationship", attributes, .. } => {
                Some(Link { id: of(attributes, "Id")?, kind: of(attributes, "Type").unwrap_or_default(), path: inside(folder, &attribute(attributes, "Target")?) })
            }
            _ => None,
        })
        .collect()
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
