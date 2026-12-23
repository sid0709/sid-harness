//! The pictures of a document, as Word keeps them: photographs and drawings alike as PNG or JPEG.

use std::{borrow::Cow, collections::HashMap, io::Cursor};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::ImageFormat;

use crate::work::{
    markup::{Piece, attribute, whole},
    page::value::PIXEL,
};

/// A picture that the page asks for.
#[derive(Clone, Copy)]
pub(super) enum Asked<'a> {
    /// By the name of its file, or as the file itself written into the page (`data:`).
    Named(&'a str),
    /// A drawing written into the page.
    Drawing(&'a str),
}

pub(super) struct Picture {
    pub(super) bytes: Vec<u8>,
    /// The end of its file's name.
    pub(super) end: &'static str,
    /// What it shows, for whoever cannot see it.
    pub(super) shown: String,
    /// Its own size, in points.
    size: [f32; 2],
}

/// What gives a file of the page by its name, and what draws a picture of another kind as a PNG: the picture, the end of its
/// name, and its size in points when it is a drawing.
pub(crate) type Beside<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;
pub(crate) type Draws<'a> = &'a dyn Fn(&[u8], &str, [f32; 2]) -> Option<Vec<u8>>;

pub(super) struct Pictures<'a> {
    beside: Beside<'a>,
    draws: Draws<'a>,
    pub(super) kept: Vec<Picture>,
    /// Where each stands among the kept, by what it was asked for as.
    known: HashMap<String, Option<usize>>,
    /// The names of those that are not there.
    pub(super) missing: Vec<String>,
}

impl<'a> Pictures<'a> {
    pub(super) fn new(beside: Beside<'a>, draws: Draws<'a>) -> Self {
        Self { beside, draws, kept: Vec::new(), known: HashMap::new(), missing: Vec::new() }
    }

    /// The picture's place among those kept, and the size it is drawn at: the one that is said, else its own, and no wider
    /// than there is room.
    pub(super) fn take(&mut self, asked: Asked, shown: &str, said: [Option<f32>; 2], room: f32) -> Option<(usize, [f32; 2])> {
        let (Asked::Named(key) | Asked::Drawing(key)) = asked;
        let at = match self.known.get(key) {
            Some(known) => *known,
            None => {
                let found = self.open(asked).map(|(bytes, end, size)| {
                    self.kept.push(Picture { bytes, end, shown: shown.to_owned(), size });
                    self.kept.len() - 1
                });
                self.known.insert(key.to_owned(), found);
                if let (None, Asked::Named(name)) = (found, asked) {
                    self.missing.push(if name.starts_with("data:") { "a picture written into the page".into() } else { name.to_owned() });
                }
                found
            }
        }?;
        let own = self.kept[at].size;
        let [width, height] = match said.map(|side| side.filter(|side| *side > 0.)) {
            [Some(width), Some(height)] => [width, height],
            [Some(width), None] => [width, own[1] * width / own[0]],
            [None, Some(height)] => [own[0] * height / own[1], height],
            [None, None] => own,
        };
        let fits = (room / width).min(1.);
        Some((at, [(width * fits).max(1.), (height * fits).max(1.)]))
    }

    fn open(&self, asked: Asked) -> Option<(Vec<u8>, &'static str, [f32; 2])> {
        let (bytes, end) = match asked {
            Asked::Drawing(drawing) => (drawing.as_bytes().to_vec(), "svg".to_owned()),
            Asked::Named(name) => match name.strip_prefix("data:") {
                Some(written) => data(written)?,
                None => ((self.beside)(name)?, name.rsplit_once('.').map_or(String::new(), |(_, end)| end.split(['?', '#']).next().unwrap_or(end).to_ascii_lowercase())),
            },
        };
        if let Some((end, size)) = drawn(&bytes) {
            return Some((bytes, end, size));
        }
        let size = size_of_drawing(&bytes);
        let end = if size.is_some() { "svg" } else { end.as_str() };
        let png = (self.draws)(&bytes, end, size.unwrap_or_default())?;
        let (end, own) = drawn(&png)?;
        Some((png, end, size.unwrap_or(own)))
    }
}

/// The kind and the size of a picture that Word takes as it is.
fn drawn(bytes: &[u8]) -> Option<(&'static str, [f32; 2])> {
    let end = match image::guess_format(bytes).ok()? {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpeg",
        _ => return None,
    };
    let (width, height) = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()?;
    (width > 0 && height > 0).then(|| (end, [width as f32 * PIXEL, height as f32 * PIXEL]))
}

/// A file written into the page: `image/png;base64,iVBO…`.
fn data(written: &str) -> Option<(Vec<u8>, String)> {
    let (kind, words) = written.split_once(',')?;
    let end = kind.split(';').next().unwrap_or("").rsplit('/').next().unwrap_or("").split('+').next().unwrap_or("").to_ascii_lowercase();
    let bytes = if kind.to_ascii_lowercase().ends_with(";base64") {
        STANDARD.decode(words.split_whitespace().collect::<String>()).ok()?
    } else {
        named(words).into_owned().into_bytes()
    };
    Some((bytes, end))
}

/// A name with its signs as they are, when they are written by their numbers (`my%20photo.png`).
pub(crate) fn named(name: &str) -> Cow<'_, str> {
    if !name.contains('%') {
        return name.into();
    }
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = (bytes[at] == b'%').then(|| name.get(at + 1..at + 3)).flatten().and_then(|code| u8::from_str_radix(code, 16).ok());
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).map_or(name.into(), Cow::Owned)
}

/// The size in points of a drawing in SVG; none when it is none.
fn size_of_drawing(bytes: &[u8]) -> Option<[f32; 2]> {
    let text = std::str::from_utf8(bytes).ok()?;
    let attributes = whole(text).find_map(|piece| match piece {
        Piece::Open { name, attributes, .. } if name.eq_ignore_ascii_case("svg") => Some(attributes),
        _ => None,
    })?;
    let long = |name: &str| {
        let value = attribute(attributes, name)?;
        let value = value.trim();
        let number = value.trim_end_matches(|sign: char| sign.is_ascii_alphabetic());
        let unit = if value.ends_with("pt") { 1. } else { PIXEL };
        number.parse::<f32>().ok().filter(|number| *number > 0.).map(|number| number * unit)
    };
    let view = attribute(attributes, "viewBox").or_else(|| attribute(attributes, "viewbox"));
    let view: Vec<f32> = view.map(|view| view.split([' ', ',']).filter_map(|number| number.parse().ok()).collect()).unwrap_or_default();
    let own = if let [_, _, width, height] = view[..] && width > 0. && height > 0. { Some([width * PIXEL, height * PIXEL]) } else { None };
    Some(match (long("width"), long("height"), own) {
        (Some(width), Some(height), _) => [width, height],
        (Some(width), None, Some(own)) => [width, own[1] * width / own[0]],
        (None, Some(height), Some(own)) => [own[0] * height / own[1], height],
        (_, _, Some(own)) => own,
        // What a browser gives a drawing that says nothing of its size.
        _ => [225., 112.5],
    })
}

#[cfg(test)]
#[path = "tests/pictures.rs"]
mod tests;
