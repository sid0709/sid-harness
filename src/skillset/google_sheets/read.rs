//! What Sheets' own pages of a spreadsheet hold: the sheets of its plain view (`htmlview`: the title, and a button for each
//! sheet named by its id), a sheet's values as CSV, and A1 addresses.

use serde_json::{Value, json};

use crate::skillset::text::{decode_entities, html_text};

/// One sheet as the plain view lists it.
pub(super) struct Listed {
    pub(super) name: String,
    pub(super) gid: String,
    pub(super) rows: usize,
    pub(super) cols: usize,
}

pub(super) struct Info {
    pub(super) title: String,
    pub(super) sheets: Vec<Listed>,
}

impl Info {
    pub(super) fn json(&self) -> Value {
        let sheets: Vec<Value> = self.sheets.iter().map(|sheet| json!({"name": sheet.name, "gid": sheet.gid, "gridId": sheet.gid, "size": {"rows": sheet.rows, "cols": sheet.cols}})).collect();
        json!({"docTitle": self.title, "sheets": sheets})
    }
}

/// The title and the sheets of the plain view: `<li id="sheet-button-<gid>"><a …>Name</a>`, and each sheet's table in
/// `<div id="<gid>" …>` (its rows and its columns' headers).
pub(super) fn info(html: &str) -> Info {
    let title = between(html, "<title>", "</title>").map(|title| decode_entities(title.trim())).unwrap_or_default();
    // The app's name at its end is in the person's language, but for "Google".
    let title = title.rsplit_once("- Google ").map_or(title.as_str(), |(title, _)| title.trim()).to_string();
    let mut sheets = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find("id=\"sheet-button-") {
        rest = &rest[at + "id=\"sheet-button-".len()..];
        let gid: String = rest.chars().take_while(char::is_ascii_digit).collect();
        // The button's words: what follows its own tag, to the end of the item.
        let opened = rest.find('>').map_or(0, |at| at + 1);
        let name = rest.find("</li>").filter(|end| *end >= opened).map(|end| html_text(&rest[opened..end])).unwrap_or_default();
        if !gid.is_empty() && !sheets.iter().any(|sheet: &Listed| sheet.gid == gid) {
            let (rows, cols) = size(html, &gid);
            sheets.push(Listed { name, gid, rows, cols });
        }
    }
    if sheets.is_empty() {
        let (rows, cols) = size(html, "0");
        sheets.push(Listed { name: String::new(), gid: "0".into(), rows, cols });
    }
    Info { title, sheets }
}

/// The rows and columns the plain view draws for sheet `gid`: its row headers (`<th id="<gid>R…`) and column headers
/// (`<th id="<gid>C…`).
fn size(html: &str, gid: &str) -> (usize, usize) {
    (html.matches(&format!("id=\"{gid}R")).count(), html.matches(&format!("id=\"{gid}C")).count())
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

/// A value as the sheet shows it, a plain number or a truth value read as one.
fn typed(text: &str) -> (Value, &'static str) {
    let plain = text.trim();
    let number = !plain.is_empty() && plain.trim_start_matches('-').chars().all(|c| c.is_ascii_digit() || c == '.') && plain.chars().filter(|c| *c == '.').count() <= 1 && plain.chars().any(|c| c.is_ascii_digit());
    if number && let Ok(n) = plain.parse::<f64>() {
        return (json!(n), "number");
    }
    match plain {
        "TRUE" => (json!(true), "boolean"),
        "FALSE" => (json!(false), "boolean"),
        _ => (json!(text), "string"),
    }
}
