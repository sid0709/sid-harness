//! An Excel file: each sheet by its name, its rows by their numbers, its cells apart as they are read: a date as a date, a
//! word by the table of words the file keeps, and what a formula came to.

use super::super::{
    markup::{Piece, attribute, xml},
    sheets::Table,
    zip::Zip,
};

/// A sheet: its name, whether it is hidden, and its rows with their numbers.
struct Sheet {
    name: String,
    hidden: bool,
    rows: Vec<(u32, Vec<String>)>,
}

pub(super) fn words(zip: &Zip) -> Result<String, String> {
    let mut out = String::new();
    for sheet in sheets(zip)? {
        let hidden = if sheet.hidden { " (hidden)" } else { "" };
        out.push_str(&format!("\n## Sheet {:?}{hidden}\n", sheet.name));
        if sheet.rows.is_empty() {
            out.push_str("(empty)\n");
        }
        for (number, cells) in sheet.rows {
            out.push_str(&format!("{number}: {}\n", cells.join(" | ")));
        }
    }
    Ok(out)
}

/// The sheets as tables, their empty rows left out.
pub(super) fn tables(zip: &Zip) -> Result<Vec<Table>, String> {
    let table = |sheet: Sheet| Table { name: sheet.name, rows: sheet.rows.into_iter().map(|(_, cells)| cells).collect() };
    Ok(sheets(zip)?.into_iter().map(table).collect())
}

fn sheets(zip: &Zip) -> Result<Vec<Sheet>, String> {
    let main = super::main_part(zip).ok_or("The file has no workbook in it.")?;
    let linked = super::links(zip, &main);
    let shared = shared(&zip.text("xl/sharedStrings.xml")?);
    let dated = dated(&zip.text("xl/styles.xml")?);
    let book = zip.text(&main)?;
    // A file made on an old Mac counts its days from 1904.
    let from_1904 = xml(&book).any(|piece| matches!(piece, Piece::Open { name: "workbookPr", attributes, .. } if attribute(attributes, "date1904").is_some_and(|set| set == "1" || set == "true")));
    let mut found = Vec::new();
    for piece in xml(&book) {
        let Piece::Open { name: "sheet", attributes, .. } = piece else { continue };
        let Some(link) = linked.iter().find(|link| attributes.contains(&format!("\"{}\"", link.id))) else { continue };
        found.push(Sheet {
            name: attribute(attributes, "name").unwrap_or_default().into_owned(),
            hidden: attribute(attributes, "state").is_some_and(|state| state != "visible"),
            rows: rows(&zip.text(&link.path)?, &shared, &dated, from_1904),
        });
    }
    Ok(found)
}

/// The rows that hold something: the number of each, and its cells from the first column on.
fn rows(text: &str, shared: &[String], dated: &[bool], from_1904: bool) -> Vec<(u32, Vec<String>)> {
    let mut rows: Vec<(u32, Vec<String>)> = Vec::new();
    let (mut number, mut cells): (u32, Vec<String>) = (0, Vec::new());
    let (mut column, mut kind, mut style) = (0usize, String::new(), None::<usize>);
    let (mut value, mut inline, mut formula, mut reading) = (String::new(), String::new(), String::new(), "");
    for piece in xml(text) {
        match piece {
            Piece::Open { name: "row", attributes, .. } => {
                number = attribute(attributes, "r").and_then(|r| r.parse().ok()).unwrap_or(number + 1);
                cells = Vec::new();
            }
            Piece::Open { name: "c", attributes, .. } => {
                column = attribute(attributes, "r").and_then(|place| column_of(&place)).unwrap_or(cells.len());
                kind = attribute(attributes, "t").unwrap_or_default().into_owned();
                style = attribute(attributes, "s").and_then(|style| style.parse().ok());
                value.clear();
                inline.clear();
                formula.clear();
            }
            Piece::Open { name: "v", closed: false, .. } => reading = "v",
            Piece::Open { name: "t", closed: false, .. } => reading = "t",
            Piece::Open { name: "f", closed: false, .. } => reading = "f",
            Piece::Close("v" | "t" | "f") => reading = "",
            Piece::Words(words) => match reading {
                "v" => value.push_str(&words),
                "t" => inline.push_str(&words),
                "f" => formula.push_str(&words),
                _ => {}
            },
            Piece::Close("c") => {
                let shown = match kind.as_str() {
                    // Its program has not reckoned it yet: the formula is what there is to show.
                    _ if value.is_empty() && !formula.is_empty() => format!("={formula}"),
                    "s" => value.trim().parse::<usize>().ok().and_then(|at| shared.get(at).cloned()).unwrap_or_default(),
                    "inlineStr" => inline.clone(),
                    "b" => if value.trim() == "1" { "TRUE".into() } else { "FALSE".into() },
                    "str" | "e" | "d" => value.clone(),
                    _ => number_shown(&value, style.is_some_and(|style| dated.get(style) == Some(&true)), from_1904),
                };
                // A cell far to the right of the last one: the empty ones between keep it in its column.
                if !shown.trim().is_empty() && column < 16_384 {
                    if cells.len() <= column {
                        cells.resize(column + 1, String::new());
                    }
                    cells[column] = shown.split_whitespace().collect::<Vec<_>>().join(" ");
                }
            }
            Piece::Close("row") if cells.iter().any(|cell| !cell.is_empty()) => rows.push((number, std::mem::take(&mut cells))),
            _ => {}
        }
    }
    rows
}

/// The column a cell's place names, from 0: `B7` is 1.
fn column_of(place: &str) -> Option<usize> {
    let letters: Vec<u8> = place.bytes().take_while(u8::is_ascii_alphabetic).map(|letter| letter.to_ascii_uppercase()).collect();
    (!letters.is_empty() && letters.len() <= 3).then(|| letters.iter().fold(0, |column, letter| column * 26 + usize::from(letter - b'A') + 1) - 1)
}

/// The table of words the cells point into.
fn shared(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    // The sounds of a word (Japanese keeps them beside it) are not part of what the cell shows.
    let (mut reading, mut sounds) = (false, false);
    for piece in xml(text) {
        match piece {
            Piece::Open { name: "si", .. } => words.push(String::new()),
            Piece::Open { name: "rPh", closed: false, .. } => sounds = true,
            Piece::Close("rPh") => sounds = false,
            Piece::Open { name: "t", closed: false, .. } => reading = !sounds,
            Piece::Close("t") => reading = false,
            Piece::Words(said) if reading => {
                if let Some(last) = words.last_mut() {
                    last.push_str(&said);
                }
            }
            _ => {}
        }
    }
    words
}

/// For each style a cell can have, whether it shows its number as a date or a time.
fn dated(text: &str) -> Vec<bool> {
    let mut own: Vec<(u32, bool)> = Vec::new();
    let mut styles = Vec::new();
    let mut cells = false;
    for piece in xml(text) {
        match piece {
            Piece::Open { name: "numFmt", attributes, .. } => {
                if let (Some(id), Some(code)) = (attribute(attributes, "numFmtId").and_then(|id| id.parse().ok()), attribute(attributes, "formatCode")) {
                    own.push((id, shows_date(&code)));
                }
            }
            Piece::Open { name: "cellXfs", .. } => cells = true,
            Piece::Close("cellXfs") => cells = false,
            Piece::Open { name: "xf", attributes, .. } if cells => {
                let id: u32 = attribute(attributes, "numFmtId").and_then(|id| id.parse().ok()).unwrap_or(0);
                // The formats every file has without saying so: dates and times are 14 to 22 and 45 to 47.
                styles.push(own.iter().find(|(known, _)| *known == id).map_or(matches!(id, 14..=22 | 45..=47), |(_, date)| *date));
            }
            _ => {}
        }
    }
    styles
}

/// Whether a format written out shows a date or a time: it has a day, a year, an hour or a second outside its quoted words.
fn shows_date(code: &str) -> bool {
    let (mut quoted, mut bracket) = (false, false);
    code.chars().any(|sign| {
        match sign {
            '"' => quoted = !quoted,
            '[' => bracket = true,
            ']' => bracket = false,
            _ => {}
        }
        !quoted && !bracket && matches!(sign.to_ascii_lowercase(), 'y' | 'd' | 'h' | 's')
    })
}

/// A number as it is read: a date for a cell that shows one, else the number without the noise of how it is kept.
fn number_shown(value: &str, date: bool, from_1904: bool) -> String {
    let value = value.trim();
    let Ok(number) = value.parse::<f64>() else { return value.to_string() };
    if date && (0.0..2_958_466.0).contains(&number) {
        return day_shown(number, from_1904);
    }
    // 0.1 + 0.2 is kept as 0.30000000000000004: what a sheet shows of it has fifteen digits at most.
    let short: f64 = format!("{number:.14e}").parse().unwrap_or(number);
    if short.abs() < 1e15 { format!("{short}") } else { value.to_string() }
}

/// The day and the time a sheet's number stands for: days from the end of 1899, the time as a part of a day.
fn day_shown(number: f64, from_1904: bool) -> String {
    let seconds = (number.fract() * 86_400.0).round() as i64;
    let (day, seconds) = (number.trunc() as i64 + seconds / 86_400, seconds % 86_400);
    let time = format!("{:02}:{:02}", seconds / 3600, seconds % 3600 / 60);
    if day == 0 && !from_1904 {
        return time;
    }
    // Excel counts a 29 February 1900 that never was: the days before it are one further on.
    let since_1970 = if from_1904 { day - 24_107 } else if day < 60 { day - 25_568 } else { day - 25_569 };
    let (year, month, date) = crate::trace::civil_from_days(since_1970);
    let date = format!("{year:04}-{month:02}-{date:02}");
    if seconds == 0 { date } else { format!("{date} {time}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_shown_as_a_sheet_shows_them() {
        assert_eq!(number_shown("0.30000000000000004", false, false), "0.3");
        assert_eq!(number_shown("1500", false, false), "1500");
        assert_eq!(number_shown("-2.50", false, false), "-2.5");
        assert_eq!(number_shown("12345678901234567890", false, false), "12345678901234567890", "too long to be a sum: as it is kept");
        assert_eq!(number_shown("n/a", false, false), "n/a");
        assert_eq!(number_shown("45658", true, false), "2025-01-01");
        assert_eq!(number_shown("45658.75", true, false), "2025-01-01 18:00");
        assert_eq!(number_shown("0.5", true, false), "12:00");
        assert_eq!(number_shown("1", true, false), "1900-01-01");
        assert_eq!(number_shown("61", true, false), "1900-03-01");
        assert_eq!(number_shown("44196", true, true), "2025-01-01");
    }

    #[test]
    fn a_format_is_a_date_by_its_signs_and_not_by_its_words() {
        assert!(shows_date("yyyy\\-mm\\-dd"));
        assert!(shows_date("h:mm"));
        assert!(!shows_date("#,##0.00"));
        assert!(!shows_date("0 \"days\""));
        assert!(!shows_date("[Red]0.0"));
    }

    #[test]
    fn a_place_names_its_column() {
        assert_eq!(column_of("A1"), Some(0));
        assert_eq!(column_of("Z9"), Some(25));
        assert_eq!(column_of("AA10"), Some(26));
        assert_eq!(column_of("XFD1"), Some(16_383));
        assert_eq!(column_of("12"), None);
    }
}
