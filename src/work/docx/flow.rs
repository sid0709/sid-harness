//! What stands one under another, from the elements of a page: paragraphs as they are filled, with the room between them as a
//! browser leaves it, lists, lines across and boxes.

use super::{
    Writer,
    model::{Bit, Block, Cell, Item, Kind, Paragraph, Row, Setting, Table},
    styles::LINE,
};
use crate::work::page::{
    look::{Align, BOTTOM, LEFT, Letters, Line, Look, Margin, RIGHT, Shown, Spread, Stroke, TOP},
    tree::{At, What},
    value::{Colour, Length, PIXEL},
};

/// The furthest Word draws a paragraph's line from its words.
const FURTHEST: f32 = 31.;

/// Where something is laid out: how wide its column is, and how far from its edges it begins and ends.
#[derive(Clone)]
pub(super) struct Place {
    pub(super) width: f32,
    pub(super) left: f32,
    pub(super) right: f32,
    pub(super) kind: Kind,
    /// The ground that is drawn there already.
    pub(super) ground: Option<Colour>,
    /// How many lists it is in.
    pub(super) depth: u8,
}

impl Place {
    pub(super) fn column(width: f32) -> Self {
        Self { width, left: 0., right: 0., kind: Kind::Text, ground: None, depth: 0 }
    }

    pub(super) fn room(&self) -> f32 {
        (self.width - self.left - self.right).max(1.)
    }
}

/// The blocks laid out so far, and what waits for the next one.
#[derive(Default)]
pub(super) struct Flow {
    pub(super) blocks: Vec<Block>,
    /// The room before the next block: what is there for sure, and the widest of the margins that meet there.
    sure: f32,
    margin: f32,
    new_page: bool,
    names: Vec<String>,
    pub(super) item: Option<Item>,
    /// What stands at the right end of the next line.
    pub(super) aside: Vec<Bit>,
    /// The room before the first of them.
    pub(super) top: f32,
}

impl Flow {
    pub(super) fn margin(&mut self, room: f32) {
        self.margin = self.margin.max(room);
    }

    /// Room that no margin goes into: padding, and what has a height of its own.
    pub(super) fn padding(&mut self, room: f32) {
        if room > 0. {
            self.sure += std::mem::take(&mut self.margin) + room;
        }
    }

    /// The room that waits, taken.
    pub(super) fn rest(&mut self) -> f32 {
        std::mem::take(&mut self.sure) + std::mem::take(&mut self.margin)
    }

    pub(super) fn put(&mut self, mut block: Block) {
        let room = self.rest();
        let new_page = std::mem::take(&mut self.new_page);
        if let Some(first) = block.first() {
            first.setting.new_page |= new_page;
            first.names.append(&mut self.names);
        }
        if let (Block::Paragraph(paragraph), Some(item)) = (&mut block, self.item.take()) {
            paragraph.item = Some(item);
        }
        // Word adds the room after one to the room before the next or takes the larger, by its version: only one of the two
        // is said. A heading has it before it, as whoever edits the document expects.
        match (self.blocks.last_mut(), &mut block) {
            (Some(Block::Paragraph(last)), Block::Paragraph(next)) if matches!(next.kind, Kind::Heading(_)) => {
                last.setting.after = 0.;
                next.setting.before = room;
            }
            (Some(Block::Paragraph(last)), _) => last.setting.after = room,
            (Some(Block::Table(_)), Block::Paragraph(next)) => next.setting.before = room,
            (Some(Block::Table(_)), Block::Table(_)) => self.blocks.push(Block::Paragraph(thin(room.max(1.)))),
            (None, Block::Paragraph(next)) => (self.top, next.setting.before) = (room, room),
            (None, Block::Table(_)) => self.top = room,
        }
        self.blocks.push(block);
    }

    /// Draws the line above what was laid out from this place on. The room before the first of them, wherever it was put, is
    /// that outside of the line and that within it.
    fn line_above(&mut self, from: usize, line: Line, outside: f32, place: &Place) {
        if from == 0 {
            self.top = outside;
        }
        let (before, laid) = self.blocks.split_at_mut(from);
        let last = if let Some(Block::Paragraph(last)) = before.last_mut() { Some(&mut last.setting.after) } else { None };
        match &mut laid[0] {
            Block::Paragraph(first) => {
                let room = last.filter(|after| **after > 0.).unwrap_or(&mut first.setting.before);
                let within = *room - outside - line.width;
                *room = outside;
                first.setting.lines[TOP] = Some((line, within.clamp(1., FURTHEST)));
            }
            // A table has no line above that goes further than its cells.
            Block::Table(_) => {
                let mut ruled = ruled(line, place);
                ruled.setting.after = if let Some(after) = last { std::mem::replace(after, outside) - outside - line.width } else { 0. };
                self.blocks.insert(from, Block::Paragraph(ruled));
            }
        }
    }
}

/// A paragraph with nothing in it, this high: two tables that meet are one to Word.
fn thin(high: f32) -> Paragraph {
    let look = Look::plain();
    let mut letters = look.letters.clone();
    letters.size = 1.;
    let setting = Setting { before: (high - 1.2).max(0.), ..Setting::of(&look) };
    Paragraph { kind: Kind::Text, setting, letters, bits: Vec::new(), item: None, names: Vec::new() }
}

/// A line across, with nothing in it.
fn ruled(line: Line, place: &Place) -> Paragraph {
    let mut paragraph = thin(0.);
    paragraph.setting.left = place.left;
    paragraph.setting.right = place.right;
    paragraph.setting.lines[TOP] = Some((line, 0.));
    paragraph
}

impl Writer<'_> {
    /// Lays out what an element holds, one under another.
    pub(super) fn inside(&mut self, at: At, place: &Place, flow: &mut Flow) {
        let mark = self.marked(at, place.room()).and_then(|marked| marked.put);
        let children: Vec<At> = self.page.tree.children(at).iter().copied().filter(|child| Some(*child) != mark).collect();
        self.these(at, &children, place, flow);
    }

    /// Lays out some of what the element `at` holds, one under another: the words and what stands among them as lines, the rest
    /// each as it is.
    pub(super) fn these(&mut self, at: At, children: &[At], place: &Place, flow: &mut Flow) {
        let mut line = Vec::new();
        self.run(at, children, &mut line, place, flow);
        self.end_line(&mut line, at, place, flow);
    }

    /// Goes over them, with `line` as what the last line so far holds.
    fn run(&mut self, at: At, children: &[At], line: &mut Vec<At>, place: &Place, flow: &mut Flow) {
        let mut rest = children.iter().copied().filter(|child| self.page.look(*child).shown != Shown::None).peekable();
        while let Some(child) = rest.next() {
            let look = self.page.look(child);
            if self.is_in_line(child) {
                line.push(child);
                continue;
            }
            // Boxes at the sides, or in a line, one after another, stand beside each other.
            let stands = |at: At| (self.page.look(at).aside.is_some() || self.page.look(at).is_box) && !self.is_in_line(at);
            if stands(child) {
                let mut boxes = vec![child];
                while let Some(next) = rest.next_if(|next| self.is_blank(*next) || stands(*next)) {
                    boxes.extend(Some(next).filter(|next| !self.is_blank(*next)));
                }
                if boxes.len() > 1 {
                    self.end_line(line, at, place, flow);
                    self.at_sides(at, boxes, place, flow);
                    continue;
                }
            }
            // A box drawn at the right of what comes next, or of the line before it, is the end of that line.
            if look.aside == Some(Align::Right) && self.is_one_line(child) {
                let (bits, end) = self.bits(&[child], place.room());
                flow.aside.extend(bits.into_iter().chain(end));
                continue;
            }
            // An element among the words that holds more than a line: its first words go on with the line before it.
            if look.shown == Shown::Inline && look.aside.is_none() && !look.is_box {
                let own = self.page.tree.children(child).to_vec();
                self.run(at, &own, line, place, flow);
                continue;
            }
            self.end_line(line, at, place, flow);
            self.block(child, place, flow);
        }
    }

    /// Lays out boxes that stand at the left and at the right.
    fn at_sides(&mut self, at: At, boxes: Vec<At>, place: &Place, flow: &mut Flow) {
        let (right, mut left): (Vec<At>, Vec<At>) = boxes.into_iter().partition(|one| self.page.look(*one).aside == Some(Align::Right));
        let spread = if right.is_empty() { Spread::Start } else { Spread::Apart };
        // The first at the right is the furthest there.
        left.extend(right.into_iter().rev());
        let mut row = self.page.look(at).within();
        (row.shown, row.spread, row.wraps) = (Shown::Row, spread, true);
        self.side_by_side(at, &left, &row, place, flow);
    }

    fn end_line(&mut self, line: &mut Vec<At>, at: At, place: &Place, flow: &mut Flow) {
        let (bits, end) = self.bits(&std::mem::take(line), place.room());
        let end: Vec<_> = flow.aside.drain(..).chain(end).collect();
        if bits.is_empty() && end.is_empty() {
            return;
        }
        let paragraph = self.paragraph(at, bits, end, place);
        flow.put(Block::Paragraph(paragraph));
    }

    /// A paragraph of the element `at`, with what stands at its right end.
    pub(super) fn paragraph(&self, at: At, mut bits: Vec<Bit>, end: Vec<Bit>, place: &Place) -> Paragraph {
        let look = self.page.look(at);
        let mut setting = Setting { left: place.left, right: place.right, first: look.first.of(place.room()), ..Setting::of(look) };
        setting.with_next = matches!(place.kind, Kind::Heading(_));
        if !end.is_empty() {
            if bits.is_empty() {
                setting.align = Align::Right;
            } else {
                setting.align = Align::Left;
                setting.stops.push((Align::Right, place.width - place.right));
                bits.push(Bit::Tab);
            }
            bits.extend(end);
        }
        // The height of a line is told in times of what is highest in it, and a picture would be given room by that.
        if bits.iter().any(|bit| matches!(bit, Bit::Picture { side: None, height, .. } if *height > look.letters.size * 1.5)) {
            setting.line = Some(LINE);
        }
        let letters = Letters { ground: None, frame: None, ..look.letters.clone() };
        Paragraph { kind: place.kind, setting, letters, bits, item: None, names: Vec::new() }
    }

    /// Lays out one element that stands by itself.
    pub(super) fn block(&mut self, at: At, place: &Place, flow: &mut Flow) {
        let look = self.page.look(at).clone();
        let room = place.room();
        flow.new_page |= look.page_before;
        if let Some(name) = self.page.tree.element(at).and_then(|element| element.id.clone()).filter(|name| self.places.contains(name)) {
            flow.names.push(name);
        }
        let margin = |side: usize| if let Margin::Room(long) = look.margin[side] { long.of(room).max(0.) } else { 0. };
        flow.margin(margin(TOP));
        let mut inner = Place { left: place.left + margin(LEFT), right: place.right + margin(RIGHT), ..place.clone() };
        // What says how wide it is leaves the rest free, on both sides alike when both margins take what is left.
        if let Some(width) = look.wide(room).filter(|width| look.shown != Shown::Table && *width < inner.room() - 1.) {
            let free = inner.room() - width;
            match (look.margin[LEFT], look.margin[RIGHT]) {
                (Margin::Rest, Margin::Rest) => {
                    inner.left += free / 2.;
                    inner.right += free / 2.;
                }
                (Margin::Rest, _) => inner.left += free,
                _ => inner.right += free,
            }
        }
        match (self.page.tree.name(at), look.shown) {
            ("hr", _) => self.rule(&look, &inner, flow),
            (_, Shown::Table) => self.table(at, &inner, flow),
            (_, Shown::Item) => {
                self.item(at, &look, &inner, flow);
            }
            _ => self.plain(at, &look, &inner, flow),
        }
        flow.margin(margin(BOTTOM));
        flow.new_page |= look.page_after;
    }

    /// Lays out an element with its lines, its ground and its padding.
    pub(super) fn plain(&mut self, at: At, look: &Look, place: &Place, flow: &mut Flow) {
        let room = place.room();
        let line = |side: usize| look.lines[side].map_or(0., |line| line.width);
        let padding: [f32; 4] = std::array::from_fn(|side| look.padding[side].of(room).max(0.));
        let mut inner = Place { left: place.left + line(LEFT) + padding[LEFT], right: place.right + line(RIGHT) + padding[RIGHT], ..place.clone() };
        match self.page.tree.name(at).strip_prefix('h').and_then(|level| level.parse::<u8>().ok()) {
            Some(level) if (1..=6).contains(&level) => inner.kind = Kind::Heading(level),
            _ if matches!(self.page.tree.name(at), "figcaption") => inner.kind = Kind::Caption,
            _ => {}
        }
        // White is the paper itself, but for what stands on another ground.
        let ground = look.ground.filter(|ground| place.ground.unwrap_or(Colour::WHITE) != *ground);
        if (ground.is_some() || look.lines[LEFT].is_some() && look.lines[RIGHT].is_some()) && !self.wrappers.contains(&at) {
            return self.boxed(at, look, ground, padding, &inner, flow);
        }
        let from = flow.blocks.len();
        let outside = flow.sure + flow.margin;
        flow.padding(padding[TOP] + line(TOP));
        self.laid(at, look, &inner, flow);
        if self.wrappers.contains(&at) {
            flow.padding(padding[BOTTOM]);
            return;
        }
        if flow.blocks.len() == from {
            // Nothing is in it: a line across the page, or room that is kept free.
            if look.lines[TOP].or(look.lines[BOTTOM]).is_some() {
                self.rule(look, &inner, flow);
            } else if let Some(Length::Points(high)) = look.height {
                flow.padding(high);
            }
            return;
        }
        let laid = &mut flow.blocks[from..];
        for side in [LEFT, RIGHT] {
            let Some(line) = look.lines[side] else { continue };
            for block in laid.iter_mut() {
                if let Block::Paragraph(one) = block && one.setting.left == inner.left {
                    one.setting.lines[side] = Some((line, padding[side].clamp(1., FURTHEST)));
                }
            }
        }
        if look.whole {
            let last = laid.len() - 1;
            laid[..last].iter_mut().for_each(|block| {
                if let Block::Paragraph(paragraph) = block {
                    paragraph.setting.with_next = true;
                }
            });
        }
        if let Some(line) = look.lines[TOP] {
            flow.line_above(from, line, outside, &inner);
        }
        match (look.lines[BOTTOM], flow.blocks.last()) {
            (Some(line), Some(Block::Paragraph(_))) => {
                let within = flow.rest() + padding[BOTTOM];
                if let Some(Block::Paragraph(last)) = flow.blocks.last_mut() {
                    last.setting.lines[BOTTOM] = Some((line, within.clamp(1., FURTHEST)));
                }
            }
            (Some(line), _) => {
                flow.padding(padding[BOTTOM]);
                flow.put(Block::Paragraph(ruled(line, &inner)));
            }
            _ => flow.padding(padding[BOTTOM]),
        }
    }

    /// Lays out what an element holds by how it stands: side by side, or one under another.
    pub(super) fn laid(&mut self, at: At, look: &Look, place: &Place, flow: &mut Flow) {
        match look.shown {
            Shown::Row | Shown::Grid => self.beside(at, look, place, flow),
            _ => self.inside(at, place, flow),
        }
    }

    /// Lays out an element on a ground of its own, or with a line around it: one paragraph has both itself, and more are kept
    /// together as the one cell of a table.
    fn boxed(&mut self, at: At, look: &Look, ground: Option<Colour>, padding: [f32; 4], place: &Place, flow: &mut Flow) {
        let mut own = Flow::default();
        let within = Place { ground: ground.or(place.ground), kind: place.kind, depth: place.depth, ..Place::column(place.room()) };
        self.laid(at, look, &within, &mut own);
        let room = own.rest();
        match own.blocks.as_mut_slice() {
            // A bar of colour, or room that is kept free.
            [] => match look.height {
                Some(Length::Points(_)) if ground.is_some() => self.rule(look, place, flow),
                Some(Length::Points(high)) => flow.padding(high),
                _ => {}
            },
            [Block::Paragraph(one)] if one.item.is_none() && one.setting.lines == [None; 4] && one.setting.ground.is_none() => {
                one.setting.left += place.left;
                one.setting.right += place.right;
                one.setting.stops.iter_mut().for_each(|(_, stop)| *stop += place.left);
                one.setting.ground = ground;
                // The ground goes as far as the margins of what is on it.
                let mut padding = padding;
                padding[TOP] += std::mem::take(&mut one.setting.before);
                padding[BOTTOM] += room;
                for side in [TOP, RIGHT, BOTTOM, LEFT] {
                    // A ground goes as far as the lines around it: without one, a line of its own colour stands there.
                    let hidden = ground.filter(|_| padding[side] >= 1.).map(|colour| Line { width: 0.5, colour, kind: Stroke::Solid });
                    one.setting.lines[side] = look.lines[side].or(hidden).map(|line| (line, padding[side].clamp(1., FURTHEST)));
                }
                own.blocks.drain(..).for_each(|block| flow.put(block));
            }
            _ => {
                let mut padding = padding;
                padding[BOTTOM] += room;
                let cell = Cell { blocks: own.blocks, lines: look.lines, ground, padding, stands: look.down, ..Cell::empty(1) };
                let outer = place.left - padding[LEFT];
                let width = place.room() + padding[LEFT] + padding[RIGHT];
                let row = Row { cells: vec![cell], whole: look.whole, ..Default::default() };
                flow.put(Block::Table(Table { left: outer.max(0.), align: Align::Left, widths: vec![width], rows: vec![row], from_right: look.from_right }));
            }
        }
    }

    /// A line across the page.
    fn rule(&mut self, look: &Look, place: &Place, flow: &mut Flow) {
        let ground = look.ground.map(|colour| {
            let high = if let Some(Length::Points(high)) = look.height { high } else { PIXEL };
            Line { width: high, colour, kind: Stroke::Solid }
        });
        let Some(line) = look.lines[BOTTOM].or(ground).or(look.lines[TOP]) else { return };
        flow.put(Block::Paragraph(ruled(line, place)));
    }

    /// Whether something stands among the words of a line: words, and an element with nothing in it that stands by itself.
    pub(super) fn is_in_line(&self, at: At) -> bool {
        match self.page.tree.what(at) {
            What::Words(_) | What::Drawing(_) => true,
            What::Element(_) => self.page.look(at).shown == Shown::Inline && self.page.tree.children(at).iter().all(|child| self.page.look(*child).shown == Shown::None || self.is_in_line(*child)),
        }
    }
}
