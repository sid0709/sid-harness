//! A Word document: its headers first (a letter's address and the name on a résumé are often kept there), its body, then
//! its notes and footers.

use super::super::{
    markup::{Piece, attribute, new_line, xml},
    zip::Zip,
};

pub(super) fn words(zip: &Zip) -> Result<String, String> {
    let parts = |start: &str| -> Vec<String> {
        let mut found: Vec<String> = zip.names().filter(|name| name.strip_prefix("word/").is_some_and(|name| name.starts_with(start) && name.ends_with(".xml"))).map(str::to_owned).collect();
        found.sort();
        found
    };
    let mut out = String::new();
    // A document with a header for its first page and one for the rest says the same words in both.
    let mut said: Vec<String> = Vec::new();
    for name in parts("header").into_iter().chain(["word/document.xml".to_owned()]).chain(parts("footnotes")).chain(parts("endnotes")).chain(parts("footer")) {
        let words = part(&zip.text(&name)?);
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

/// The words of one part of the document.
fn part(text: &str) -> String {
    let mut out = String::new();
    let (mut cells, mut deleted, mut words) = (0, 0, false);
    // A shape's words are written twice, for new and old readers of the format: the old ones' are left out.
    let mut fallback = 0;
    for piece in xml(text) {
        match piece {
            Piece::Open { name: "Fallback", closed: false, .. } => fallback += 1,
            Piece::Close("Fallback") => fallback -= 1i32.min(fallback),
            _ if fallback > 0 => {}
            Piece::Words(said) if words && deleted == 0 => out.push_str(&said),
            Piece::Words(_) => {}
            Piece::Open { name, attributes, closed } => match name {
                "t" => words = !closed,
                "del" if !closed => deleted += 1,
                "p" if cells == 0 => new_line(&mut out),
                "p" if !out.ends_with([' ', '\n']) => out.push(' '),
                "pStyle" => {
                    let style = attribute(attributes, "val").unwrap_or_default().to_lowercase();
                    let level = style.strip_prefix("heading").and_then(|level| level.trim().parse::<usize>().ok());
                    if let Some(level) = level.or((style == "title").then_some(1)).filter(|_| cells == 0) {
                        out.push_str(&format!("{} ", "#".repeat(level.clamp(1, 6))));
                    }
                }
                "numPr" if cells == 0 && (out.is_empty() || out.ends_with('\n')) => out.push_str("- "),
                "tab" if out.ends_with(|c: char| !c.is_whitespace()) => out.push('\t'),
                "br" | "cr" => new_line(&mut out),
                "tr" => new_line(&mut out),
                "tc" if !closed => {
                    if !out.ends_with('\n') && !out.is_empty() {
                        out.push_str(" | ");
                    }
                    cells += 1;
                }
                _ => {}
            },
            Piece::Close(name) => match name {
                "t" => words = false,
                "del" => deleted -= 1i32.min(deleted),
                "tc" => cells -= 1i32.min(cells),
                "p" if cells == 0 => new_line(&mut out),
                "tr" => new_line(&mut out),
                _ => {}
            },
        }
    }
    out
}
