//! Tables as rows of cells: read from and written to words with a mark between the cells, and written as a workbook.

mod formula;

use super::{markup::in_xml, names, zip::pack};
use crate::browse::markdown;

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

/// The tables in a text written as Markdown: each a sheet, by the name of the heading it stands under.
pub(super) fn under_headings(words: &str) -> Vec<Table> {
    let (mut tables, mut name, mut open) = (Vec::<Table>::new(), String::new(), false);
    for line in words.lines().map(str::trim) {
        if !line.starts_with('|') {
            open = false;
            if line.starts_with('#') {
                name = line.trim_matches('#').trim().to_owned();
            }
            continue;
        }
        if !open {
            tables.push(Table { name: std::mem::take(&mut name), rows: Vec::new() });
            open = true;
        }
        // The line of dashes under the first row is none.
        if line.contains('-') && line.chars().all(|sign| matches!(sign, '|' | '-' | ':' | ' ')) {
            continue;
        }
        let bare = |cell: String| cell.strip_prefix("**").and_then(|cell| cell.strip_suffix("**")).map(str::to_owned).unwrap_or(cell);
        tables.last_mut().expect("a table is open").rows.push(markdown::cells(line).into_iter().map(bare).collect());
    }
    tables
}

/// A row as a line of words.
pub(super) fn line(row: &[String], mark: char) -> String {
    let cells: Vec<String> = row
        .iter()
        .map(|cell| if cell.contains([mark, '"', '\n', '\r']) { format!("\"{}\"", cell.replace('"', "\"\"")) } else { cell.clone() })
        .collect();
    format!("{}\n", cells.join(&mark.to_string()))
}

/// The names the tables' sheets get.
fn sheet_names(tables: &[Table]) -> Vec<String> {
    tables.iter().enumerate().fold(Vec::new(), |mut names, (at, table)| {
        names.push(sheet_name(&table.name, at + 1, &names));
        names
    })
}

/// How many formulas the tables hold, and the cells that begin as one and are kept as words, as whoever wrote them has to hear.
pub(super) fn formulas(tables: &[Table]) -> (usize, Vec<String>) {
    let names = sheet_names(tables);
    let (mut count, mut words) = (0, Vec::new());
    for (table, name) in tables.iter().zip(&names) {
        for (row, cells) in table.rows.iter().enumerate() {
            for (at, cell) in cells.iter().enumerate().filter(|(_, cell)| cell.len() > 1 && cell.starts_with('=')) {
                match formula::written(cell, &names) {
                    Some(_) => count += 1,
                    None => words.push(format!("{name}!{}{}", letters(at), row + 1)),
                }
            }
        }
    }
    (count, words)
}

/// The tables as an Excel file, a sheet each. A number is written as one, so that the sheet counts with it; what only looks
/// like one (a phone number, a code with zeros before it) stays as it is written. A formula is one (`formula.rs`), with what it
/// comes to beside it.
pub(super) fn workbook(tables: &[Table]) -> Vec<u8> {
    const SHEET: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const LINKS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
    let head = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    let mut files: Vec<(String, String)> = Vec::new();
    let (mut kinds, mut sheets, mut links) = (String::new(), String::new(), String::new());
    let names = sheet_names(tables);
    let reckoner = formula::Reckoner::new(tables, &names);
    for (at, (table, name)) in tables.iter().zip(&names).enumerate() {
        let number = at + 1;
        kinds.push_str(&format!("<Override PartName=\"/xl/worksheets/sheet{number}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"));
        sheets.push_str(&format!("<sheet name=\"{}\" sheetId=\"{number}\" r:id=\"rId{number}\"/>", in_xml(name)));
        links.push_str(&format!("<Relationship Id=\"rId{number}\" Type=\"{LINKS}/worksheet\" Target=\"worksheets/sheet{number}.xml\"/>"));
        files.push((format!("xl/worksheets/sheet{number}.xml"), format!("{head}<worksheet xmlns=\"{SHEET}\">{}<sheetData>{}</sheetData></worksheet>", widths(&table.rows), cells(at, &table.rows, &names, &reckoner))));
    }
    files.insert(0, ("[Content_Types].xml".into(), format!("{head}<Types xmlns=\"{PACKAGE}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>{kinds}</Types>")));
    files.push(("_rels/.rels".into(), format!("{head}<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"rId1\" Type=\"{LINKS}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")));
    files.push(("xl/workbook.xml".into(), format!("{head}<workbook xmlns=\"{SHEET}\" xmlns:r=\"{LINKS}\"><sheets>{sheets}</sheets><calcPr fullCalcOnLoad=\"1\"/></workbook>")));
    files.push(("xl/_rels/workbook.xml.rels".into(), format!("{head}<Relationships xmlns=\"{PACKAGE}/relationships\">{links}</Relationships>")));
    pack(&files.iter().map(|(name, text)| (name.as_str(), text.as_bytes())).collect::<Vec<_>>())
}

/// How wide the columns are for what stands in them: a column as wide as every other cuts most words off.
fn widths(rows: &[Vec<String>]) -> String {
    let wide = |cell: &String| cell.lines().map(|line| line.chars().map(|sign| if u32::from(sign) < 0x2e80 { 1 } else { 2 }).sum::<usize>()).max().unwrap_or(0);
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = String::new();
    for column in 0..columns {
        let most = rows.iter().filter_map(|row| row.get(column)).filter(|cell| !cell.starts_with('=')).map(wide).max().unwrap_or(0);
        out.push_str(&format!("<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>", column + 1, (most + 2).clamp(9, 60)));
    }
    if out.is_empty() { out } else { format!("<cols>{out}</cols>") }
}

fn cells(sheet: usize, rows: &[Vec<String>], names: &[String], reckoner: &formula::Reckoner<'_>) -> String {
    let mut out = String::new();
    for (at, row) in rows.iter().enumerate() {
        out.push_str(&format!("<row r=\"{}\">", at + 1));
        for (column, cell) in row.iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
            let place = format!("{}{}", letters(column), at + 1);
            if is_number(cell) {
                out.push_str(&format!("<c r=\"{place}\"><v>{cell}</v></c>"));
            } else if let Some(formula) = formula::written(cell, names) {
                let worth = reckoner.cell(sheet, at, column);
                let kind = match worth {
                    Some(formula::Worth::Words(_)) => " t=\"str\"",
                    Some(formula::Worth::Truth(_)) => " t=\"b\"",
                    _ => "",
                };
                let value = match &worth {
                    None | Some(formula::Worth::Empty) => String::new(),
                    Some(formula::Worth::Truth(truth)) => format!("<v>{}</v>", u8::from(*truth)),
                    Some(worth) => format!("<v>{}</v>", in_xml(&formula::shown(worth))),
                };
                out.push_str(&format!("<c r=\"{place}\"{kind}><f>{}</f>{value}</c>", in_xml(&formula)));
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

/// The column some letters name, from 0.
fn column(letters: &str) -> Option<usize> {
    let known = (1..=3).contains(&letters.len()) && letters.bytes().all(|letter| letter.is_ascii_alphabetic());
    known.then(|| letters.bytes().fold(0, |column, letter| column * 26 + usize::from(letter.to_ascii_uppercase() - b'A') + 1) - 1)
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
    fn a_formula_of_a_table_is_one_in_the_workbook_with_what_it_comes_to() {
        let tables = under_headings("# Costs\n| Item | Price (USD) |\n| --- | ---: |\n| Tea | 4.50 |\n| Cake & more | 3 |\n| **Total** | =SUM(B2:B3) |\n\nNotes.\n\n## By month\n| Month | All |\n|---|---|\n| May | =Costs!B4*2 |\n| June | =VLOOKUP(\"Tea\",Costs!A:B,2,FALSE) |\n| July | =HYPERLINK(\"https://a.example\") |\n");
        assert_eq!(tables.iter().map(|table| (table.name.as_str(), table.rows.len())).collect::<Vec<_>>(), [("Costs", 4), ("By month", 4)]);
        assert_eq!(formulas(&tables), (3, vec!["By month!B4".to_string()]));
        let bytes = workbook(&tables);
        let zip = Zip::open(&bytes).unwrap();
        let (first, second) = (zip.text("xl/worksheets/sheet1.xml").unwrap(), zip.text("xl/worksheets/sheet2.xml").unwrap());
        assert!(first.contains("<c r=\"B4\"><f>SUM(B2:B3)</f><v>7.5</v></c>") && first.contains("<cols><col min=\"1\" max=\"1\" width=\"13\" customWidth=\"1\"/>"), "{first}");
        assert!(second.contains("<c r=\"B2\"><f>&#39;Costs&#39;!B4*2</f><v>15</v></c>") && second.contains("<c r=\"B3\"><f>VLOOKUP(&quot;Tea&quot;,&#39;Costs&#39;!A:B,2,FALSE)</f></c>"), "{second}");
        assert!(second.contains("<c r=\"B4\" t=\"inlineStr\">"), "a formula that goes out of the workbook stays words: {second}");
        assert_eq!(office::words(&zip, office::Office::Sheet).unwrap(), "## Sheet \"Costs\"\n1: Item | Price (USD)\n2: Tea | 4.5\n3: Cake & more | 3\n4: Total | 7.5\n\n## Sheet \"By month\"\n1: Month | All\n2: May | 15\n3: June | =VLOOKUP(\"Tea\",'Costs'!A:B,2,FALSE)\n4: July | =HYPERLINK(\"https://a.example\")");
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
            Table { name: "".into(), rows: vec![row(&["価格"])] },
        ];
        let bytes = workbook(&tables);
        let zip = Zip::open(&bytes).unwrap();
        assert_eq!(office::kind(&zip), Some(office::Office::Sheet));
        assert_eq!(office::words(&zip, office::Office::Sheet).unwrap(), "## Sheet \"Costs 2026\"\n1: Item | Price | Code\n2: Tea & <cake> | 12.5 | 007\n3:  | -3 | 010-0000-0000\n4:  | 1234567890123456\n\n## Sheet \"Sheet2\"\n1: 価格");
        let sheet = zip.text("xl/worksheets/sheet1.xml").unwrap();
        assert!(sheet.contains("<c r=\"B2\"><v>12.50</v></c>") && sheet.contains("<c r=\"C2\" t=\"inlineStr\">"), "{sheet}");
        assert!(sheet.contains("<c r=\"B4\" t=\"inlineStr\">"), "a number of more digits than a sheet counts with loses the last of them: {sheet}");
        assert_eq!([letters(0), letters(25), letters(26), letters(701), letters(702)], ["A", "Z", "AA", "ZZ", "AAA"]);
    }
}
