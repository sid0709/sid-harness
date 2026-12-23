//! A document as Word keeps one: paragraphs and tables one after another, each with how it is set. Lengths are in points.

use crate::work::page::{
    look::{Align, Letters, Line, Look},
    value::Colour,
};

#[derive(Debug)]
pub(super) enum Block {
    Paragraph(Paragraph),
    Table(Table),
}

/// What a paragraph is, which is the style it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Kind {
    Text,
    Heading(u8),
    Caption,
}

#[derive(Debug)]
pub(super) struct Paragraph {
    pub(super) kind: Kind,
    pub(super) setting: Setting,
    /// The look of the words when nothing more is said of them.
    pub(super) letters: Letters,
    pub(super) bits: Vec<Bit>,
    pub(super) item: Option<Item>,
    /// The names links lead here by.
    pub(super) names: Vec<String>,
}

impl Paragraph {
    /// Whether it only keeps other things apart, or draws a line.
    pub(super) fn is_thin(&self) -> bool {
        self.bits.is_empty() && self.letters.size <= 1.
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Setting {
    pub(super) align: Align,
    /// How far from the edges of its column, and how much further the first line begins.
    pub(super) left: f32,
    pub(super) right: f32,
    pub(super) first: f32,
    pub(super) before: f32,
    pub(super) after: f32,
    /// The height of its lines, in times the letters' size.
    pub(super) line: Option<f32>,
    /// The lines around it, and how far each is from the words.
    pub(super) lines: [Option<(Line, f32)>; 4],
    pub(super) ground: Option<Colour>,
    /// Where the words after a tab stand: how they are set there, and how far from the left edge of the column.
    pub(super) stops: Vec<(Align, f32)>,
    pub(super) with_next: bool,
    pub(super) whole: bool,
    pub(super) new_page: bool,
    pub(super) from_right: bool,
}

impl Setting {
    pub(super) fn of(look: &Look) -> Self {
        Self {
            align: look.align,
            left: 0.,
            right: 0.,
            first: 0.,
            before: 0.,
            after: 0.,
            line: look.line,
            lines: [None; 4],
            ground: None,
            stops: Vec::new(),
            with_next: false,
            whole: look.whole,
            new_page: false,
            from_right: look.from_right,
        }
    }
}

/// An item of a list: which list, how deep it is in others, and how far its mark stands before its words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Item {
    pub(super) list: usize,
    pub(super) depth: u8,
    pub(super) hang: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Bit {
    Words { said: String, letters: Letters, link: Option<Link> },
    Break,
    Tab,
    /// One of the document's pictures, by its place among them. One that stands at a side has the words beside it.
    Picture { at: usize, width: f32, height: f32, side: Option<Align>, link: Option<Link> },
    /// The number of the page, or how many there are.
    Number { all: bool, letters: Letters },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Link {
    Out(String),
    /// To a place in the document, by its name.
    In(String),
}

#[derive(Debug)]
pub(super) struct Table {
    pub(super) left: f32,
    pub(super) align: Align,
    pub(super) widths: Vec<f32>,
    pub(super) rows: Vec<Row>,
    pub(super) from_right: bool,
}

#[derive(Debug, Default)]
pub(super) struct Row {
    /// It is said again at the top of each page the table goes on to.
    pub(super) head: bool,
    pub(super) whole: bool,
    /// How high it is at least.
    pub(super) high: f32,
    pub(super) cells: Vec<Cell>,
}

#[derive(Debug)]
pub(super) struct Cell {
    /// How many columns it goes over.
    pub(super) over: usize,
    pub(super) down: Down,
    pub(super) blocks: Vec<Block>,
    pub(super) lines: [Option<Line>; 4],
    pub(super) ground: Option<Colour>,
    pub(super) padding: [f32; 4],
    /// Where in it its words stand: at the top, the middle or the bottom.
    pub(super) stands: Align,
}

/// How a cell stands to those above and below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Down {
    Alone,
    /// It goes on in the rows after it.
    Begins,
    /// It is part of the one above.
    GoesOn,
}

impl Cell {
    pub(super) fn empty(over: usize) -> Self {
        Self { over, down: Down::Alone, blocks: Vec::new(), lines: [None; 4], ground: None, padding: [0.; 4], stands: Align::Left }
    }
}

impl Block {
    /// The first paragraph of it, that of a table's first cell for a table.
    pub(super) fn first(&mut self) -> Option<&mut Paragraph> {
        match self {
            Self::Paragraph(paragraph) => Some(paragraph),
            Self::Table(table) => table.rows.first_mut()?.cells.first_mut()?.blocks.first_mut()?.first(),
        }
    }
}
