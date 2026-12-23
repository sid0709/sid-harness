//! The items of a page's lists: which mark each has, and how it stands to the item's words.

use super::{
    Writer,
    flow::{Flow, Place},
    fonts::of_words,
    lists::{Mark, Sign},
    model::Item,
    styles::letters,
};
use crate::work::page::{
    look::{LEFT, Letters, Look, Margin, RIGHT, Shown},
    tree::At,
};

/// How far a browser keeps a mark from the words, and how far before them it stands at least, in times the letters' size.
const APART: f32 = 0.3;
const BEFORE: f32 = 1.5;

/// The mark of one item.
pub(super) struct Marked {
    sign: Sign,
    /// The number the page counts for it, when the page counts by itself.
    number: Option<i32>,
    /// How far before the words it stands, by what the page says; none when that is left to the browser.
    back: Option<f32>,
    /// The element the page puts there for it, whose words are the mark.
    pub(super) put: Option<At>,
    letters: Letters,
}

impl Writer<'_> {
    /// Lays out an item of a list: its first paragraph has the mark, and all of it stands where its words do.
    pub(super) fn item(&mut self, at: At, look: &Look, place: &Place, flow: &mut Flow) {
        let room = place.room();
        // The mark stands before the words: at their right where they are read from there.
        let start = if look.from_right { place.right + look.padding[RIGHT].of(room).max(0.) } else { place.left + look.padding[LEFT].of(room).max(0.) };
        if let Some(marked) = self.marked(at, room) {
            let within = marked.sign.within;
            let last = marked.number.unwrap_or(0).max(self.page.tree.beside(at).count() as i32);
            let needed = of_words(&marked.sign.mark.said(last), &marked.letters) + APART * look.letters.size;
            let hang = if within { 0. } else { marked.back.unwrap_or(start.min(look.letters.size * BEFORE)).max(needed) };
            let list = self.lists.of(&self.page.tree, at, marked.sign, place.depth, marked.number);
            flow.item = Some(Item { list, depth: place.depth.min(8), hang });
        }
        let inner = Place { depth: place.depth + 1, ..place.clone() };
        self.plain(at, look, &inner, flow);
        // An item with no words has no mark either.
        flow.item = None;
    }

    /// What stands before an item's own words as its mark.
    pub(super) fn marked(&self, at: At, room: f32) -> Option<Marked> {
        let look = self.page.look(at);
        if look.shown != Shown::Item {
            return None;
        }
        let written = |of: &Look| Letters { ground: of.ground.or(of.letters.ground), frame: of.frame().or(of.letters.frame), ..of.letters.clone() };
        let sign = |mark, within, own: Letters| {
            let plain = Letters { ground: None, frame: None, ..look.letters.clone() };
            (Sign { mark, within, letters: letters(&own, Some(&plain)) }, own)
        };
        if let Some((put, said)) = self.page.before(at).filter(|_| &*look.marker == "none") {
            let own = self.page.look(*put);
            let (mark, number) = Mark::own(said)?;
            // The page draws it before the words in one of these ways; else it is the first word of the line.
            let pulled = if let Margin::Room(long) = own.margin[LEFT] { -long.of(room) } else { 0. }.max(-look.first.of(room));
            let side = if look.from_right { RIGHT } else { LEFT };
            let back = if own.lifted || own.aside.is_some() { Some(look.padding[side].of(room).max(pulled)) } else { Some(pulled).filter(|pulled| *pulled > 0.) };
            let (sign, letters) = sign(mark, back.is_none(), written(own));
            return Some(Marked { sign, number, back, put: Some(*put), letters });
        }
        let own = self.page.mark(at);
        let letters = own.map_or_else(|| look.letters.clone(), |(own, _)| written(own));
        let (mark, number) = match own.and_then(|(_, said)| said.as_ref()) {
            Some(said) => Mark::own(said)?,
            None => (Mark::of(&look.marker)?, None),
        };
        let (sign, letters) = sign(mark, look.marked_within, letters);
        Some(Marked { sign, number, back: None, put: None, letters })
    }
}
