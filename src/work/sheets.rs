//! Tables as rows of cells: read from and written to words with a mark between the cells, and written as a workbook.

use super::{markup::in_xml, names, zip::pack};

/// A table with the name of its sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Table {
    pub(super) name: String,
    pub(super) rows: Vec<Vec<String>>,
}

/// The mark between the cells of a table kept as words: the one its first line has most of, out of quotes.
pub(super) fn mark(words: &str) -> char {
    let head: String = words.lines().next().unwrap_or_default().split('"').step_by(2).collect();
    let count = |mark: char| head.matches(mark).count();
    [',', ';', '\t', '|'].into_iter().rev().max_by_key(|mark| count(*mark)).filter(|mark| count(*mark) > 0).unwrap_or(',')
}

/// The rows of a table kept as words. A cell in quotes may hold the mark, a line's end, and a quote written twice.
pub(super) fn rows(words: &str, mark: char) -> Vec<Vec<String>> {
    let mut rows = vec![vec![String::new()]];
    let mut quoted = false;
    let mut signs = words.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(sign) = signs.next() {
        let row = rows.last_mut().expect("there is a row");
        let cell = row.last_mut().expect("a row has a cell");
        match sign {
            '"' if quoted && signs.peek() == Some(&'"') => {
                signs.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            sign if quoted => cell.push(sign),
            '\r' if signs.peek() == Some(&'\n') => {}
            '\n' | '\r' => rows.push(vec![String::new()]),
            sign if sign == mark => row.push(String::new()),
            sign => cell.push(sign),
        }
    }
    // The end of the last line begins no row.
    if rows.last().is_some_and(|row| row.len() == 1 && row[0].is_empty()) {
        rows.pop();
    }
    rows
}

/// A row as a line of words.
pub(super) fn line(row: &[String], mark: char) -> String {
    let cells: Vec<String> = row
        .iter()
        .map(|cell| if cell.contains([mark, '"', '\n', '\r']) { format!("\"{}\"", cell.replace('"', "\"\"")) } else { cell.clone() })
        .collect();
    format!("{}\n", cells.join(&mark.to_string()))
}

/// The tables as an Excel file, a sheet each. A number is written as one, so that the sheet counts with it; what only looks
/// like one (a phone number, a code with zeros before it) stays as it is written.
pub(super) fn workbook(tables: &[Table]) -> Vec<u8> {
    const SHEET: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const LINKS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
    let head = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    let mut files: Vec<(String, String)> = Vec::new();
    let (mut kinds, mut sheets, mut links) = (String::new(), String::new(), String::new());
    let mut names: Vec<String> = Vec::new();
    for (at, table) in tables.iter().enumerate() {
        let number = at + 1;
        let name = sheet_name(&table.name, number, &names);
        kinds.push_str(&format!("<Override PartName=\"/xl/worksheets/sheet{number}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"));
        sheets.push_str(&format!("<sheet name=\"{}\" sheetId=\"{number}\" r:id=\"rId{number}\"/>", in_xml(&name)));
        links.push_str(&format!("<Relationship Id=\"rId{number}\" Type=\"{LINKS}/worksheet\" Target=\"worksheets/sheet{number}.xml\"/>"));
        files.push((format!("xl/worksheets/sheet{number}.xml"), format!("{head}<worksheet xmlns=\"{SHEET}\"><sheetData>{}</sheetData></worksheet>", cells(&table.rows))));
        names.push(name);
    }
    files.insert(0, ("[Content_Types].xml".into(), format!("{head}<Types xmlns=\"{PACKAGE}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>{kinds}</Types>")));
    files.push(("_rels/.rels".into(), format!("{head}<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"rId1\" Type=\"{LINKS}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")));
    files.push(("xl/workbook.xml".into(), format!("{head}<workbook xmlns=\"{SHEET}\" xmlns:r=\"{LINKS}\"><sheets>{sheets}</sheets></workbook>")));
    files.push(("xl/_rels/workbook.xml.rels".into(), format!("{head}<Relationships xmlns=\"{PACKAGE}/relationships\">{links}</Relationships>")));
    pack(&files.iter().map(|(name, text)| (name.as_str(), text.as_bytes())).collect::<Vec<_>>())
}

fn cells(rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    for (at, row) in rows.iter().enumerate() {
        out.push_str(&format!("<row r=\"{}\">", at + 1));
        for (column, cell) in row.iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
            let place = format!("{}{}", letters(column), at + 1);
            if is_number(cell) {
                out.push_str(&format!("<c r=\"{place}\"><v>{cell}</v></c>"));
            } else {
                out.push_str(&format!("<c r=\"{place}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", in_xml(cell)));
            }
        }
        out.push_str("</row>");
    }
    out
}

/// Whether a cell is a number to count with, written the way it would be written back.
fn is_number(cell: &str) -> bool {
    let digits = cell.strip_prefix('-').unwrap_or(cell);
    let plain = !digits.is_empty() && digits.len() <= 15 && digits.bytes().all(|sign| sign.is_ascii_digit() || sign == b'.') && digits.starts_with(|sign: char| sign.is_ascii_digit()) && !digits.ends_with('.');
    plain && !(digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.")) && cell.parse::<f64>().is_ok()
}

/// The letters of a column, counted from 0.
fn letters(mut column: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.insert(0, b'A' + (column % 26) as u8);
        if column < 26 {
            return String::from_utf8(out).expect("capital letters");
        }
        column = column / 26 - 1;
    }
}

/// A sheet's name as Excel takes it: 31 signs at most, none of those it refuses, and no two alike.
fn sheet_name(name: &str, number: usize, taken: &[String]) -> String {
    let name: String = name.chars().map(|sign| if "[]:*?/\\".contains(sign) { ' ' } else { sign }).take(31).collect();
    let is_free = |name: &str| !name.is_empty() && !taken.iter().any(|other| names::same(other, name));
    let numbered = (number..).map(|number| format!("Sheet{number}"));
    std::iter::once(name.trim().trim_matches('\'').to_owned()).chain(numbered).find(|name| is_free(name)).expect("a number is always free")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::{office, zip::Zip};

    fn row(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|cell| cell.to_string()).collect()
    }

    #[test]
    fn a_table_of_words_is_read_and_written_with_its_quotes_marks_and_line_ends() {
        let words = "\u{feff}name,said\r\n\"Kim, Ada\",\"she said \"\"no\"\"\nand left\"\r\nBob,\r\n";
        let table = rows(words, mark(words));
        assert_eq!(table, [row(&["name", "said"]), row(&["Kim, Ada", "she said \"no\"\nand left"]), row(&["Bob", ""])]);
        let again: String = table.iter().map(|row| line(row, ',')).collect();
        assert_eq!(rows(&again, ','), table);
        assert_eq!([mark("a;b;c\n"), mark("a\tb\n"), mark("\"a;b;c\",d\n"), mark("alone\n")], [';', '\t', ',', ',']);
        assert!(rows("", ',').is_empty());
    }

    #[test]
    fn no_two_sheets_of_a_workbook_have_one_name() {
        let long = "A name that is longer than Excel takes";
        let tables = ["Sheet3", "", "sheet3", "Costs", "costs", "", long].map(|name| Table { name: name.into(), rows: vec![row(&["x"])] });
        let bytes = workbook(&tables);
        let book = Zip::open(&bytes).unwrap().text("xl/workbook.xml").unwrap();
        let names: Vec<&str> = book.split("<sheet name=\"").skip(1).map(|rest| rest.split('"').next().unwrap()).collect();
        assert_eq!(names, ["Sheet3", "Sheet2", "Sheet4", "Costs", "Sheet5", "Sheet6", &long[..31]]);
    }

    #[test]
    fn a_workbook_that_was_written_is_read_back_with_its_numbers_and_what_only_looks_like_one() {
        let tables = [
            Table { name: "Costs/2026".into(), rows: vec![row(&["Item", "Price", "Code"]), row(&["Tea & <cake>", "12.50", "007"]), row(&["", "-3", "010-0000-0000"]), row(&["", "1234567890123456", ""])] },
            Table { name: "".into(), rows: vec![row(&["가격"])] },
        ];
        let bytes = workbook(&tables);
        let zip = Zip::open(&bytes).unwrap();
        assert_eq!(office::kind(&zip), Some(office::Office::Sheet));
        assert_eq!(office::words(&zip, office::Office::Sheet).unwrap(), "## Sheet \"Costs 2026\"\n1: Item | Price | Code\n2: Tea & <cake> | 12.5 | 007\n3:  | -3 | 010-0000-0000\n4:  | 1234567890123456\n\n## Sheet \"Sheet2\"\n1: 가격");
        let sheet = zip.text("xl/worksheets/sheet1.xml").unwrap();
        assert!(sheet.contains("<c r=\"B2\"><v>12.50</v></c>") && sheet.contains("<c r=\"C2\" t=\"inlineStr\">"), "{sheet}");
        assert!(sheet.contains("<c r=\"B4\" t=\"inlineStr\">"), "a number of more digits than a sheet counts with loses the last of them: {sheet}");
        assert_eq!([letters(0), letters(25), letters(26), letters(701), letters(702)], ["A", "Z", "AA", "ZZ", "AAA"]);
    }
}
