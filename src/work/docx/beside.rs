//! What stands side by side on a page: words at both ends of a line stay a line, with a tab between them, and columns become
//! the cells of a table without lines.

use super::{
    Writer,
    flow::{Flow, Place},
    model::{Bit, Block, Cell, Kind, Paragraph, Row, Table},
    wide::{Track, Wide, share},
};
use crate::work::page::{
    css::{split, words},
    look::{self, Align, BOTTOM, LEFT, Look, Margin, RIGHT, Shown, Spread, TOP},
    tree::{At, PAGE},
    value::{Length, Letters, length},
};

impl Writer<'_> {
    pub(super) fn beside(&mut self, at: At, look: &Look, place: &Place, flow: &mut Flow) {
        let items: Vec<At> = self.page.tree.children(at).iter().copied().filter(|child| self.page.look(*child).shown != Shown::None && !self.is_blank(*child)).collect();
        self.side_by_side(at, &items, look, place, flow);
    }

    /// Lays out some of what the element `at` holds side by side, in the way that `look` says.
    pub(super) fn side_by_side(&mut self, at: At, items: &[At], look: &Look, place: &Place, flow: &mut Flow) {
        let (Some(first), Some(last)) = (items.first().copied(), items.last().copied()) else { return };
        let room = place.room();
        let gap = look.gap.of(room).max(0.);
        let wide: Vec<Wide> = items.iter().map(|item| self.wide(*item, room)).collect();
        let tracks = self.tracks(look, items, &wide, room);
        let columns = tracks.len();
        let is_row = columns >= items.len();
        let fits = wide.iter().map(|wide| wide.most).sum::<f32>() + gap * (items.len() - 1) as f32 <= room;
        if is_row && (fits || look.wraps) && items.iter().all(|item| self.is_one_line(*item) && !(look.wraps && !fits && self.page.look(*item).width.is_some())) {
            // The line is what the greatest of them is: a title with its date is a title.
            let main = items.iter().copied().find_map(|item| self.heading(item));
            let (holder, kind) = main.map_or((if self.page.tree.element(first).is_some() { first } else { at }, place.kind), |(at, level)| (at, Kind::Heading(level)));
            let of_last = self.page.look(last);
            let to_ends = items.len() > 1
                && (look.spread == Spread::Apart
                    || of_last.margin[LEFT] == Margin::Rest
                    || self.page.look(first).grows > 0. && of_last.grows == 0.
                    || matches!(tracks.first(), Some(Track::Shares(_))) && !matches!(tracks.last(), Some(Track::Shares(_)))
                    || items.len() == 2 && of_last.align == Align::Right);
            let [above, below] = [TOP, BOTTOM].map(|side| items.iter().map(|item| self.outside(*item, side, room)).fold(0., f32::max));
            let place = Place { kind, ..place.clone() };
            flow.margin(above);
            let line = self.one_line(holder, items, to_ends, gap, look, &place);
            flow.put(Block::Paragraph(line));
            flow.margin(below);
            return;
        }
        if columns == 1 {
            for (number, item) in items.iter().enumerate() {
                flow.margin(if number > 0 { gap } else { 0. });
                self.these(at, &[*item], place, flow);
            }
            return;
        }
        self.columns(items, &tracks, &wide, look, place, flow);
    }

    /// The room an element keeps above it or below, with that of the one thing it holds.
    fn outside(&self, at: At, side: usize, room: f32) -> f32 {
        let own = if let Margin::Room(long) = self.page.look(at).margin[side] { long.of(room).max(0.) } else { 0. };
        let mut seen = self.page.tree.children(at).iter().filter(|child| !self.is_blank(**child));
        match (seen.next(), seen.next()) {
            (Some(only), None) => own.max(self.outside(*only, side, room)),
            _ => own,
        }
    }

    /// The heading an element is, or holds and nothing else.
    fn heading(&self, at: At) -> Option<(At, u8)> {
        let level = self.page.tree.name(at).strip_prefix('h').and_then(|level| level.parse::<u8>().ok()).filter(|level| (1..=6).contains(level));
        level.map(|level| (at, level)).or_else(|| self.page.tree.children(at).iter().find_map(|child| self.heading(*child)))
    }

    /// All of them as one line: the last at its right end, or one after another with room between.
    fn one_line(&mut self, holder: At, items: &[At], to_ends: bool, gap: f32, look: &Look, place: &Place) -> Paragraph {
        let mut bits: Vec<Bit> = Vec::new();
        let room = place.room();
        let mut stops = Vec::new();
        for (number, item) in items.iter().enumerate() {
            let (own, end) = self.bits(&[*item], room);
            if number > 0 {
                if to_ends {
                    let is_last = number + 1 == items.len();
                    let share = number as f32 / (items.len() - 1) as f32;
                    stops.push(if is_last { (Align::Right, place.width - place.right) } else { (Align::Centre, place.left + room * share) });
                    bits.push(Bit::Tab);
                } else {
                    // As many spaces as the room between them is wide, which do not run together.
                    let letters = self.page.look(*item).letters.clone();
                    let spaces = (gap / (letters.size * 0.28)).round().clamp(1., 12.) as usize;
                    let letters = look::Letters { ground: None, frame: None, under: false, strike: false, ..letters };
                    bits.push(Bit::Words { said: format!("{} ", "\u{A0}".repeat(spaces - 1)), letters, link: None });
                }
            }
            bits.extend(own);
            bits.extend(end);
        }
        let mut line = self.paragraph(holder, bits, Vec::new(), place);
        line.setting.stops = stops;
        line.setting.align = match look.spread {
            _ if to_ends => Align::Left,
            Spread::Centre => Align::Centre,
            Spread::End => Align::Right,
            _ => line.setting.align,
        };
        line
    }

    /// How wide each of them says it is: by the columns of a grid, or by how each takes its share of a row.
    fn tracks(&self, look: &Look, items: &[At], wide: &[Wide], room: f32) -> Vec<Track> {
        if look.shown == Shown::Grid {
            let letters = Letters { own: look.letters.size, page: self.page.look(PAGE).letters.size };
            return look.columns.as_deref().map(|columns| tracks(columns, letters, room, look.gap.of(room), items.len())).filter(|tracks| !tracks.is_empty()).unwrap_or_else(|| vec![Track::Shares(1.)]);
        }
        let all = items.iter().zip(wide).map(|(item, wide)| {
            let own = self.page.look(*item);
            match own.width {
                _ if own.grows > 0. => Track::Shares(own.grows),
                Some(_) => Track::Says(Length::Points(own.wide(room).unwrap_or(room))),
                // What is longer than its share is broken into lines; what is short stays as wide as it is.
                None if wide.most > room => Track::Shares(1.),
                None => Track::Own,
            }
        });
        all.collect()
    }

    fn columns(&mut self, items: &[At], tracks: &[Track], wide: &[Wide], look: &Look, place: &Place, flow: &mut Flow) {
        let count = tracks.len();
        let gap = look.gap.of(place.room()).max(0.);
        // Which of them stands in which column, row after row.
        let mut rows: Vec<Vec<(At, usize)>> = vec![Vec::new()];
        let mut taken = 0;
        for item in items {
            let over = self.page.look(*item).over.clamp(1, count);
            if taken + over > count {
                rows.push(Vec::new());
                taken = 0;
            }
            rows.last_mut().expect("a row").push((*item, over));
            taken += over;
        }
        let widest = |column: usize| {
            let mut most = Wide::default();
            for row in &rows {
                let mut at = 0;
                for (item, over) in row {
                    if at == column && *over == 1 {
                        let own = items.iter().position(|one| one == item).map_or(Wide::default(), |at| wide[at]);
                        most = Wide { least: most.least.max(own.least), most: most.most.max(own.most) };
                    }
                    at += over;
                }
            }
            most
        };
        let shared: Vec<(Track, Wide)> = tracks.iter().enumerate().map(|(column, track)| (*track, widest(column))).collect();
        let free = place.room() - gap * (count - 1) as f32;
        let mut widths = share(&shared, free.max(1.), false);
        // The room between two columns is a part of the one before it.
        let last = count - 1;
        widths[..last].iter_mut().for_each(|width| *width += gap);
        let spread = place.room() - widths.iter().sum::<f32>();
        if look.spread == Spread::Apart && spread > 0. && count > 1 {
            widths[..last].iter_mut().for_each(|width| *width += spread / last as f32);
        }
        let below = rows.len() - 1;
        let high = |look: &Look| if let Some(Length::Points(high)) = look.height { high } else { 0. };
        let made = rows.into_iter().enumerate().map(|(number, row)| {
            let least = row.iter().map(|(item, _)| high(self.page.look(*item))).fold(if below == 0 { high(look) } else { 0. }, f32::max);
            let mut from = 0;
            let mut cells: Vec<Cell> = Vec::new();
            for (item, over) in row {
                let width: f32 = widths[from..from + over].iter().sum();
                from += over;
                let between = if from < count { gap } else { 0. };
                let mut cell = self.cell(item, width - between, place, over);
                cell.padding[RIGHT] += between;
                cell.padding[BOTTOM] += if number < below { gap } else { 0. };
                cell.stands = if look.down != Align::Left { look.down } else { cell.stands };
                cells.push(cell);
            }
            if from < count {
                cells.push(Cell::empty(count - from));
            }
            Row { cells, high: least.min(self.tall), ..Row::default() }
        });
        let rows = made.collect();
        flow.put(Block::Table(Table { left: place.left, align: Align::Left, widths, rows, from_right: look.from_right }));
    }

    /// An element as the cell of a table: its lines, its ground and its padding are the cell's.
    pub(super) fn cell(&mut self, at: At, width: f32, place: &Place, over: usize) -> Cell {
        let look = self.page.look(at).clone();
        let line = |side: usize| look.lines[side].map_or(0., |line| line.width);
        let mut padding: [f32; 4] = std::array::from_fn(|side| look.padding[side].of(width).max(0.));
        let ground = look.ground;
        let room = width - padding[LEFT] - padding[RIGHT] - line(LEFT) / 2. - line(RIGHT) / 2.;
        let kind = self.page.tree.name(at).strip_prefix('h').and_then(|level| level.parse().ok()).filter(|level| (1..=6).contains(level)).map_or(place.kind, Kind::Heading);
        let within = Place { ground: ground.or(place.ground), kind, ..Place::column(room.max(4.)) };
        let mut own = Flow::default();
        match self.page.tree.parent(at) {
            // Words that stand beside other things are a column too.
            Some(holder) if self.page.tree.element(at).is_none() => self.these(holder, &[at], &within, &mut own),
            _ => self.laid(at, &look, &within, &mut own),
        }
        // The margin of the last line in a cell is a part of the cell.
        padding[BOTTOM] += own.rest();
        Cell { blocks: own.blocks, lines: look.lines, ground, padding, stands: look.down, ..Cell::empty(over) }
    }
}

/// The columns a grid names: `200px 1fr`, `repeat(3, 1fr)`, `repeat(auto-fit, minmax(120px, 1fr))`.
fn tracks(text: &str, letters: Letters, room: f32, gap: f32, items: usize) -> Vec<Track> {
    let mut out = Vec::new();
    for word in words(text) {
        let low = word.to_ascii_lowercase();
        let Some(inside) = low.strip_prefix("repeat(").and_then(|text| text.strip_suffix(')')) else {
            out.extend((!low.starts_with('[')).then(|| track(&low, letters)));
            continue;
        };
        let (times, of) = inside.split_once(',').unwrap_or(("1", inside));
        let of: Vec<Track> = words(of).into_iter().map(|word| track(word, letters)).collect();
        let times = times.trim().parse().unwrap_or_else(|_| {
            // As many as there is room for, by the least each needs.
            let least = inside.split(['(', ',', ' ', ')']).find_map(|word| length(word, letters)).map_or(room, |least| least.of(room)).max(1.);
            (((room + gap) / (least + gap)) as usize).clamp(1, items.max(1))
        });
        (0..times.min(24)).for_each(|_| out.extend(of.iter().copied()));
    }
    out
}

fn track(text: &str, letters: Letters) -> Track {
    if let Some(share) = text.strip_suffix("fr").and_then(|share| share.trim().parse().ok()) {
        return Track::Shares(share);
    }
    if let Some(inside) = text.strip_prefix("minmax(").and_then(|text| text.strip_suffix(')')) {
        return split(inside, ',').last().map_or(Track::Own, |most| track(most, letters));
    }
    length(text, letters).filter(|long| *long != Length::Points(0.)).map_or(Track::Own, Track::Says)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_columns_of_a_grid_are_read_as_they_are_written() {
        let letters = Letters { own: 10., page: 12. };
        let read = |text: &str| tracks(text, letters, 400., 10., 5);
        let part = |part| Track::Says(Length::Part(part));
        assert_eq!(read("120px 1fr"), [Track::Says(Length::Points(90.)), Track::Shares(1.)]);
        assert_eq!(read("30% auto max-content"), [part(0.3), Track::Own, Track::Own]);
        assert_eq!(read("repeat(2, 1fr 2em)"), [Track::Shares(1.), Track::Says(Length::Points(20.)), Track::Shares(1.), Track::Says(Length::Points(20.))]);
        assert_eq!(read("[start] minmax(0, 2fr) minmax(10px, 50%)"), [Track::Shares(2.), part(0.5)]);
        assert_eq!(read("repeat(auto-fit, minmax(160px, 1fr))"), [Track::Shares(1.); 3], "130 and 120 are 250, a third goes into 400, a fourth does not");
        assert_eq!(read("none"), [Track::Own]);
    }
}
