//! The words of a document as they are read, with the rows and cells of its tables that are open: one within another, for a
//! cell may hold a table. The cells of a row are told side by side, and columns that a page is laid out in one after another.

use super::super::markup::new_line;

/// How many lines of a cell are still read as one of a table's row.
const LINES: usize = 3;
/// How many times a row is written out that the file keeps once for many. More is said in a word.
const WRITTEN_OUT: usize = 100;

#[derive(Clone, Default)]
pub(super) struct Cell {
    pub(super) words: String,
    /// It holds more than words: headings, a list, a table of its own.
    pub(super) is_page: bool,
}

#[derive(Default)]
struct Row {
    cells: Vec<Cell>,
    /// The empty cells since the last one with words: they are told once another one follows, and those at the end never.
    empty: usize,
}

pub(super) struct Told {
    /// The part itself, and the cells that are open in it, one within another.
    cells: Vec<Cell>,
    /// The rows that are open, with the cells they have so far.
    rows: Vec<Row>,
}

impl Told {
    pub(super) fn new() -> Self {
        Self { cells: vec![Cell::default()], rows: Vec::new() }
    }

    /// What the words that come next belong to.
    pub(super) fn cell(&mut self) -> &mut Cell {
        self.cells.last_mut().expect("the part itself")
    }

    pub(super) fn out(&mut self) -> &mut String {
        &mut self.cell().words
    }

    /// Whether what comes next belongs to a cell.
    pub(super) fn is_in_cell(&self) -> bool {
        self.cells.len() > 1
    }

    pub(super) fn begin_row(&mut self) {
        self.rows.push(Row::default());
    }

    pub(super) fn begin_cell(&mut self) {
        self.cells.push(Cell::default());
    }

    /// Ends the open cell, which stands for as many as `times` beside each other.
    pub(super) fn end_cell(&mut self, times: usize) {
        if !self.is_in_cell() {
            return;
        }
        let cell = self.cells.pop().unwrap_or_default();
        let Some(row) = self.rows.last_mut() else { return self.out().push_str(&cell.words) };
        if cell.words.trim().is_empty() {
            row.empty = row.empty.saturating_add(times);
            return;
        }
        let before = std::mem::take(&mut row.empty);
        row.cells.extend(std::iter::repeat_n(Cell::default(), before));
        row.cells.extend(std::iter::repeat_n(cell, times));
    }

    /// Ends the open row, which stands for as many as `times` under each other.
    pub(super) fn end_row(&mut self, times: usize) {
        let Row { cells, .. } = self.rows.pop().unwrap_or_default();
        let is_page = cells.len() == 1 || cells.iter().any(|cell| cell.is_page || cell.words.trim().lines().count() > LINES);
        let words: Vec<String> = cells.iter().map(|cell| if is_page { cell.words.trim().to_owned() } else { on_one_line(&cell.words) }).collect();
        let told = if is_page { words.into_iter().filter(|words| !words.is_empty()).collect::<Vec<_>>().join("\n") } else { words.join(" | ") };
        let out = self.out();
        new_line(out);
        for _ in 0..if times > WRITTEN_OUT { 1 } else { times } {
            out.push_str(&told);
            new_line(out);
        }
        if times > WRITTEN_OUT && !told.is_empty() {
            out.push_str(&format!("(this row stands there {times} times)\n"));
        }
    }

    /// All of the words. What is open at the end of a file that breaks off is told all the same.
    pub(super) fn close(mut self) -> String {
        let open = self.rows.into_iter().flat_map(|row| row.cells).chain(self.cells.drain(1..)).map(|cell| cell.words).collect::<Vec<_>>();
        let mut out = std::mem::take(&mut self.cells[0].words);
        for words in open {
            new_line(&mut out);
            out.push_str(&words);
        }
        out
    }
}

fn on_one_line(words: &str) -> String {
    words.split('\n').map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ")
}
