//! The words of a line and what stands among them, its spaces joined as a browser joins them.

use super::{
    Writer,
    model::{Bit, Link},
    pictures::Asked,
};
use crate::work::page::{
    look::{Align, Caps, LEFT, Letters, Line, Look, Margin, RIGHT, Shown, Spaces},
    tree::{At, What},
    value::{Colour, Length},
};

/// A line as it is filled.
#[derive(Default)]
struct Filled {
    bits: Vec<Bit>,
    /// What floats to its right end.
    end: Vec<Bit>,
    /// The words so far end with a space: another one adds nothing.
    spaced: bool,
    /// It is itself what floats to the end of another.
    end_only: bool,
    /// The letters of a line that was ended with nothing in it.
    free: Option<Letters>,
}

/// What a line's words have from the elements around them within the line.
#[derive(Clone)]
struct Around {
    link: Option<Link>,
    ground: Option<Colour>,
    frame: Option<Line>,
    room: f32,
}

impl Writer<'_> {
    /// The line that these make together, and what stands at its right end.
    pub(super) fn bits(&mut self, among: &[At], room: f32) -> (Vec<Bit>, Vec<Bit>) {
        let mut line = Filled::default();
        for at in among {
            // A link may hold much more than a line, and all of it leads there.
            let link = std::iter::successors(self.page.tree.parent(*at), |up| self.page.tree.parent(*up)).find_map(|up| self.leads(up));
            self.among(*at, &Around { link, ground: None, frame: None, room }, &mut line);
        }
        let end = ended(std::mem::take(&mut line.end));
        (line.ended(), end)
    }

    fn among(&mut self, at: At, around: &Around, line: &mut Filled) {
        let page = self.page;
        let look = page.look(at);
        if look.shown == Shown::None {
            return;
        }
        match page.tree.what(at) {
            What::Words(words) => line.words(words, &look.letters, look.spaces, around),
            What::Drawing(drawing) => self.picture(at, Asked::Drawing(drawing), around, line),
            What::Element(element) => {
                if look.aside == Some(Align::Right) && !line.end_only && element.name != "img" {
                    let mut own = Filled { end_only: true, ..Filled::default() };
                    self.among(at, around, &mut own);
                    line.end.extend(ended(own.bits));
                    return;
                }
                let mut inner = around.clone();
                // What stands by itself does not run into the words before it, nor does what keeps room at its sides.
                let outside = page.tree.parent(at).map_or(&look.letters, |parent| &page.look(parent).letters);
                let [before, after] = [LEFT, RIGHT].map(|side| look.shown != Shown::Inline || keeps_apart(look, side, around.room));
                if before {
                    line.apart(outside, around);
                }
                if look.shown != Shown::Inline {
                    inner.ground = look.ground.or(around.ground);
                    inner.frame = look.frame().or(around.frame);
                }
                match element.name.as_str() {
                    "br" => {
                        line.free = Some(look.letters.clone());
                        return line.bits_end(Bit::Break);
                    }
                    "img" => {
                        if let Some(name) = element.attribute("src") {
                            self.picture(at, Asked::Named(&name), &inner, line);
                        }
                        return;
                    }
                    "input" | "select" | "textarea" => return line.words(&self.held(at), &look.letters, Spaces::Joined, &inner),
                    _ => inner.link = self.leads(at).or(inner.link),
                }
                for child in page.tree.children(at) {
                    self.among(*child, &inner, line);
                }
                if after {
                    line.apart(outside, around);
                }
            }
        }
    }

    /// Where an element that is a link leads: to a page, a mail or a telephone, or to a place in the document. Anything else
    /// is words alone.
    fn leads(&self, at: At) -> Option<Link> {
        let to = self.page.tree.element(at).filter(|element| element.name == "a")?.attribute("href")?;
        let to = to.trim();
        if let Some(name) = to.strip_prefix('#') {
            return self.places.contains(name).then(|| Link::In(name.to_owned()));
        }
        let kind = to.split_once(':')?.0.to_ascii_lowercase();
        matches!(kind.as_str(), "http" | "https" | "mailto" | "tel").then(|| Link::Out(to.to_owned()))
    }

    /// What a control of a form holds, as it would be seen on paper.
    fn held(&self, at: At) -> String {
        let Some(element) = self.page.tree.element(at) else { return String::new() };
        let kind = element.attribute("type").unwrap_or_default().to_ascii_lowercase();
        match (element.name.as_str(), kind.as_str()) {
            ("input", "checkbox") => if element.has("checked") { "☑" } else { "☐" }.into(),
            ("input", "radio") => if element.has("checked") { "◉" } else { "○" }.into(),
            ("input", "hidden" | "password" | "file" | "image") => String::new(),
            ("input", _) => element.attribute("value").unwrap_or_default().into_owned(),
            ("select", _) => {
                let options: Vec<At> = (at..self.page.tree.len()).filter(|one| self.page.tree.name(*one) == "option" && self.is_in(*one, at)).collect();
                let chosen = options.iter().find(|one| self.page.tree.element(**one).is_some_and(|one| one.has("selected"))).or(options.first());
                chosen.map(|one| self.page.words(*one)).unwrap_or_default()
            }
            _ => self.page.words(at),
        }
    }

    fn is_in(&self, at: At, holder: At) -> bool {
        std::iter::successors(self.page.tree.parent(at), |up| self.page.tree.parent(*up)).any(|up| up == holder)
    }

    fn picture(&mut self, at: At, asked: Asked, around: &Around, line: &mut Filled) {
        let look = self.page.look(at);
        let shown = self.page.tree.element(at).and_then(|element| element.attribute("alt")).unwrap_or_default().into_owned();
        // A height in parts is one of what holds the picture, which nothing here says.
        let high = if let Some(Length::Points(high)) = look.height { Some(high) } else { None };
        let size = [look.width.map(|width| width.of(around.room)), high];
        let most = look.most.map_or(f32::INFINITY, |most| most.of(around.room)).min(around.room);
        match self.pictures.take(asked, &shown, size, most) {
            Some((at, [width, height])) => line.bits_end(Bit::Picture { at, width, height, side: look.aside, link: around.link.clone() }),
            // What it shows is said in its place, as a browser does.
            None => line.words(&shown, &look.letters, look.spaces, around),
        }
    }
}

impl Filled {
    fn words(&mut self, words: &str, letters: &Letters, spaces: Spaces, around: &Around) {
        let mut letters = letters.clone();
        letters.ground = letters.ground.or(around.ground);
        letters.frame = letters.frame.or(around.frame);
        let mut said = String::new();
        for sign in words.chars() {
            let is_space = matches!(sign, ' ' | '\t' | '\n' | '\r' | '\u{c}');
            match (sign, spaces) {
                // Signs a document cannot hold, and those that only say where a line may break.
                (sign, _) if sign.is_control() && !is_space || matches!(sign, '\r' | '\u{AD}' | '\u{200B}' | '\u{FEFF}' | '\u{FFFE}' | '\u{FFFF}') => {}
                ('\n', Spaces::Kept | Spaces::Lines) => {
                    self.said(&mut said, &letters, around);
                    self.bits_end(Bit::Break);
                }
                ('\t', Spaces::Kept) => {
                    self.said(&mut said, &letters, around);
                    self.bits.push(Bit::Tab);
                    self.spaced = false;
                }
                (sign, Spaces::Kept) => {
                    said.push(sign);
                    self.spaced = false;
                }
                _ if is_space => {
                    // A line begins with no space, and two are one.
                    if !self.spaced && !(self.bits.is_empty() && said.is_empty()) {
                        said.push(' ');
                    }
                    self.spaced = true;
                }
                (sign, _) => {
                    said.push(sign);
                    self.spaced = false;
                }
            }
        }
        self.said(&mut said, &letters, around);
    }

    fn said(&mut self, said: &mut String, letters: &Letters, around: &Around) {
        if said.is_empty() {
            return;
        }
        let said = match letters.caps {
            Caps::Low => std::mem::take(said).to_lowercase(),
            Caps::First => first_large(&std::mem::take(said)),
            _ => std::mem::take(said),
        };
        match self.bits.last_mut() {
            Some(Bit::Words { said: before, letters: same, link }) if same == letters && *link == around.link => before.push_str(&said),
            _ => self.bits.push(Bit::Words { said, letters: letters.clone(), link: around.link.clone() }),
        }
    }

    /// The line without what is not seen at its end. One that was ended with nothing in it is seen: it is a line kept free.
    fn ended(self) -> Vec<Bit> {
        let breaks = self.bits.iter().filter(|bit| **bit == Bit::Break).count();
        let mut bits = ended(self.bits);
        if let Some(letters) = self.free.filter(|_| bits.is_empty() && breaks > 0) {
            bits.extend(std::iter::repeat_n(Bit::Break, breaks - 1));
            bits.push(Bit::Words { said: "\u{A0}".into(), letters, link: None });
        }
        bits
    }

    /// A break or a picture. After a break a line begins, which no space does.
    fn bits_end(&mut self, bit: Bit) {
        self.spaced = bit == Bit::Break;
        self.bits.push(bit);
    }

    /// A space between what stands by itself and the words before it.
    fn apart(&mut self, letters: &Letters, around: &Around) {
        self.words(" ", letters, Spaces::Joined, around);
    }
}

/// Whether an element keeps enough room at its side to be read apart from what is there.
fn keeps_apart(look: &Look, side: usize, room: f32) -> bool {
    let margin = if let Margin::Room(long) = look.margin[side] { long.of(room) } else { 0. };
    margin + look.padding[side].of(room) > 1.5
}

/// The line without the spaces and the breaks at its end, which are not seen there.
fn ended(mut bits: Vec<Bit>) -> Vec<Bit> {
    while let Some(last) = bits.last_mut() {
        match last {
            Bit::Break => {
                bits.pop();
            }
            Bit::Words { said, .. } => {
                said.truncate(said.trim_end_matches(' ').len());
                if !said.is_empty() {
                    break;
                }
                bits.pop();
            }
            _ => break,
        }
    }
    bits
}

/// Each word with its first letter large.
fn first_large(words: &str) -> String {
    let mut begins = true;
    let mut out = String::with_capacity(words.len());
    for sign in words.chars() {
        if begins && sign.is_alphabetic() {
            out.extend(sign.to_uppercase());
        } else {
            out.push(sign);
        }
        begins = sign.is_whitespace();
    }
    out
}
