//! An OpenDocument file: a text, a workbook or slides, which are all written alike. A cell or a row that stands there many
//! times is written once with their number, and one that another covers is written as such: each is told where it stands.

use super::{
    super::{
        markup::{Piece, attribute, new_line, xml},
        zip::Zip,
    },
    told::Told,
};

pub(super) fn words(zip: &Zip) -> Result<String, String> {
    Ok(told(&zip.text("content.xml")?))
}

/// The words of the content: its headings, paragraphs, lists, tables and slides.
fn told(text: &str) -> String {
    let mut told = Told::new();
    let (mut slide, mut paragraphs) = (0, 0);
    // The rows and the cells that are open, by how many each stands for.
    let (mut rows, mut cells): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    // What was taken out of the text, and what was said about it beside it.
    let mut left_out = 0;
    for piece in xml(text) {
        match piece {
            Piece::Open { name: "tracked-changes" | "annotation", closed: false, .. } => left_out += 1,
            Piece::Close("tracked-changes" | "annotation") => left_out -= 1i32.min(left_out),
            _ if left_out > 0 => {}
            // What stands between the paragraphs is how the file is laid out, not words.
            Piece::Words(words) if paragraphs > 0 => told.out().push_str(&words),
            Piece::Words(_) => {}
            Piece::Open { name: "p" | "h", closed: true, .. } => new_line(told.out()),
            Piece::Open { name, attributes, closed } => match name {
                "h" => {
                    paragraphs += 1;
                    new_line(told.out());
                    let level = attribute(attributes, "outline-level").and_then(|level| level.parse().ok()).unwrap_or(1);
                    told.out().push_str(&format!("{} ", "#".repeat(usize::clamp(level, 1, 6))));
                    told.cell().is_page = true;
                }
                "p" => {
                    paragraphs += 1;
                    if !told.out().ends_with("- ") {
                        new_line(told.out());
                    }
                }
                "list-item" => {
                    new_line(told.out());
                    told.out().push_str("- ");
                    told.cell().is_page = true;
                }
                "table" => {
                    new_line(told.out());
                    if let Some(name) = attribute(attributes, "name").filter(|_| !told.is_in_cell()) {
                        told.out().push_str(&format!("## {name}\n"));
                    }
                }
                "table-row" if !closed => {
                    rows.push(many(attributes, "number-rows-repeated"));
                    told.begin_row();
                }
                "table-cell" | "covered-table-cell" => {
                    told.begin_cell();
                    let times = many(attributes, "number-columns-repeated");
                    if closed { told.end_cell(times) } else { cells.push(times) }
                }
                "page" => {
                    new_line(told.out());
                    slide += 1;
                    told.out().push_str(&format!("## Slide {slide}\n"));
                }
                "tab" => told.out().push('\t'),
                "line-break" => told.out().push('\n'),
                "s" => told.out().push(' '),
                _ => {}
            },
            Piece::Close("table-cell" | "covered-table-cell") => told.end_cell(cells.pop().unwrap_or(1)),
            Piece::Close("table-row") => told.end_row(rows.pop().unwrap_or(1)),
            Piece::Close("table") if told.is_in_cell() => told.cell().is_page = true,
            Piece::Close("h" | "p") => {
                paragraphs -= 1i32.min(paragraphs);
                new_line(told.out());
            }
            Piece::Close(_) => {}
        }
    }
    told.close()
}

/// How many cells or rows the one that opens stands for.
fn many(attributes: &str, named: &str) -> usize {
    attribute(attributes, named).and_then(|number| number.trim().parse().ok()).unwrap_or(1).max(1)
}
