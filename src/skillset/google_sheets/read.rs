//! What Sheets' own pages of a spreadsheet hold: the sheets of its plain view (`htmlview`: the title, and each sheet by its name
//! and its id), a sheet's values as CSV, and A1 addresses.

use serde_json::{Value, json};

use crate::skillset::text::{decode_entities, html_text, js_text};

/// One sheet as the plain view lists it; its size, the rows and columns that hold something, when that is known.
pub(super) struct Listed {
    pub(super) name: String,
    pub(super) gid: String,
    pub(super) size: Option<(usize, usize)>,
}

pub(super) struct Info {
    pub(super) title: String,
    pub(super) sheets: Vec<Listed>,
}

impl Info {
    pub(super) fn json(&self) -> Value {
        let sheets: Vec<Value> = self.sheets.iter().map(|sheet| json!({"name": sheet.name, "gid": sheet.gid, "gridId": sheet.gid, "size": sheet.size.map(|(rows, cols)| json!({"rows": rows, "cols": cols}))})).collect();
        json!({"docTitle": self.title, "sheets": sheets})
    }

    /// The sheet a script names, by its id or its name; an error that names the sheets there are.
    pub(super) fn sheet(&self, wanted: &str) -> Result<&Listed, String> {
        let same = |sheet: &&Listed| sheet.name.trim().to_lowercase() == wanted.trim().to_lowercase();
        let found = self.sheets.iter().find(|sheet| sheet.gid == wanted || sheet.name == wanted).or_else(|| self.sheets.iter().find(same));
        found.ok_or_else(|| format!("there is no sheet {wanted:?} in this spreadsheet. Its sheets are: {}", self.sheets.iter().map(|sheet| format!("{:?}", sheet.name)).collect::<Vec<_>>().join(", ")))
    }
}

/// The title and the sheets of the plain view. It sets them in a script (`items.push({name: "Q1", pageUrl: …, gid: "0", …})`) and
/// each sheet's table on a page of its own; as late as 2026-12-17 it was `<li id="sheet-button-<gid>"><a …>Name</a>`, with the tables
/// in `<div id="<gid>" …>` beside them.
pub(super) fn info(html: &str) -> Info {
    let title = between(html, "<title>", "</title>").map(|title| decode_entities(title.trim())).unwrap_or_default();
    // The app's name at its end is in the person's language, but for "Google".
    let title = title.rsplit_once("- Google ").map_or(title.as_str(), |(title, _)| title.trim()).to_string();
    let mut sheets: Vec<Listed> = Vec::new();
    let mut rest = html;
    const ITEM: &str = "items.push({name: \"";
    while let Some(at) = rest.find(ITEM) {
        rest = &rest[at + ITEM.len()..];
        let gid = between(rest, "gid: \"", "\"").filter(|gid| !gid.is_empty() && gid.chars().all(|c| c.is_ascii_digit()));
        if let (Some(name), Some(gid)) = (js_text(rest, '"'), gid) {
            sheets.push(Listed { name, gid: gid.to_string(), size: None });
        }
    }
    let mut rest = if sheets.is_empty() { html } else { "" };
    while let Some(at) = rest.find("id=\"sheet-button-") {
        rest = &rest[at + "id=\"sheet-button-".len()..];
        let gid: String = rest.chars().take_while(char::is_ascii_digit).collect();
        // The button's words: what follows its own tag, to the end of the item.
        let opened = rest.find('>').map_or(0, |at| at + 1);
        let name = rest.find("</li>").filter(|end| *end >= opened).map(|end| html_text(&rest[opened..end])).unwrap_or_default();
        if !gid.is_empty() && !sheets.iter().any(|sheet: &Listed| sheet.gid == gid) {
            let size = size(html, &gid);
            sheets.push(Listed { name, gid, size });
        }
    }
    if sheets.is_empty() {
        sheets.push(Listed { name: String::new(), gid: "0".into(), size: size(html, "0") });
    }
    Info { title, sheets }
}

/// The rows and columns the plain view draws for sheet `gid`, up to the last that hold something: its row headers (`<th
/// id="<gid>R…`) and column headers (`<th id="<gid>C…`). None when no table of the sheet's is there.
pub(super) fn size(html: &str, gid: &str) -> Option<(usize, usize)> {
    let drawn = |mark: char| html.matches(&format!("id=\"{gid}{mark}")).count();
    Some((drawn('R'), drawn('C'))).filter(|size| *size != (0, 0))
}

fn between<'h>(html: &'h str, start: &str, end: &str) -> Option<&'h str> {
    let from = html.find(start)? + start.len();
    let to = html[from..].find(end)? + from;
    Some(&html[from..to])
}

/// The rows of a CSV text: fields split at commas, a field in double quotes holding commas, line breaks and `""` for a quote.
pub(super) fn csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') if field.is_empty() => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// A cell with the sheet before it, as Sheets writes one (`'Q1 costs'!B2`): the sheet's name, if one is named, and the cell.
pub(super) fn split(cell: &str) -> (Option<String>, &str) {
    match cell.trim().rsplit_once('!') {
        Some((sheet, cell)) => {
            let sheet = sheet.trim();
            let bare = sheet.strip_prefix('\'').and_then(|sheet| sheet.strip_suffix('\'')).map(|sheet| sheet.replace("''", "'"));
            (Some(bare.unwrap_or_else(|| sheet.to_string())), cell)
        }
        None => (None, cell),
    }
}

/// The letters of a column, 0 for A.
pub(super) fn letters(mut col: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push((b'A' + (col % 26) as u8) as char);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    out.iter().rev().collect()
}

/// An A1 address as (row, column), both from 0.
pub(super) fn a1(cell: &str) -> Result<(usize, usize), String> {
    let cell = cell.trim().trim_start_matches('$').to_ascii_uppercase().replace('$', "");
    let split = cell.find(|c: char| c.is_ascii_digit()).ok_or_else(|| format!("{cell:?} is not a cell like B3"))?;
    let (col, row) = cell.split_at(split);
    if col.is_empty() || col.len() > 3 || !col.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(format!("{cell:?} is not a cell like B3"));
    }
    let row: usize = row.parse().map_err(|_| format!("{cell:?} is not a cell like B3"))?;
    let col = col.chars().fold(0usize, |n, c| n * 26 + (c as usize - 'A' as usize + 1)) - 1;
    Ok((row.checked_sub(1).ok_or("rows start at 1")?, col))
}

/// A sheet's cells that hold something, as the skill gives them, with the size of what was read.
pub(super) fn sheet_data(name: &str, gid: &str, rows: &[Vec<String>]) -> Value {
    let mut cells = Vec::new();
    let mut cols = 0;
    for (r, row) in rows.iter().enumerate() {
        cols = cols.max(row.len());
        for (c, value) in row.iter().enumerate().filter(|(_, value)| !value.is_empty()) {
            let (value, kind) = typed(value);
            cells.push(json!({"cell": format!("{}{}", letters(c), r + 1), "row": r + 1, "col": c, "colLetter": letters(c), "value": value, "valueType": kind}));
        }
    }
    json!({"name": name, "gid": gid, "gridId": gid, "size": {"rows": rows.len(), "cols": cols}, "cells": cells})
}

/// A plain number, as a script writes one (`-12.5`), and its decimals. A code with zeros in front is none.
pub(super) fn typed_number(text: &str) -> Option<(f64, i32)> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
    let all = |digits: &str| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
    let plain = all(whole) && all(part) && (whole == "0" || !whole.starts_with('0'));
    let decimals = i32::try_from(if digits.contains('.') { part.len() } else { 0 }).ok()?;
    plain.then(|| text.parse().ok()).flatten().map(|number| (number, decimals))
}

/// A value as the sheet shows it, a plain number or a truth value read as one.
fn typed(text: &str) -> (Value, &'static str) {
    let plain = text.trim();
    if let Some((number, _)) = typed_number(plain) {
        return (json!(number), "number");
    }
    match plain {
        "TRUE" => (json!(true), "boolean"),
        "FALSE" => (json!(false), "boolean"),
        _ => (json!(text), "string"),
    }
}
