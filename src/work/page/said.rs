//! What a style sheet says of an element, put into its look.

use super::{
    css::{Set, split, words},
    look::{Align, BOTTOM, Caps, Line, Look, Margin, Shift, Shown, Spaces, Spread, Stroke, TOP},
    value::{Letters as Measure, PIXEL, any_colour, colour, length},
};

/// The sides of an element, in the order a sheet names them.
const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

impl Look {
    /// The look with what is said of it, the weaker first. `around` is the look of the element it is in, `page` the size of the
    /// page's letters.
    pub(crate) fn with(mut self, said: &[&Set], around: &Look, page: f32) -> Self {
        let own: Vec<(String, String)> = said.iter().filter(|set| set.name.starts_with("--")).map(|set| (set.name.clone(), set.value.clone())).collect();
        if !own.is_empty() {
            let mut named = (*self.named).clone();
            named.extend(own);
            self.named = named.into();
        }
        let said: Vec<(&str, String)> = said.iter().filter(|set| !set.name.starts_with("--")).map(|set| (set.name.as_str(), self.known(&set.value, 0))).collect();
        // The letters first, their colour and the way they are read: other lengths, lines and sides are told by them.
        for (name, value) in &said {
            self.lettered(name, value, around, page);
            if *name == "direction" {
                self.from_right = value.eq_ignore_ascii_case("rtl");
                self.align = if self.from_right { Align::Right } else { Align::Left };
            }
        }
        let measure = Measure { own: self.letters.size, page };
        for (name, value) in &said {
            self.set(name, value, around, measure);
        }
        self.stands(&said);
        if self.lifted && self.at_right {
            self.aside = Some(Align::Right);
        }
        // The ground of a word goes behind the word, and its lines around it; those of anything else are its own.
        if self.shown == Shown::Inline {
            self.letters.ground = self.ground.or(self.letters.ground);
            self.letters.frame = self.frame().or(self.letters.frame);
            self.letters.under |= self.lines[BOTTOM].is_some() && self.lines[TOP].is_none();
        }
        self
    }

    /// How a box stands and whether it is seen at all, which is said beside its kind and may be said before it.
    fn stands(&mut self, said: &[(&str, String)]) {
        let last = |names: &[&str]| said.iter().rev().find(|(name, _)| names.contains(name)).map(|(_, value)| value.to_ascii_lowercase());
        if let Some(way) = last(&["flex-direction", "flex-flow"]).filter(|_| self.shown == Shown::Row) {
            if way.contains("column") {
                self.shown = Shown::Block;
            }
        }
        if last(&["visibility"]).is_some_and(|seen| seen == "hidden" || seen == "collapse") {
            self.shown = Shown::None;
        }
    }

    /// The value with those it names (`var(--accent, red)`) in their places.
    fn known(&self, value: &str, deep: usize) -> String {
        let Some(at) = value.find("var(").filter(|_| deep < 12) else { return value.to_owned() };
        let after = &value[at + 4..];
        let mut open = 0;
        let end = after.char_indices().find(|(_, sign)| match sign {
            '(' => {
                open += 1;
                false
            }
            ')' if open == 0 => true,
            ')' => {
                open -= 1;
                false
            }
            _ => false,
        });
        let end = end.map_or(after.len(), |(at, _)| at);
        let (name, other) = after[..end].split_once(',').unwrap_or((&after[..end], ""));
        let found = self.named.iter().rev().find(|(known, _)| known == name.trim()).map_or(other.trim(), |(_, value)| value);
        self.known(&format!("{}{found}{}", &value[..at], after.get(end + 1..).unwrap_or("")), deep + 1)
    }

    fn lettered(&mut self, name: &str, value: &str, around: &Look, page: f32) {
        let low = value.to_ascii_lowercase();
        let taken = matches!(low.as_str(), "inherit" | "unset");
        let from = &around.letters;
        let letters = &mut self.letters;
        match name {
            "color" if taken => letters.colour = from.colour,
            "color" => letters.colour = colour(value, from.colour).flatten().unwrap_or(letters.colour),
            "font-size" if taken => letters.size = from.size,
            "font-size" => letters.size = size(&low, from.size, page).unwrap_or(letters.size),
            "font-family" if taken => letters.faces = from.faces.clone(),
            "font-family" => letters.faces = value.into(),
            "font-weight" => {
                letters.bold = match low.as_str() {
                    "bold" | "bolder" => true,
                    "normal" | "lighter" => false,
                    number => number.parse::<f32>().map_or(if taken { from.bold } else { letters.bold }, |weight| weight >= 600.),
                }
            }
            "font-style" => letters.italic = if taken { from.italic } else { low.starts_with("italic") || low.starts_with("oblique") },
            "font" if !taken => self.font(value, around, page),
            _ => {}
        }
    }

    /// `font: italic bold 11pt/1.4 "Name", serif`.
    fn font(&mut self, value: &str, around: &Look, page: f32) {
        let parts = split(value, ',');
        let mut said = words(parts[0]).into_iter();
        let (mut bold, mut italic) = (false, false);
        while let Some(word) = said.next() {
            let low = word.to_ascii_lowercase();
            let (large, line) = low.split_once('/').map_or((low.as_str(), None), |(large, line)| (large, Some(line)));
            if let Some(size) = size(large, around.letters.size, page).filter(|_| low.parse::<f32>().is_err()) {
                self.letters.size = size;
                self.line = line.and_then(|line| height(line, Measure { own: size, page }));
                let first = said.collect::<Vec<_>>().join(" ");
                let faces: Vec<&str> = std::iter::once(first.as_str()).chain(parts[1..].iter().copied()).filter(|face| !face.is_empty()).collect();
                if !faces.is_empty() {
                    self.letters.faces = faces.join(", ").into();
                }
                (self.letters.bold, self.letters.italic) = (bold, italic);
                return;
            }
            bold |= low == "bold" || low == "bolder" || low.parse::<f32>().is_ok_and(|weight| weight >= 600.);
            italic |= low == "italic" || low == "oblique";
        }
    }

    fn set(&mut self, name: &str, value: &str, around: &Look, measure: Measure) {
        let low = value.to_ascii_lowercase();
        let long = |text: &str| length(text, measure);
        let taken = low == "inherit";
        let own = self.letters.colour;
        match name {
            "display" => {
                self.shown = shown(&low).unwrap_or(self.shown);
                self.is_box = low.starts_with("inline-");
            }
            "float" => self.aside = side(&low),
            "position" => self.lifted = low == "absolute" || low == "fixed",
            "right" => self.at_right = long(&low).is_some(),
            "text-align" => self.align = if taken { around.align } else { align(&low, self.from_right).unwrap_or(self.align) },
            "line-height" => self.line = if taken { around.line } else { height(&low, measure) },
            "text-indent" => self.first = long(&low).unwrap_or(self.first),
            "letter-spacing" => self.letters.apart = long(&low).map_or(0., |apart| apart.of(measure.own)),
            "white-space" => {
                self.spaces = match low.as_str() {
                    "pre" | "pre-wrap" | "break-spaces" => Spaces::Kept,
                    "pre-line" => Spaces::Lines,
                    _ => Spaces::Joined,
                }
            }
            "text-transform" => {
                self.letters.caps = match low.as_str() {
                    "uppercase" => Caps::Large,
                    "lowercase" => Caps::Low,
                    "capitalize" => Caps::First,
                    _ => Caps::AsWritten,
                }
            }
            "font-variant" | "font-variant-caps" => {
                if low.contains("small-caps") {
                    self.letters.caps = Caps::Small;
                } else if self.letters.caps == Caps::Small && !taken {
                    self.letters.caps = Caps::AsWritten;
                }
            }
            "text-decoration" | "text-decoration-line" => {
                self.letters.under = low.contains("underline") || taken && around.letters.under;
                self.letters.strike = low.contains("line-through") || taken && around.letters.strike;
            }
            "vertical-align" => {
                self.letters.shift = match low.as_str() {
                    "super" => Shift::Up,
                    "sub" => Shift::Down,
                    _ => self.letters.shift,
                };
                self.down = down(&low).unwrap_or(self.down);
            }
            "align-content" | "align-items" | "align-self" | "caption-side" => self.down = down(&low).unwrap_or(self.down),
            "list-style-position" => self.marked_within = low == "inside",
            "list-style" | "list-style-type" => {
                if name == "list-style" {
                    self.marked_within = words(&low).contains(&"inside");
                }
                if let Some(marker) = words(value).into_iter().find(|word| !matches!(*word, "inside" | "outside") && !word.starts_with("url(")) {
                    self.marker = marker.into();
                }
            }
            "background" | "background-color" => {
                if let Some(ground) = any_colour(value, own) {
                    self.ground = ground;
                } else if low == "none" {
                    self.ground = None;
                }
            }
            // What is drawn over the ground is its first colour here; a picture is left out.
            "background-image" if low.contains("gradient(") => self.ground = any_colour(value, own).flatten().or(self.ground),
            "width" => self.width = long(&low),
            "max-width" => self.most = long(&low),
            "box-sizing" => self.holds_all = if taken { around.holds_all } else { low == "border-box" },
            "table-layout" => self.fixed = low == "fixed",
            "flex-basis" => self.width = long(&low).or(self.width),
            "height" | "min-height" => self.height = long(&low),
            "margin" | "padding" => {
                for (at, word) in four(&low).into_iter().enumerate() {
                    self.space(name == "margin", at, word, measure);
                }
            }
            "border" | "border-width" | "border-color" | "border-style" => {
                let words = if name == "border" { [value; 4] } else { four(value) };
                for (at, word) in words.into_iter().enumerate() {
                    self.line(at, name.strip_prefix("border-").unwrap_or(""), word, measure);
                }
            }
            "break-before" | "page-break-before" => self.page_before = new_page(&low),
            "break-after" | "page-break-after" => self.page_after = new_page(&low),
            "break-inside" | "page-break-inside" => self.whole = low.starts_with("avoid"),
            "justify-content" => {
                self.spread = match low.as_str() {
                    "center" => Spread::Centre,
                    "flex-end" | "end" | "right" => Spread::End,
                    "space-between" | "space-around" | "space-evenly" => Spread::Apart,
                    _ => Spread::Start,
                }
            }
            "flex-wrap" | "flex-flow" => self.wraps = words(&low).iter().any(|word| word.starts_with("wrap")),
            "gap" | "column-gap" | "grid-gap" | "grid-column-gap" => self.gap = words(&low).last().and_then(|gap| long(gap)).unwrap_or(self.gap),
            "grid-template-columns" => self.columns = Some(value.into()),
            "grid-column" | "grid-column-end" => self.over = over(&low),
            "flex-grow" => self.grows = low.parse().unwrap_or(0.),
            "flex" => {
                let said = words(&low);
                self.grows = match said.first().copied().unwrap_or("") {
                    "auto" => 1.,
                    "none" => 0.,
                    first => first.parse().unwrap_or(0.),
                };
                self.width = said.iter().skip(1).filter(|word| word.parse::<f32>().is_err()).find_map(|word| long(word)).or(self.width);
            }
            "content" => self.content = Some(value.to_owned()),
            _ => {
                let Some((what, rest)) = name.split_once('-') else { return };
                // The start and the end of a line are its left and right where lines are read that way.
                let (named, part) = match (rest, self.from_right) {
                    ("inline-start", false) | ("inline-end", true) => ("left", ""),
                    ("inline-end", false) | ("inline-start", true) => ("right", ""),
                    ("block-start", _) => ("top", ""),
                    ("block-end", _) => ("bottom", ""),
                    _ => rest.split_once('-').unwrap_or((rest, "")),
                };
                let Some(at) = SIDES.iter().position(|side| *side == named) else { return };
                match what {
                    "margin" | "padding" => self.space(what == "margin", at, &low, measure),
                    // Its corners are named by its sides too.
                    "border" if matches!(part, "" | "width" | "color" | "style") => self.line(at, part, value, measure),
                    _ => {}
                }
            }
        }
    }

    fn space(&mut self, is_margin: bool, at: usize, value: &str, measure: Measure) {
        let long = length(value, measure);
        match long {
            Some(long) if is_margin => self.margin[at] = Margin::Room(long),
            None if is_margin && value == "auto" => self.margin[at] = Margin::Rest,
            Some(long) => self.padding[at] = long,
            None => {}
        }
    }

    /// What is said of a side's line: all of it, or its width, colour or kind alone.
    fn line(&mut self, at: usize, part: &str, value: &str, measure: Measure) {
        let own = self.letters.colour;
        let low = value.to_ascii_lowercase();
        let wide = |word: &str| match word {
            "thin" => Some(PIXEL),
            "medium" => Some(3. * PIXEL),
            "thick" => Some(5. * PIXEL),
            word => length(word, measure).map(|long| long.of(0.)),
        };
        let kind = |word: &str| match word {
            "solid" | "inset" | "outset" | "groove" | "ridge" => Some(Some(Stroke::Solid)),
            "dashed" => Some(Some(Stroke::Dashed)),
            "dotted" => Some(Some(Stroke::Dotted)),
            "double" => Some(Some(Stroke::Double)),
            "none" | "hidden" => Some(None),
            _ => None,
        };
        let there = self.lines[at];
        let line = |width| Line { width, colour: own, kind: Stroke::Solid };
        self.lines[at] = match part {
            "width" => wide(&low).map_or(there, |width| Some(Line { width, ..there.unwrap_or(line(width)) })),
            "color" => any_colour(value, own).flatten().and_then(|colour| there.map(|there| Line { colour, ..there })).or(there),
            "style" => kind(&low).map_or(there, |kind| kind.map(|kind| Line { kind, ..there.unwrap_or(line(3. * PIXEL)) })),
            _ => {
                let said = words(&low);
                let width = said.iter().find_map(|word| wide(word)).unwrap_or(3. * PIXEL);
                let colour = any_colour(value, own);
                let seen = colour.is_none_or(|colour| colour.is_some());
                said.iter().find_map(|word| kind(word)).flatten().filter(|_| seen).map(|kind| Line { width, colour: colour.flatten().unwrap_or(own), kind })
            }
        }
        .filter(|line| line.width > 0.);
    }
}

fn size(text: &str, around: f32, page: f32) -> Option<f32> {
    let times = match text {
        "xx-small" => 0.5625,
        "x-small" => 0.625,
        "small" => 0.8125,
        "medium" => 1.,
        "large" => 1.125,
        "x-large" => 1.5,
        "xx-large" => 2.,
        "smaller" => return Some(around / 1.2),
        "larger" => return Some(around * 1.2),
        text => return length(text, Measure { own: around, page }).map(|long| long.of(around)).filter(|size| *size > 0.),
    };
    Some(times * 12.)
}

/// The height of a line in times the letters' size.
fn height(text: &str, measure: Measure) -> Option<f32> {
    text.parse().ok().or_else(|| length(text, measure).map(|long| long.of(measure.own) / measure.own)).filter(|times: &f32| *times > 0.)
}

fn shown(text: &str) -> Option<Shown> {
    Some(match text {
        "none" => Shown::None,
        "inline" | "inline-block" | "inline-flex" | "inline-grid" | "contents" | "inline-table" => Shown::Inline,
        "block" | "flow-root" | "table-column" | "table-column-group" => Shown::Block,
        "list-item" => Shown::Item,
        "flex" | "-webkit-flex" | "-webkit-box" => Shown::Row,
        "grid" => Shown::Grid,
        "table" => Shown::Table,
        "table-header-group" => Shown::Rows(true),
        "table-row-group" | "table-footer-group" => Shown::Rows(false),
        "table-row" => Shown::TableRow,
        "table-cell" => Shown::Cell,
        "table-caption" => Shown::Caption,
        _ => return None,
    })
}

fn side(text: &str) -> Option<Align> {
    match text {
        "right" | "inline-end" => Some(Align::Right),
        "left" | "inline-start" => Some(Align::Left),
        _ => None,
    }
}

fn align(text: &str, from_right: bool) -> Option<Align> {
    Some(match text {
        "left" | "-webkit-left" => Align::Left,
        "right" | "-webkit-right" => Align::Right,
        "center" | "-webkit-center" => Align::Centre,
        "justify" => Align::Both,
        "start" if from_right => Align::Right,
        "end" if !from_right => Align::Right,
        "start" | "end" => Align::Left,
        _ => return None,
    })
}

fn down(text: &str) -> Option<Align> {
    match text {
        "top" | "start" | "flex-start" | "stretch" | "baseline" => Some(Align::Left),
        "middle" | "center" => Some(Align::Centre),
        "bottom" | "end" | "flex-end" => Some(Align::Right),
        _ => None,
    }
}

fn new_page(text: &str) -> bool {
    matches!(text, "page" | "always" | "left" | "right" | "recto" | "verso")
}

/// How many columns of a grid something goes over: `span 2`, `1 / 3`, `1 / -1` for all of them.
fn over(text: &str) -> usize {
    if let Some(span) = text.split('/').find_map(|part| part.trim().strip_prefix("span")) {
        return span.trim().parse().unwrap_or(1).max(1);
    }
    let mut ends = text.split('/').map(|end| end.trim().parse::<i32>());
    match (ends.next(), ends.next()) {
        (Some(Ok(from)), Some(Ok(to))) if to > from => (to - from) as usize,
        (Some(Ok(_)), Some(Ok(-1))) => usize::MAX,
        _ => 1,
    }
}

/// The values of the four sides, when fewer are written.
fn four(text: &str) -> [&str; 4] {
    match words(text).as_slice() {
        [] => ["0"; 4],
        [all] => [all; 4],
        [ends, sides] => [ends, sides, ends, sides],
        [top, sides, bottom] => [top, sides, bottom, sides],
        [top, right, bottom, left, ..] => [top, right, bottom, left],
    }
}

#[cfg(test)]
#[path = "tests/said.rs"]
mod tests;
