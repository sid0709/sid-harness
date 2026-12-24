//! The page maps of the history: a page is sent whole once, and stands where it was sent for as long as it tells the page in view.

use super::Memory;
use crate::page::Written;

/// A page map as a look was sent it, after what the history keeps of the look (`Turn::text`).
#[derive(Clone, Debug)]
pub struct SentMap {
    /// The line it came under (`prompt::map_line`).
    pub under: String,
    pub map: Written,
    /// The page has another now, and the map stands only because so much was said after it (`Memory::let_go`).
    pub(super) past: bool,
}

impl SentMap {
    pub fn new(under: String, map: Written) -> SentMap {
        SentMap { under, map, past: false }
    }

    /// What it takes of the history, in bytes.
    pub(super) fn len(&self) -> usize {
        self.under.len() + self.map.text.len() + 2
    }
}

/// A map of the history that still tells the page in view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stands {
    /// The step it was sent with.
    pub step: u32,
    /// What has changed on the page since (`Written::since`); none when nothing has.
    pub changed: Option<String>,
}

impl Memory {
    /// The step whose turn holds a map that still tells the page `map` is of, and what has changed since, if one does. One that is of
    /// another page, or of which too little is left, is let go.
    pub fn stands(&mut self, map: &Written) -> Option<Stands> {
        let held = &self.turns[self.held()?];
        let before = &held.map.as_ref()?.map;
        if before.text == map.text {
            return Some(Stands { step: held.number, changed: None });
        }
        let stands = map.since(before).map(|changed| Stands { step: held.number, changed: Some(changed) });
        if stands.is_none() {
            self.let_go();
        }
        stands
    }

    /// The turn whose map tells the page in view, as far as is known.
    fn held(&self) -> Option<usize> {
        self.turns.iter().rposition(|turn| turn.map.as_ref().is_some_and(|sent| !sent.past))
    }

    /// Lets the map the history holds go, so that the next look is given the page whole. It is taken out of its turn, unless more
    /// has been said since than it is long: without it all of that would be new to the provider, which reads the map back for next
    /// to nothing. (The map of a start page, of 200 characters, had 15 000 tokens read anew, 2026-12-24.) A fold takes it away.
    pub fn let_go(&mut self) {
        let Some(at) = self.held() else { return };
        let since: usize = self.turns[at + 1..].iter().map(|turn| turn.text.len() + turn.answer.len()).sum();
        let turn = &mut self.turns[at];
        match &mut turn.map {
            Some(sent) if since > sent.len() => sent.past = true,
            map => *map = None,
        }
    }
}
