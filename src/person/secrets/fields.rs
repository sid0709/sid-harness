//! The fields of a page whose words no model is to read, however short they are and however the page writes them: a password box it shows
//! open and a field a detail of the person's was typed into, as the page script marks them (`page_private.js`); a field that shows such a
//! detail where one was typed, on a page loaded again since; and fields that hold one between them.

use zeroize::Zeroizing;

use super::{MIN_SCRUBBED, Observation, PRIVATE, PageBox, Secrets};
use crate::page::PageNode;

/// How far a field may stand from where it was when a value was typed into it, in CSS pixels.
const SLACK: f64 = 2.0;

impl Secrets {
    /// Takes the words of such fields out of a look, and gives back where they are.
    pub(super) fn hide_fields(&self, observation: &mut Observation) -> Vec<PageBox> {
        let mut none = Vec::new();
        let nodes = observation.page.as_mut().map_or(&mut none, |page| &mut page.nodes);
        for node in nodes.iter().filter(|node| node.veiled == Some(false)) {
            self.typed_over(&observation.url, place_of(node));
        }
        let places = self.typed_on(&observation.url);
        let again = |node: &PageNode| node.veiled.is_none() && node.takes_words() && places.iter().any(|place| near(place, &place_of(node))) && self.holds(&node.value);
        let mut hidden: Vec<usize> = (0..nodes.len()).filter(|at| nodes[*at].veiled == Some(true) || again(&nodes[*at])).collect();
        hidden.extend(self.between(nodes));
        let mut boxes: Vec<PageBox> = Vec::new();
        for at in hidden {
            let node = &mut nodes[at];
            if node.name == node.value {
                node.name = self.without(&node.name);
            }
            node.value = self.without(&node.value);
            if node.w > 0.0 && node.h > 0.0 && !boxes.contains(&place_of(node)) {
                boxes.push(place_of(node));
            }
        }
        // Words read off the picture say what stands in the field too.
        for node in nodes.iter_mut().filter(|node| node.is_seen()) {
            if boxes.iter().any(|place| overlap(place, &place_of(node))) {
                node.name = PRIVATE.to_owned();
            }
        }
        if let Some(focus) = &mut observation.focus {
            let at = match (focus.x, focus.y, focus.w, focus.h) {
                (Some(x), Some(y), Some(w), Some(h)) => Some(PageBox { x, y, w, h }),
                _ => None,
            };
            if focus.veiled || at.is_some_and(|at| boxes.iter().any(|place| near(place, &at))) {
                if focus.label == focus.value {
                    focus.label = self.without(&focus.label);
                }
                focus.value = self.without(&focus.value);
                boxes.extend(at.filter(|at| !boxes.iter().any(|place| near(place, at))));
            }
        }
        boxes
    }

    /// The words of such a field as a model may read them: those around the values it holds, when it is seen where these are, else none.
    fn without(&self, text: &str) -> String {
        let clean = self.cleaned(text);
        if text.is_empty() || clean != text { clean } else { PRIVATE.to_owned() }
    }

    /// A text with every value taken out, also one too short to be looked for in the whole of a page: that one where it stands as a word.
    fn cleaned(&self, text: &str) -> String {
        let mut out = self.scrub_text(text);
        for value in self.held().values().filter(|value| (1..MIN_SCRUBBED).contains(&value.chars().count())) {
            for at in words(&out, value).into_iter().rev() {
                out.replace_range(at..at + value.len(), PRIVATE);
            }
        }
        out
    }

    /// Whether a field's words are a value, hold one or are a part of one.
    fn holds(&self, text: &str) -> bool {
        let part = Zeroizing::new(core(text));
        !part.is_empty() && (self.cleaned(text) != text || self.held().values().any(|value| Zeroizing::new(core(value)).contains(part.as_str())))
    }

    /// The fields next to each other that hold a value between them: a card's number in four, a code with one for each of its characters.
    /// Two that hold a name between them are the first and the last name, which the run may well have been told.
    fn between(&self, nodes: &[PageNode]) -> Vec<usize> {
        let fields: Vec<(usize, Zeroizing<String>)> = nodes.iter().enumerate().filter(|(_, node)| node.takes_words()).map(|(at, node)| (at, Zeroizing::new(core(&node.value)))).collect();
        let mut found = Vec::new();
        for value in self.held().values().map(|value| Zeroizing::new(core(value))).filter(|value| value.chars().count() >= MIN_SCRUBBED) {
            for first in 0..fields.len() {
                let mut rest = value.as_str();
                let mut last = first;
                while let Some((_, part)) = fields.get(last)
                    && !part.is_empty()
                    && let Some(left) = rest.strip_prefix(part.as_str())
                {
                    rest = left;
                    last += 1;
                }
                let run = &fields[first..last];
                let number = value.contains(|c: char| c.is_ascii_digit()) || run.iter().all(|(_, part)| part.chars().count() == 1);
                if rest.is_empty() && run.len() > 1 && number {
                    found.extend(run.iter().map(|(at, _)| *at));
                }
            }
        }
        found
    }
}

fn place_of(node: &PageNode) -> PageBox {
    PageBox { x: node.x, y: node.y, w: node.w, h: node.h }
}

/// Whether two boxes are one field's.
pub(super) fn near(one: &PageBox, other: &PageBox) -> bool {
    [(one.x, other.x), (one.y, other.y), (one.w, other.w), (one.h, other.h)].iter().all(|(one, other)| (one - other).abs() <= SLACK)
}

fn overlap(one: &PageBox, other: &PageBox) -> bool {
    one.x < other.x + other.w && other.x < one.x + one.w && one.y < other.y + other.h && other.y < one.y + one.h
}

/// A text's letters and digits, which are the same however it is spaced and written.
fn core(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Where `word` stands in `text` by itself, in any case.
fn words(text: &str, word: &str) -> Vec<usize> {
    let apart = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
    let (low, wanted) = (text.to_ascii_lowercase(), word.to_ascii_lowercase());
    low.match_indices(&wanted).map(|(at, _)| at).filter(|at| apart(text[..*at].chars().next_back()) && apart(text[at + word.len()..].chars().next())).collect()
}

#[cfg(test)]
mod tests;
