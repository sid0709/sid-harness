//! A table of a page as Word's: its cells in their columns and rows, each with its own lines and ground.

use super::{
    Writer,
    flow::{Flow, Place},
    model::{Block, Cell, Down, Kind, Row, Table},
    wide::{Track, Wide, share},
};
use crate::work::page::{
    look::{Align, BOTTOM, LEFT, Look, Margin, RIGHT, Shown, TOP},
    tree::At,
    value::Length,
};

/// A row of the page's table: what it is in, and its cells by the column each begins in.
struct Laid {
    at: At,
    cells: Vec<At>,
    /// The group of rows it is in, when it is in one.
    group: Option<At>,
    head: bool,
    spots: Vec<Spot>,
}

/// How many columns the rows have. One cell that goes over more than there are goes over all of them.
fn columns(rows: &[Laid]) -> usize {
    let wide = |rows: &mut dyn Iterator<Item = &Laid>| rows.flat_map(|row| &row.spots).map(|spot| spot.column + spot.over).max();
    wide(&mut rows.iter().filter(|row| row.spots.len() > 1)).or_else(|| wide(&mut rows.iter()).map(|_| 1)).unwrap_or(0)
}

/// A place in a row: a cell of it, or the part of one that comes down from above.
#[derive(Clone, Copy)]
struct Spot {
    at: At,
    column: usize,
    over: usize,
    down: Down,
    /// It is the last row the cell goes down to.
    ends: bool,
}

impl Writer<'_> {
    pub(super) fn table(&mut self, at: At, place: &Place, flow: &mut Flow) {
        let look = self.page.look(at).clone();
        let captions = self.page.tree.children(at).iter().copied().filter(|child| self.page.look(*child).shown == Shown::Caption);
        let (below, above): (Vec<At>, Vec<At>) = captions.partition(|caption| [look.down, self.page.look(*caption).down].contains(&Align::Right));
        // What stands in a table outside of its cells is shown before it, as a browser shows it.
        let stray = self.stray(at);
        self.these(at, &stray, &Place { kind: Kind::Text, ..place.clone() }, flow);
        let rows = self.rows(at);
        let count = columns(&rows);
        if count == 0 {
            above.into_iter().chain(below).for_each(|caption| self.block(caption, place, flow));
            return;
        }
        let room = place.room();
        let said = look.width.and(look.wide(room));
        let named = self.named_columns(at);
        let whole = said.unwrap_or(room);
        let columns: Vec<(Track, Wide)> = (0..count).map(|column| {
            // A table whose columns are fixed looks no further than its first row, and shares the rest alike.
            let (own, wide) = self.column(if look.fixed && said.is_some() { &rows[..1] } else { &rows }, column, whole);
            let named = named.get(column).copied().flatten().map(Track::Says);
            (if look.fixed && said.is_some() && own == Track::Own { named.unwrap_or(Track::Shares(1.)) } else if own == Track::Own { named.unwrap_or(own) } else { own }, wide)
        }).collect();
        // A table that does not say how wide it is takes what its cells need, those that ask for a part of it as much as makes
        // that part wide enough.
        let (mut parts, mut others, mut needed) = (0., 0., 0f32);
        for (track, wide) in &columns {
            match track {
                Track::Says(Length::Part(part)) if *part > 0. => {
                    parts += part;
                    needed = needed.max(wide.most / part);
                }
                Track::Says(long) => others += long.of(room),
                _ => others += wide.most,
            }
        }
        let needed = needed.max(others / (1f32 - parts).max(0.01));
        let whole = said.unwrap_or(needed.min(look.wide(room).unwrap_or(room))).min(room).max(8.);
        let widths = share(&columns, whole, true);
        let align = match (look.margin[LEFT], look.margin[RIGHT]) {
            (Margin::Rest, Margin::Rest) => Align::Centre,
            (Margin::Rest, _) => Align::Right,
            _ => Align::Left,
        };
        // A caption is as wide as its table.
        let free = (room - widths.iter().sum::<f32>()).max(0.);
        let (left, right) = match align {
            Align::Centre => (free / 2., free / 2.),
            Align::Right => (free, 0.),
            _ => (0., free),
        };
        let beside = Place { kind: Kind::Caption, left: place.left + left, right: place.right + right, ..place.clone() };
        for caption in above {
            self.block(caption, &beside, flow);
            if let Some(Block::Paragraph(last)) = flow.blocks.last_mut() {
                last.setting.with_next = true;
            }
        }
        let last = rows.len() - 1;
        let made = rows.iter().enumerate().map(|(number, row)| {
            let ends = [number == 0, false, number == last, false];
            let cells = self.cells(at, row, &widths, count, ends, place);
            let high = Some(row.at).filter(|row| *row != at).into_iter().chain(row.spots.iter().filter(|spot| spot.down == Down::Alone).map(|spot| spot.at));
            let high = high.filter_map(|at| if let Some(Length::Points(high)) = self.page.look(at).height { Some(high) } else { None }).fold(0., f32::max);
            Row { head: row.head, whole: self.page.look(row.at).whole, high: high.min(self.tall), cells }
        });
        let rows = made.collect();
        flow.put(Block::Table(Table { left: place.left, align, widths, rows, from_right: look.from_right }));
        below.into_iter().for_each(|caption| self.block(caption, &beside, flow));
    }

    /// What a table holds that is no part of one.
    fn stray(&self, table: At) -> Vec<At> {
        let (tree, shown) = (&self.page.tree, |at: &At| self.page.look(*at).shown);
        let mut found = Vec::new();
        let mut look = |at: At, parts: &[At]| {
            found.extend(tree.children(at).iter().copied().filter(|child| shown(child) != Shown::None && !self.is_blank(*child) && !parts.contains(child)));
        };
        let of = |at: At, is_part: &dyn Fn(Shown) -> bool| -> Vec<At> { tree.children(at).iter().copied().filter(|child| is_part(shown(child))).collect() };
        let is_row = |shown: Shown| shown == Shown::TableRow;
        let own = of(table, &|shown| matches!(shown, Shown::TableRow | Shown::Rows(_) | Shown::Cell | Shown::Caption));
        look(table, &own);
        let groups: Vec<At> = own.iter().copied().filter(|at| matches!(shown(at), Shown::Rows(_))).collect();
        let mut rows: Vec<At> = own.iter().copied().filter(|at| is_row(shown(at))).collect();
        for group in groups {
            let parts = of(group, &is_row);
            look(group, &parts);
            rows.extend(parts);
        }
        for row in rows {
            look(row, &of(row, &|shown| shown == Shown::Cell));
        }
        found
    }

    /// The rows of a table, its head first and its foot last wherever they are written, each cell where it stands.
    fn rows(&self, table: At) -> Vec<Laid> {
        let tree = &self.page.tree;
        let mut rows: Vec<Laid> = Vec::new();
        let mut feet = Vec::new();
        let row = |at: At, group: Option<At>, head: bool| {
            let cells = tree.children(at).iter().copied().filter(|at| self.page.look(*at).shown == Shown::Cell).collect();
            Laid { at, cells, group, head, spots: Vec::new() }
        };
        for child in tree.children(table) {
            match self.page.look(*child).shown {
                Shown::TableRow => rows.push(row(*child, None, false)),
                // Cells that stand in no row are one together.
                Shown::Cell => match rows.last_mut().filter(|row| row.at == table) {
                    Some(row) => row.cells.push(*child),
                    None => rows.push(Laid { at: table, cells: vec![*child], group: None, head: false, spots: Vec::new() }),
                },
                Shown::Rows(head) => {
                    let own = tree.children(*child).iter().filter(|at| self.page.look(**at).shown == Shown::TableRow).map(|at| row(*at, Some(*child), head));
                    if tree.name(*child) == "tfoot" { feet.extend(own) } else { rows.extend(own) }
                }
                _ => {}
            }
        }
        rows.extend(feet);
        rows.sort_by_key(|row| !row.head);
        // Cells that go down into the rows below: the spot, and how many rows are left of it.
        let mut open: Vec<(Spot, usize)> = Vec::new();
        for number in 0..rows.len() {
            // They end with their part of the table, however many rows they ask for.
            if number > 0 && rows[number].group != rows[number - 1].group {
                open.clear();
                rows[number - 1].spots.iter_mut().for_each(|spot| spot.ends = true);
            }
            let row = &mut rows[number];
            for (spot, left) in &mut open {
                *left -= 1;
                row.spots.push(Spot { down: Down::GoesOn, ends: *left == 0, ..*spot });
            }
            open.retain(|(_, left)| *left > 0);
            let mut column = 0;
            for cell in &row.cells {
                let number = |name: &str| tree.element(*cell).and_then(|cell| cell.attribute(name)).and_then(|number| number.trim().parse::<usize>().ok());
                while let Some(taken) = row.spots.iter().find(|spot| (spot.column..spot.column + spot.over).contains(&column)) {
                    column = taken.column + taken.over;
                }
                let over = number("colspan").unwrap_or(1).clamp(1, 60);
                let down = number("rowspan").unwrap_or(1).clamp(1, 5_000);
                let spot = Spot { at: *cell, column, over, down: if down > 1 { Down::Begins } else { Down::Alone }, ends: down == 1 };
                row.spots.push(spot);
                if down > 1 {
                    open.push((spot, down - 1));
                }
                column += over;
            }
            row.spots.sort_by_key(|spot| spot.column);
        }
        if let Some(last) = rows.last_mut() {
            last.spots.iter_mut().for_each(|spot| spot.ends = true);
        }
        // A first row of nothing but heads is the head of the table, said so or not.
        if let [first, _, ..] = rows.as_mut_slice() {
            first.head |= !first.spots.is_empty() && first.spots.iter().all(|spot| tree.name(spot.at) == "th");
        }
        rows
    }

    /// How wide the table says its columns are, apart from its cells (`<col width="30%">`).
    fn named_columns(&self, table: At) -> Vec<Option<Length>> {
        let tree = &self.page.tree;
        let mut out = Vec::new();
        let groups = tree.children(table).iter().flat_map(|at| if tree.name(*at) == "colgroup" && !tree.children(*at).is_empty() { tree.children(*at).to_vec() } else { vec![*at] });
        for at in groups.filter(|at| matches!(tree.name(*at), "col" | "colgroup")) {
            let over = tree.element(at).and_then(|element| element.attribute("span")).and_then(|over| over.trim().parse::<usize>().ok()).unwrap_or(1);
            out.extend(std::iter::repeat_n(self.page.look(at).width, over.clamp(1, 60)));
        }
        out
    }

    /// How wide a column says it is, and how wide what is in it is.
    fn column(&self, rows: &[Laid], column: usize, room: f32) -> (Track, Wide) {
        let mut wide = Wide::default();
        let mut says = None;
        for spot in rows.iter().flat_map(|row| &row.spots).filter(|spot| spot.column == column && spot.over == 1 && spot.down != Down::GoesOn) {
            let look = self.page.look(spot.at);
            // A part is one of the table, the cell's own padding with it.
            says = says.or(look.width.map(|said| if let Length::Points(_) = said { Length::Points(look.outer(said, room)) } else { said }));
            let own = self.wide(spot.at, room).plus(1.);
            wide = Wide { least: wide.least.max(own.least), most: wide.most.max(own.most) };
        }
        (says.map_or(Track::Own, Track::Says), wide)
    }

    /// The cells of a row. A line of the row, of its group or of the table is one of the cells that stand at that edge.
    fn cells(&mut self, table_at: At, row: &Laid, widths: &[f32], count: usize, ends: [bool; 4], place: &Place) -> Vec<Cell> {
        let of_row = if row.at == table_at { Look::plain() } else { self.page.look(row.at).clone() };
        let table = self.page.look(table_at).clone();
        let of_group = row.group.map(|at| self.page.look(at).clone());
        let ground = of_row.ground.or(of_group.as_ref().and_then(|group| group.ground)).or(table.ground);
        let place = Place { ground: ground.or(place.ground), kind: Kind::Text, depth: place.depth, ..Place::column(0.) };
        let mut cells: Vec<Cell> = Vec::new();
        let mut column = 0;
        for spot in &row.spots {
            if spot.column > column {
                cells.push(Cell { ground, ..Cell::empty(spot.column - column) });
            }
            let over = spot.over.min(count - spot.column);
            let width: f32 = widths[spot.column..spot.column + over].iter().sum();
            let mut cell = if spot.down == Down::GoesOn { self.under(spot.at, over) } else { self.cell(spot.at, width, &place, over) };
            cell.down = spot.down;
            cell.ground = cell.ground.or(ground);
            let at_edge = [ends[TOP], spot.column + over == count, ends[BOTTOM], spot.column == 0];
            for side in [TOP, RIGHT, BOTTOM, LEFT] {
                let of_row = of_row.lines[side].filter(|_| side == TOP || side == BOTTOM || at_edge[side]);
                let of_table = table.lines[side].filter(|_| at_edge[side]);
                cell.lines[side] = cell.lines[side].or(of_row).or(of_table);
            }
            // A cell that goes on below has its end there.
            if spot.down != Down::Alone && !spot.ends {
                cell.lines[BOTTOM] = None;
            }
            if spot.down == Down::GoesOn {
                cell.lines[TOP] = None;
            }
            cells.push(cell);
            column = spot.column + over;
        }
        if column < count {
            cells.push(Cell { ground, ..Cell::empty(count - column) });
        }
        cells
    }

    /// The part of a cell that comes down from the row above: its look, and nothing in it.
    fn under(&self, at: At, over: usize) -> Cell {
        let look = self.page.look(at);
        Cell { lines: look.lines, ground: look.ground, ..Cell::empty(over) }
    }
}
