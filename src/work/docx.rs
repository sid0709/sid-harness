//! A Word document made of a web page, for whoever goes on writing in it: its paragraphs, headings, lists, links and tables are
//! Word's own, and it looks as the page does, as far as a document can.

mod beside;
mod flow;
mod fonts;
mod items;
mod lines;
mod lists;
mod model;
mod parts;
mod pictures;
mod styles;
mod table;
mod wide;
mod write;

use std::collections::{HashMap, HashSet};

use super::{
    page::{
        Page, css,
        look::{Align, BOTTOM, LEFT, Look, RIGHT, Shown, TOP},
        tree::{At, BODY, PAGE, What},
        value::Colour,
    },
    text,
};
use flow::{Flow, Place};
use model::{Bit, Block, Paragraph, Setting};
use parts::Parts;
pub(super) use pictures::{Beside, Draws, named};
use pictures::Pictures;
use styles::{Styles, twips};

/// The least margin of a sheet: printers leave as much.
const LEAST: f32 = 18.;
/// A page that says so small a margin has its own room within, which on paper is the margin.
const SMALL: f32 = 28.;

/// A document, and what its page names that could not be put in it.
pub(super) struct Document {
    pub(super) bytes: Vec<u8>,
    pub(super) missing: Vec<String>,
}

/// Lays out a page as a document.
struct Writer<'a> {
    page: &'a Page<'a>,
    /// The names of the places in the page that its links lead to.
    places: HashSet<String>,
    /// What holds all of the page: its room is that of the paper.
    wrappers: HashSet<At>,
    lists: lists::Lists,
    pictures: Pictures<'a>,
    /// The height of a page between its margins.
    tall: f32,
}

/// Writes the page as a document. `beside` gives the files it names, `draws` makes a PNG of a picture that Word does not take.
pub(super) fn written(page: &str, beside: Beside, draws: Draws) -> Document {
    let page = Page::read(page, &|name| beside(name).map(|sheet| text::decode(&sheet)));
    let (size, mut margins) = page.paper();
    let width = (size[0] - margins[LEFT] - margins[RIGHT]).max(72.);
    let tall = size[1] - margins[TOP].max(LEAST) - margins[BOTTOM].max(LEAST);
    let mut writer = Writer { places: places(&page), wrappers: wrappers(&page), lists: lists::Lists::default(), pictures: Pictures::new(beside, draws), page: &page, tall };
    let mut flow = Flow::default();
    writer.block(PAGE, &Place::column(width), &mut flow);

    let (above, below) = (flow.top, flow.rest());
    let mut blocks = flow.blocks;
    let free = common(&blocks, width);
    widen(&mut blocks, free);
    margins[LEFT] += free[0];
    margins[RIGHT] += free[1];
    // The room above the first of them is the paper's when it has none of its own, and is said once.
    match blocks.first_mut() {
        Some(Block::Paragraph(first)) if margins[TOP] >= SMALL => first.setting.before = above,
        first => {
            margins[TOP] += above;
            if let Some(Block::Paragraph(first)) = first {
                first.setting.before = 0.;
            }
        }
    }
    if margins[BOTTOM] < SMALL {
        margins[BOTTOM] += below;
    }
    let margins = margins.map(|margin| margin.max(LEAST));
    let width = size[0] - margins[LEFT] - margins[RIGHT];

    let styles = Styles::of(page.look(BODY), &blocks);
    let places = names(&writer.places);
    let mut out = write::Page::new(&styles, &writer.pictures.kept, &places);
    let mut body = String::new();
    out.blocks(&blocks, &mut body);
    if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
        body.push_str(write::END);
    }
    let mut at_edge = |edge: &str| {
        running(&page, edge, width).map(|line| {
            let mut words = String::new();
            out.paragraph(&line, &mut words);
            words
        })
    };
    let (header, footer) = (at_edge("top"), at_edge("bottom"));
    for (name, words) in [("header", &header), ("footer", &footer)] {
        if words.is_some() {
            body.push_str(&format!("<w:{name}Reference w:type=\"default\" r:id=\"{name}\"/>"));
        }
    }
    let references = body.rfind("<w:headerReference").or_else(|| body.rfind("<w:footerReference")).map_or(String::new(), |at| body.split_off(at));
    let lies = if size[0] > size[1] { " w:orient=\"landscape\"" } else { "" };
    let sides: String = [("top", TOP), ("right", RIGHT), ("bottom", BOTTOM), ("left", LEFT)].iter().map(|(name, side)| format!(" w:{name}=\"{}\"", twips(margins[*side]))).collect();
    body.push_str(&format!(
        "<w:sectPr>{references}<w:pgSz w:w=\"{}\" w:h=\"{}\"{lies}/><w:pgMar{sides} w:header=\"{}\" w:footer=\"{}\" w:gutter=\"0\"/></w:sectPr>",
        twips(size[0]),
        twips(size[1]),
        twips(margins[TOP] / 2.),
        twips(margins[BOTTOM] / 2.),
    ));

    let language = page.tree.element(PAGE).and_then(|page| page.attribute("lang")).unwrap_or_default();
    let mut faces: Vec<&str> = (0..page.tree.len()).filter(|at| page.look(*at).shown != Shown::None).map(|at| &*page.look(at).letters.faces).collect();
    faces.sort_unstable();
    faces.dedup();
    let parts = Parts {
        title: &page.tree.title,
        language: &language,
        faces,
        styles: styles.written(),
        numbering: parts::numbering(&writer.lists, &blocks),
        body,
        header,
        footer,
        links: &out.links,
        pictures: &writer.pictures.kept,
    };
    let bytes = parts::packed(&parts);
    Document { bytes, missing: writer.pictures.missing }
}

/// The names in the page that its own links lead to.
fn places(page: &Page) -> HashSet<String> {
    let elements = || (0..page.tree.len()).filter_map(|at| page.tree.element(at));
    let asked: HashSet<String> = elements().filter(|element| element.name == "a").filter_map(|link| link.attribute("href")?.strip_prefix('#').map(str::to_owned)).collect();
    elements().filter_map(|element| element.id.clone()).filter(|id| asked.contains(id)).collect()
}

/// The names of the places as Word takes them: of letters and digits, and not long.
fn names(places: &HashSet<String>) -> HashMap<String, String> {
    let mut sorted: Vec<&String> = places.iter().collect();
    sorted.sort();
    let name = |number: usize, place: &str| {
        let plain: String = place.chars().map(|sign| if sign.is_alphanumeric() { sign } else { '_' }).take(24).collect();
        format!("place{number}_{plain}")
    };
    sorted.into_iter().enumerate().map(|(number, place)| (place.clone(), name(number + 1, place))).collect()
}

/// What holds the whole of the page, one within another: the body, and a sheet drawn in it. One with a line around it is a box
/// of its own.
fn wrappers(page: &Page) -> HashSet<At> {
    let mut found = HashSet::from([PAGE]);
    let mut at = BODY;
    loop {
        found.insert(at);
        let seen = |at: &At| match page.tree.what(*at) {
            What::Words(words) => !words.trim().is_empty(),
            _ => page.look(*at).shown != Shown::None,
        };
        let mut children = page.tree.children(at).iter().copied().filter(seen);
        let (Some(only), None) = (children.next(), children.next()) else { return found };
        let look = page.look(only);
        let is_sheet = look.shown == Shown::Block && page.tree.element(only).is_some() && look.lines.iter().all(Option::is_none) && look.ground.is_none_or(|ground| ground == Colour::WHITE);
        if !is_sheet {
            return found;
        }
        at = only;
    }
}

/// How much of the paper's width every block leaves free, at the left and at the right.
fn common(blocks: &[Block], width: f32) -> [f32; 2] {
    let mut free = [f32::MAX; 2];
    for block in blocks {
        let [left, right] = match block {
            // What only keeps two tables apart has no place of its own.
            Block::Paragraph(one) if one.bits.is_empty() && one.setting.lines == [None; 4] => continue,
            // The mark of an item stands before its words, and a line around a paragraph outside of them.
            Block::Paragraph(one) => {
                let out = |side: usize| one.setting.lines[side].map_or(0., |(_, space)| space);
                [one.setting.left - one.item.map_or(0., |item| item.hang) - out(LEFT) + one.setting.first.min(0.), one.setting.right - out(RIGHT)]
            }
            Block::Table(table) if table.align == Align::Left => [table.left, width - table.left - table.widths.iter().sum::<f32>()],
            Block::Table(_) => continue,
        };
        free = [free[0].min(left), free[1].min(right)];
    }
    free.map(|free| if free == f32::MAX { 0. } else { free.max(0.) })
}

/// Takes from every block what the margins of the paper have now, at the left and at the right.
fn widen(blocks: &mut [Block], [left, right]: [f32; 2]) {
    for block in blocks {
        match block {
            Block::Paragraph(one) => {
                one.setting.left = (one.setting.left - left).max(0.);
                one.setting.right = (one.setting.right - right).max(0.);
                one.setting.stops.iter_mut().for_each(|(_, stop)| *stop -= left);
            }
            Block::Table(table) => table.left = (table.left - left).max(0.),
        }
    }
}

/// The line at the top or the bottom of every page: what the page puts at its left, its middle and its right.
fn running(page: &Page, edge: &str, width: f32) -> Option<Paragraph> {
    let at = |side: &str| page.running.iter().rev().find(|(name, _)| *name == format!("{edge}-{side}")).map(|(_, look)| look);
    let mut line: Option<Paragraph> = None;
    for (side, align, stop) in [("left", Align::Left, 0.), ("center", Align::Centre, width / 2.), ("right", Align::Right, width)] {
        let Some((look, bits)) = at(side).and_then(|look| Some((look, content(look)?))) else { continue };
        let line = line.get_or_insert_with(|| {
            let setting = Setting { align: Align::Left, ..Setting::of(look) };
            Paragraph { kind: model::Kind::Text, setting, letters: look.letters.clone(), bits: Vec::new(), item: None, names: Vec::new() }
        });
        if stop > 0. {
            line.setting.stops.push((align, stop));
            line.bits.push(Bit::Tab);
        }
        line.bits.extend(bits);
    }
    line
}

/// What a sheet puts at the edge of a page: words, the number of the page, and how many there are.
fn content(look: &Look) -> Option<Vec<Bit>> {
    let mut bits = Vec::new();
    for word in css::words(look.content.as_deref()?) {
        let letters = look.letters.clone();
        bits.push(match css::quoted(word) {
            Some(said) => Bit::Words { said, letters, link: None },
            None => match word.replace(' ', "").to_ascii_lowercase().as_str() {
                "counter(page)" => Bit::Number { all: false, letters },
                "counter(pages)" => Bit::Number { all: true, letters },
                _ => return None,
            },
        });
    }
    (!bits.is_empty()).then_some(bits)
}

#[cfg(test)]
#[path = "docx/tests.rs"]
mod tests;
