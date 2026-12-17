//! Painting over a secret in a picture (the app's docs/diary-memory-keys.md §6.6): the boxes of the page that showed a
//! value the run typed, and of the field a value was typed into while the page stays the same, are filled before the
//! model, or the run's folder, is given the picture. The tab the person sees is left as it is.

use base64::Engine;
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

use crate::change::decode_data_url;
use crate::observe::Observation;

/// A box of the page, in page coordinates (CSS pixels from the document's top left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// What a painted box is filled with.
const PAINT: Rgb<u8> = Rgb([40, 40, 46]);
/// The JPEG quality of a painted picture: text around the box stays readable.
const QUALITY: u8 = 85;
/// What a box is grown by on each side, so that a field's border and a caret are covered too.
const MARGIN: f64 = 3.0;

/// Paints `boxes` over the look's pictures: its screenshot, at the page's scroll, and each screen of a survey, at its
/// own.
pub(super) fn paint(observation: &mut Observation, boxes: &[PageBox]) {
    if boxes.is_empty() {
        return;
    }
    let (scroll_x, scroll_y) = (observation.viewport.scroll_x, observation.viewport.scroll_y);
    observation.screenshot = painted(&observation.screenshot, boxes, scroll_x, scroll_y);
    for screen in &mut observation.survey {
        screen.screenshot = painted(&screen.screenshot, boxes, scroll_x, screen.scroll_y);
    }
}

/// A picture (a data URL) of the page scrolled to `(scroll_x, scroll_y)`, with `boxes` filled; the picture as it
/// was when no box falls on it or it cannot be read.
pub(super) fn painted(data_url: &str, boxes: &[PageBox], scroll_x: f64, scroll_y: f64) -> String {
    let Ok(raw) = decode_data_url(data_url) else { return data_url.to_string() };
    let Ok(picture) = image::load_from_memory(&raw) else { return data_url.to_string() };
    let mut canvas: RgbImage = picture.to_rgb8();
    let (width, height) = canvas.dimensions();
    let mut touched = false;
    for found in boxes {
        let left = (found.x - scroll_x - MARGIN).floor().max(0.0);
        let top = (found.y - scroll_y - MARGIN).floor().max(0.0);
        let right = (found.x - scroll_x + found.w + MARGIN).ceil().min(f64::from(width));
        let bottom = (found.y - scroll_y + found.h + MARGIN).ceil().min(f64::from(height));
        if right <= left || bottom <= top {
            continue;
        }
        for y in top as u32..bottom as u32 {
            for x in left as u32..right as u32 {
                canvas.put_pixel(x, y, PAINT);
            }
        }
        touched = true;
    }
    if !touched {
        return data_url.to_string();
    }
    let mut bytes = Vec::new();
    if JpegEncoder::new_with_quality(&mut bytes, QUALITY).encode_image(&canvas).is_err() {
        return data_url.to_string();
    }
    format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}
