//! How wide words are, near enough to share a row among its columns: there is no font here to measure them with.

use super::{Writer, fonts::of_words};
use crate::work::page::{
    look::{Letters, Look, Shown, Spaces, TOP},
    tree::{At, What},
    value::Length,
};

/// How wide something is when nothing in it is broken that need not be: its longest word, and its longest line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Wide {
    pub(super) least: f32,
    pub(super) most: f32,
}

impl Wide {
    fn or(self, other: Self) -> Self {
        Self { least: self.least.max(other.least), most: self.most.max(other.most) }
    }

    pub(super) fn plus(self, more: f32) -> Self {
        Self { least: self.least + more, most: self.most + more }
    }
}

impl Writer<'_> {
    /// How wide what an element holds is, with what it keeps free at its sides. `room` is what it can take at most.
    pub(super) fn wide(&self, at: At, room: f32) -> Wide {
        let page = self.page;
        let look = page.look(at);
        match page.tree.what(at) {
            _ if look.shown == Shown::None => Wide::default(),
            What::Words(words) => wide_words(words, &look.letters, look.spaces),
            What::Drawing(_) => Wide { least: look.letters.size, most: look.letters.size },
            What::Element(element) => {
                let is_picture = element.name == "img";
                if let Some(said @ Length::Points(_)) = look.width.filter(|_| look.shown != Shown::Table) {
                    let width = look.wide(room).unwrap_or_else(|| look.outer(said, room));
                    return Wide { least: width, most: width }.or(if is_picture { Wide::default() } else { Wide { least: self.within(at, room).least, most: 0. } });
                }
                let own = if is_picture { Wide { least: 36., most: 200. } } else { self.within(at, room).plus(look.sides(room)) };
                let most = look.most.map_or(f32::INFINITY, |most| look.outer(most, room));
                Wide { least: own.least.min(most), most: own.most.min(most) }
            }
        }
    }

    /// How wide what is within an element is: the longest of its lines, or all that stands side by side.
    fn within(&self, at: At, room: f32) -> Wide {
        let page = self.page;
        let look = page.look(at);
        let along = matches!(look.shown, Shown::Row | Shown::Grid | Shown::TableRow);
        let mut whole = Wide::default();
        let mut line = Wide::default();
        for child in page.tree.children(at) {
            let own = self.wide(*child, room);
            if along && page.tree.element(*child).is_some() {
                line = Wide { least: line.least + own.least, most: line.most + own.most + look.gap.of(room) };
            } else if page.tree.name(*child) == "br" {
                whole = whole.or(std::mem::take(&mut line));
            } else if self.is_in_line(*child) || page.look(*child).aside.is_some() {
                line = Wide { least: line.least.max(own.least), most: line.most + own.most };
            } else {
                whole = whole.or(std::mem::take(&mut line)).or(own);
            }
        }
        whole.or(line)
    }

    /// Whether all that an element holds is one line of words, with nothing around it that a line has no place for.
    pub(super) fn is_one_line(&self, at: At) -> bool {
        let page = self.page;
        let look = page.look(at);
        match page.tree.what(at) {
            What::Words(_) | What::Drawing(_) => true,
            What::Element(element) => {
                if matches!(element.name.as_str(), "br" | "hr") || !matches!(look.shown, Shown::Inline | Shown::Block | Shown::Row | Shown::None) || look.spaces == Spaces::Kept || is_box(look) {
                    return look.shown == Shown::None;
                }
                let seen: Vec<At> = page.tree.children(at).iter().copied().filter(|child| page.look(*child).shown != Shown::None && !self.is_blank(*child)).collect();
                let apart = look.shown != Shown::Row && seen.len() > 1 && seen.iter().any(|child| !self.is_in_line(*child));
                !apart && seen.iter().all(|child| self.is_one_line(*child))
            }
        }
    }

    /// Whether it is nothing but the spaces between two elements.
    pub(super) fn is_blank(&self, at: At) -> bool {
        matches!(self.page.tree.what(at), What::Words(words) if words.chars().all(|sign| matches!(sign, ' ' | '\t' | '\n' | '\r' | '\u{c}')))
    }
}

/// Whether an element is drawn as a box, and not as words with a ground or a line around them: a line has no place for one.
fn is_box(look: &Look) -> bool {
    let has_line = look.lines.iter().any(Option::is_some);
    let is_roomy = look.padding[TOP].of(0.) > 5. || look.grows > 0. || look.width.is_some() || look.height.is_some();
    has_line && look.frame().is_none() && look.shown != Shown::Inline || (has_line || look.ground.is_some()) && is_roomy
}

fn wide_words(words: &str, letters: &Letters, spaces: Spaces) -> Wide {
    let least = words.split_whitespace().map(|word| of_words(word, letters)).fold(0., f32::max);
    if spaces != Spaces::Joined {
        return Wide { least, most: words.lines().map(|line| of_words(line, letters)).fold(0., f32::max) };
    }
    let joined = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let ends = [words.starts_with(char::is_whitespace), words.ends_with(char::is_whitespace)].into_iter().filter(|end| *end && !joined.is_empty()).count();
    Wide { least, most: of_words(&joined, letters) + of_words(" ", letters) * ends as f32 }
}

/// Shares a width among columns: what says how wide it is gets that, the others by what is in them, as a browser does.
pub(super) fn share(columns: &[(Track, Wide)], whole: f32, fill: bool) -> Vec<f32> {
    let mut out: Vec<f32> = columns
        .iter()
        .map(|(track, wide)| match track {
            Track::Says(long) => long.of(whole).max(1.),
            Track::Shares(_) => 0.,
            Track::Own => wide.most,
        })
        .collect();
    let shares: f32 = columns.iter().map(|(track, _)| if let Track::Shares(share) = track { *share } else { 0. }).sum();
    let own = |out: &[f32]| -> f32 { columns.iter().zip(out).map(|((track, _), width)| if matches!(track, Track::Own) { *width } else { 0. }).sum() };
    let said: f32 = columns.iter().zip(&out).map(|((track, _), width)| if matches!(track, Track::Says(_)) { *width } else { 0. }).sum();
    // What shares the rest needs its longest word at least.
    let needed: f32 = columns.iter().map(|(track, wide)| if matches!(track, Track::Shares(_)) { wide.least } else { 0. }).sum();
    let free = (whole - said - needed).max(0.);
    let most = own(&out);
    if most > free {
        let least: f32 = columns.iter().map(|(track, wide)| if matches!(track, Track::Own) { wide.least.min(wide.most) } else { 0. }).sum();
        for ((track, wide), width) in columns.iter().zip(&mut out) {
            if matches!(track, Track::Own) {
                let least_own = wide.least.min(wide.most);
                *width = if least >= free || most <= least { least_own * free / least.max(1.) } else { least_own + (wide.most - least_own) * (free - least) / (most - least) };
            }
        }
    } else if fill && shares == 0. && most > 0. {
        for ((track, _), width) in columns.iter().zip(&mut out) {
            if matches!(track, Track::Own) {
                *width *= free / most;
            }
        }
    } else if fill && shares == 0. && said > 0. && said < whole {
        out.iter_mut().for_each(|width| *width *= whole / said);
    }
    let rest = (whole - said - own(&out)).max(needed);
    for ((track, _), width) in columns.iter().zip(&mut out) {
        if let Track::Shares(share) = track {
            *width = rest * share / shares;
        }
    }
    let sum: f32 = out.iter().sum();
    // Columns that say more than there is are made narrower together.
    if sum > whole + 0.5 {
        out.iter_mut().for_each(|width| *width *= whole / sum);
    }
    out.iter_mut().for_each(|width| *width = width.max(4.));
    out
}

/// How a column says its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Track {
    Says(Length),
    /// A share of what the others leave.
    Shares(f32),
    /// As wide as what is in it.
    Own,
}
