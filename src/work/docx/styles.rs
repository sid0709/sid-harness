//! How words and paragraphs are set, as Word writes it: the styles of the document, and what differs from them.

use std::collections::BTreeMap;

use super::{
    fonts,
    model::{Block, Kind, Paragraph},
};
use crate::{
    browse::markdown::escape,
    work::page::look::{Align, Caps, Letters, Line, Look, Shift, Stroke},
};

/// How much higher than its letters a font's own line is, about: Word tells the height of a line by that, a page by the
/// letters.
pub(super) const LINE: f32 = 1.17;

/// How a kind of paragraph is set when nothing more is said of it.
#[derive(Clone, Debug)]
pub(super) struct Style {
    pub(super) letters: Letters,
    pub(super) align: Align,
    pub(super) before: f32,
    pub(super) after: f32,
    pub(super) line: Option<f32>,
}

/// The styles of a document, each as its first paragraph has it, so that whoever changes the style changes the document.
pub(super) struct Styles(BTreeMap<Kind, Style>);

impl Styles {
    pub(super) fn of(body: &Look, blocks: &[Block]) -> Self {
        let mut found: BTreeMap<Kind, Style> = BTreeMap::new();
        let mut rooms: Vec<((f32, f32), usize)> = Vec::new();
        each(blocks, &mut |paragraph| {
            let setting = &paragraph.setting;
            let room = (setting.before, setting.after);
            if paragraph.kind != Kind::Text {
                let style = || Style { letters: paragraph.letters.clone(), align: setting.align, before: room.0, after: room.1, line: setting.line };
                found.entry(paragraph.kind).or_insert_with(style);
            } else if paragraph.item.is_none() && !paragraph.bits.is_empty() {
                match rooms.iter_mut().find(|(known, _)| *known == room) {
                    Some((_, times)) => *times += 1,
                    None => rooms.push((room, 1)),
                }
            }
        });
        // The room most paragraphs of the text have is that of the text.
        let (before, after) = rooms.iter().rev().max_by_key(|(_, times)| *times).map_or((0., 0.), |(room, _)| *room);
        let letters = Letters { ground: None, frame: None, ..body.letters.clone() };
        found.insert(Kind::Text, Style { letters, align: body.align, before, after, line: body.line });
        Self(found)
    }

    pub(super) fn style(&self, kind: Kind) -> &Style {
        self.0.get(&kind).unwrap_or(&self.0[&Kind::Text])
    }

    /// The styles as Word keeps them.
    pub(super) fn written(&self) -> String {
        let text = self.style(Kind::Text);
        let mut out = String::new();
        for (kind, style) in &self.0 {
            let (id, name, more) = match kind {
                Kind::Text => ("Normal".to_owned(), "Normal".to_owned(), String::new()),
                Kind::Heading(level) => (format!("Heading{level}"), format!("heading {level}"), "<w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/>".to_owned()),
                Kind::Caption => ("Caption".to_owned(), "caption".to_owned(), "<w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"35\"/>".to_owned()),
            };
            let default = if *kind == Kind::Text { " w:default=\"1\"" } else { "" };
            let keep = if matches!(kind, Kind::Heading(_)) { "<w:keepNext/><w:keepLines/>" } else { "" };
            let level = if let Kind::Heading(level) = kind { format!("<w:outlineLvl w:val=\"{}\"/>", level - 1) } else { String::new() };
            let letters = if *kind == Kind::Text { letters(&style.letters, None) } else { letters(&style.letters, Some(&text.letters)) };
            out.push_str(&format!(
                "<w:style w:type=\"paragraph\"{default} w:styleId=\"{id}\"><w:name w:val=\"{name}\"/>{more}<w:qFormat/><w:pPr>{keep}{}<w:jc w:val=\"{}\"/>{level}</w:pPr><w:rPr>{letters}</w:rPr></w:style>",
                spacing(style.before, style.after, style.line),
                aligned(style.align, false),
            ));
        }
        out
    }
}

fn each(blocks: &[Block], work: &mut impl FnMut(&Paragraph)) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => work(paragraph),
            Block::Table(table) => table.rows.iter().flat_map(|row| &row.cells).for_each(|cell| each(&cell.blocks, work)),
        }
    }
}

/// Twentieths of a point, the unit of most of Word's lengths.
pub(super) fn twips(points: f32) -> i32 {
    (points * 20.).round() as i32
}

pub(super) fn aligned(align: Align, from_right: bool) -> &'static str {
    match (align, from_right) {
        // In a paragraph that is read from the right, Word's left is where its lines begin.
        (Align::Left, false) | (Align::Right, true) => "left",
        (Align::Right, false) | (Align::Left, true) => "right",
        (Align::Centre, _) => "center",
        (Align::Both, _) => "both",
    }
}

pub(super) fn spacing(before: f32, after: f32, line: Option<f32>) -> String {
    let line = (line.unwrap_or(LINE) / LINE * 240.).round();
    format!("<w:spacing w:before=\"{}\" w:after=\"{}\" w:line=\"{line}\" w:lineRule=\"auto\"/>", twips(before), twips(after))
}

pub(super) fn line(name: &str, line: &Line, space: f32) -> String {
    let kind = match line.kind {
        Stroke::Solid => "single",
        Stroke::Dashed => "dashed",
        Stroke::Dotted => "dotted",
        Stroke::Double => "double",
    };
    // The width is that of one of the lines, in eighths of a point.
    let one = if line.kind == Stroke::Double { line.width / 3. } else { line.width };
    format!("<w:{name} w:val=\"{kind}\" w:sz=\"{}\" w:space=\"{}\" w:color=\"{}\"/>", ((one * 8.).round() as i32).clamp(2, 96), space.round() as i32, line.colour.hex())
}

/// What is said of these letters where the others are what is there already; all of it when none are.
pub(super) fn letters(letters: &Letters, there: Option<&Letters>) -> String {
    let mut out = String::new();
    let differs = |same: &dyn Fn(&Letters) -> bool| there.is_none_or(|there| !same(there));
    if differs(&|there| there.faces == letters.faces) {
        let (name, _) = fonts::chosen(&letters.faces);
        let eastern = fonts::eastern(&letters.faces).unwrap_or_else(|| name.clone());
        let (name, eastern) = (escape(&name), escape(&eastern));
        out.push_str(&format!("<w:rFonts w:ascii=\"{name}\" w:hAnsi=\"{name}\" w:eastAsia=\"{eastern}\" w:cs=\"{name}\"/>"));
    }
    let mut switch = |names: &[&str], on: bool, was: Option<bool>| {
        if on != was.unwrap_or(false) {
            let off = if on { "" } else { " w:val=\"0\"" };
            names.iter().for_each(|name| out.push_str(&format!("<w:{name}{off}/>")));
        }
    };
    switch(&["b", "bCs"], letters.bold, there.map(|there| there.bold));
    switch(&["i", "iCs"], letters.italic, there.map(|there| there.italic));
    switch(&["caps"], letters.caps == Caps::Large, there.map(|there| there.caps == Caps::Large));
    switch(&["smallCaps"], letters.caps == Caps::Small, there.map(|there| there.caps == Caps::Small));
    switch(&["strike"], letters.strike, there.map(|there| there.strike));
    if differs(&|there| there.colour == letters.colour) {
        out.push_str(&format!("<w:color w:val=\"{}\"/>", letters.colour.hex()));
    }
    if twips(letters.apart) != there.map_or(0, |there| twips(there.apart)) {
        out.push_str(&format!("<w:spacing w:val=\"{}\"/>", twips(letters.apart)));
    }
    let half = |size: f32| (size * 2.).round().max(2.) as i32;
    // Letters above or below the line are made smaller by Word itself.
    let size = there.filter(|_| letters.shift != Shift::None).map_or(letters.size, |there| there.size);
    if differs(&|there| half(there.size) == half(size)) {
        out.push_str(&format!("<w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>", half(size)));
    }
    if letters.under != there.is_some_and(|there| there.under) {
        out.push_str(if letters.under { "<w:u w:val=\"single\"/>" } else { "<w:u w:val=\"none\"/>" });
    }
    if let Some(frame) = letters.frame {
        out.push_str(&line("bdr", &frame, 0.));
    }
    if let Some(ground) = letters.ground {
        out.push_str(&format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", ground.hex()));
    }
    if letters.shift != there.map_or(Shift::None, |there| there.shift) {
        let shift = match letters.shift {
            Shift::None => "baseline",
            Shift::Up => "superscript",
            Shift::Down => "subscript",
        };
        out.push_str(&format!("<w:vertAlign w:val=\"{shift}\"/>"));
    }
    out
}
