//! How an element of a page looks once every rule for it is taken together: what a browser calls its computed style, as far as
//! a document has a place for it.

use std::rc::Rc;

use super::value::{Colour, Length};

/// How words are drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Letters {
    /// The names of the fonts, the first that is there to be used.
    pub(crate) faces: Rc<str>,
    pub(crate) size: f32,
    pub(crate) colour: Colour,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) under: bool,
    pub(crate) strike: bool,
    pub(crate) caps: Caps,
    pub(crate) shift: Shift,
    /// How much further apart they stand than the font sets them.
    pub(crate) apart: f32,
    /// The ground behind the words alone, and the line around them.
    pub(crate) ground: Option<Colour>,
    pub(crate) frame: Option<Line>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Caps {
    AsWritten,
    Large,
    Small,
    Low,
    First,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shift {
    None,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Centre,
    Right,
    Both,
}

/// What becomes of the spaces and the ends of lines as they are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spaces {
    Joined,
    Kept,
    /// The ends of lines alone are kept.
    Lines,
}

/// How an element stands on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    None,
    Inline,
    Block,
    Item,
    /// What is in it stands side by side: in one row, or in the columns of a grid.
    Row,
    Grid,
    Table,
    /// A group of a table's rows; `true` for the one that is its head.
    Rows(bool),
    TableRow,
    Cell,
    Caption,
}

/// A line drawn at one side of an element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Line {
    pub(crate) width: f32,
    pub(crate) colour: Colour,
    pub(crate) kind: Stroke,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stroke {
    Solid,
    Dashed,
    Dotted,
    Double,
}

/// The sides of an element, in the order a sheet names them.
pub(crate) const TOP: usize = 0;
pub(crate) const RIGHT: usize = 1;
pub(crate) const BOTTOM: usize = 2;
pub(crate) const LEFT: usize = 3;

/// A side's margin: a length, or whatever room is left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Margin {
    Room(Length),
    Rest,
}

#[derive(Clone, Debug)]
pub(crate) struct Look {
    // What an element takes from the one it is in.
    pub(crate) letters: Letters,
    /// The height of a line, in times the letters' size; none as the font has it.
    pub(crate) line: Option<f32>,
    pub(crate) align: Align,
    pub(crate) spaces: Spaces,
    pub(crate) first: Length,
    /// The mark of a list's items, by its name in a sheet or as the words themselves in quotes.
    pub(crate) marker: Rc<str>,
    /// The mark is the first word of the item's first line, and does not stand before its lines.
    pub(crate) marked_within: bool,
    pub(crate) from_right: bool,
    /// The values the page gives names to (`--accent`).
    pub(super) named: Rc<Vec<(String, String)>>,
    // Its own.
    pub(crate) shown: Shown,
    /// It stands in a line as a box of its own (`inline-block`): what it holds does not run into the words around it.
    pub(crate) is_box: bool,
    pub(crate) margin: [Margin; 4],
    pub(crate) padding: [Length; 4],
    pub(crate) lines: [Option<Line>; 4],
    pub(crate) ground: Option<Colour>,
    pub(crate) width: Option<Length>,
    /// How wide it is at most.
    pub(crate) most: Option<Length>,
    /// What it says as its width is that of its padding and its lines too (`box-sizing`).
    pub(crate) holds_all: bool,
    /// Of a table: its columns are as wide as they say, whatever is in them.
    pub(crate) fixed: bool,
    pub(crate) height: Option<Length>,
    /// It is drawn at the right end of the line it is in, or at the left.
    pub(crate) aside: Option<Align>,
    /// It is taken out of its place, and where to is said by how far it is from the right.
    pub(crate) lifted: bool,
    pub(super) at_right: bool,
    /// A page begins with it, or after it; it is not broken between two.
    pub(crate) page_before: bool,
    pub(crate) page_after: bool,
    pub(crate) whole: bool,
    /// Of what stands side by side in it: how the room is shared, what is between them, whether they go on in a next row, and
    /// the columns as the sheet writes them.
    pub(crate) spread: Spread,
    pub(crate) wraps: bool,
    pub(crate) gap: Length,
    pub(crate) columns: Option<Rc<str>>,
    /// Of one of them: how it takes what room is left, and how many columns it goes over.
    pub(crate) grows: f32,
    pub(crate) over: usize,
    /// Where what a cell holds stands in it, from the top: at the top, the middle or the end.
    pub(crate) down: Align,
    /// What the sheet puts there, as it is written.
    pub(crate) content: Option<String>,
}

/// How the room that is left in a row is shared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spread {
    Start,
    Centre,
    End,
    /// Between them.
    Apart,
}

impl Look {
    /// The line around it, when there is one at every side.
    pub(crate) fn frame(&self) -> Option<Line> {
        self.lines[TOP].filter(|_| self.lines.iter().all(Option::is_some))
    }

    /// What its padding and its lines take at its left and at its right.
    pub(crate) fn sides(&self, room: f32) -> f32 {
        [LEFT, RIGHT].into_iter().map(|side| self.padding[side].of(room).max(0.) + self.lines[side].map_or(0., |line| line.width)).sum()
    }

    /// How wide it is with its padding and its lines, by a width that is said of it.
    pub(crate) fn outer(&self, said: Length, room: f32) -> f32 {
        said.of(room) + if self.holds_all || self.shown == Shown::Table { 0. } else { self.sides(room) }
    }

    /// How wide it says it is, with its padding and its lines: none when it takes what there is, or what it needs.
    pub(crate) fn wide(&self, room: f32) -> Option<f32> {
        [self.width, self.most].into_iter().flatten().map(|said| self.outer(said, room)).filter(|wide| *wide > 0.).reduce(f32::min)
    }

    /// The look of a page that says nothing of it.
    pub(crate) fn plain() -> Self {
        let letters = Letters {
            faces: "serif".into(), size: 12., colour: Colour::BLACK, bold: false, italic: false, under: false, strike: false,
            caps: Caps::AsWritten, shift: Shift::None, apart: 0., ground: None, frame: None,
        };
        let none = Length::Points(0.);
        Self {
            letters, line: None, align: Align::Left, spaces: Spaces::Joined, first: none, marker: "disc".into(), marked_within: false, from_right: false, named: Rc::default(),
            shown: Shown::Inline, is_box: false, margin: [Margin::Room(none); 4], padding: [none; 4], lines: [None; 4], ground: None, width: None, most: None, holds_all: false, fixed: false, height: None, aside: None, lifted: false, at_right: false,
            page_before: false, page_after: false, whole: false, spread: Spread::Start, wraps: false, gap: none, columns: None, grows: 0., over: 1, down: Align::Left, content: None,
        }
    }

    /// The look of what is in this element before anything is said of it.
    pub(crate) fn within(&self) -> Self {
        let own = Self::plain();
        let (ground, frame) = if self.shown == Shown::Inline { (self.letters.ground, self.letters.frame) } else { (None, None) };
        Self {
            letters: Letters { ground, frame, ..self.letters.clone() },
            line: self.line, align: self.align, spaces: self.spaces, first: self.first, marker: self.marker.clone(), marked_within: self.marked_within, from_right: self.from_right, named: self.named.clone(),
            ..own
        }
    }
}
