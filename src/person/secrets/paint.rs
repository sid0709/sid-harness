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

/// Paints `boxes` over the look's pictures: its screenshot, at the page's scroll, and each screen of a survey or of a zone, at
/// its own.
pub(super) fn paint(observation: &mut Observation, boxes: &[PageBox]) {
    if boxes.is_empty() {
        return;
    }
    let (scroll_x, scroll_y) = (observation.viewport.scroll_x, observation.viewport.scroll_y);
    observation.screenshot = painted(&observation.screenshot, boxes, scroll_x, scroll_y);
    for screen in &mut observation.survey {
        screen.screenshot = painted(&screen.screenshot, boxes, scroll_x, screen.scroll_y);
    }
    for shot in &mut observation.zone_shots {
        shot.screenshot = painted(&shot.screenshot, boxes, scroll_x, shot.scroll_y);
    }
}

/// A picture (a data URL) of the page scrolled to `(scroll_x, scroll_y)`, with `boxes` filled; the picture as it
/// was when no box falls on it or it cannot be read.
pub(super) fn painted(data_url: &str, boxes: &[PageBox], scroll_x: f64, scroll_y: f64) -> String {
    let Ok(raw) = decode_data_url(data_url) else { return data_url.to_string() };
    let Ok(picture) = image::load_from_memory(&raw) else { return data_url.to_string() };
    let mut canvas: RgbImage = picture.to_rgb8();
    if !fill(&mut canvas, boxes, scroll_x, scroll_y, 1.0) {
        return data_url.to_string();
    }
    let mut bytes = Vec::new();
    if JpegEncoder::new_with_quality(&mut bytes, QUALITY).encode_image(&canvas).is_err() {
        return data_url.to_string();
    }
    format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// A picture of the part `of` the page, to be kept as a file, with `boxes` filled and cut to `kept` when that is less: a PNG when
/// one is asked for, else the JPEG it came as, made anew only when it is painted or cut. One that cannot be read is not kept.
pub fn cover(picture: &[u8], of: PageBox, kept: PageBox, boxes: &[PageBox], png: bool) -> Result<Vec<u8>, String> {
    let failed = |error: image::ImageError| format!("the picture of the page could not be read: {error}");
    let mut canvas: RgbImage = image::load_from_memory(picture).map_err(failed)?.to_rgb8();
    // A sharp screen draws several pixels for one of the page's, and a long page may be drawn with fewer.
    let drawn = f64::from(canvas.width()) / of.w.max(1.0);
    let filled = fill(&mut canvas, boxes, of.x, of.y, drawn);
    if !png && !filled && kept == of {
        return Ok(picture.to_vec());
    }
    if kept != of {
        let place = |value: f64| (value * drawn).max(0.0) as u32;
        let (x, y) = (place((kept.x - of.x).floor()), place((kept.y - of.y).floor()));
        let (w, h) = (place(kept.w.ceil()).max(1), place(kept.h.ceil()).max(1));
        // Beyond the picture's own edge `crop_imm` stops at it.
        canvas = image::imageops::crop_imm(&canvas, x, y, w, h).to_image();
    }
    let mut bytes = Vec::new();
    if png {
        canvas.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).map_err(failed)?;
    } else {
        JpegEncoder::new_with_quality(&mut bytes, QUALITY).encode_image(&canvas).map_err(failed)?;
    }
    Ok(bytes)
}

/// Fills `boxes` in a picture that begins at `(left, top)` of the page and has `drawn` pixels for one of the page's. Whether any
/// fell on it.
fn fill(canvas: &mut RgbImage, boxes: &[PageBox], left: f64, top: f64, drawn: f64) -> bool {
    let (width, height) = canvas.dimensions();
    let mut touched = false;
    for found in boxes {
        let from_x = ((found.x - left - MARGIN) * drawn).floor().max(0.0);
        let from_y = ((found.y - top - MARGIN) * drawn).floor().max(0.0);
        let to_x = ((found.x - left + found.w + MARGIN) * drawn).ceil().min(f64::from(width));
        let to_y = ((found.y - top + found.h + MARGIN) * drawn).ceil().min(f64::from(height));
        if to_x <= from_x || to_y <= from_y {
            continue;
        }
        for y in from_y as u32..to_y as u32 {
            for x in from_x as u32..to_x as u32 {
                canvas.put_pixel(x, y, PAINT);
            }
        }
        touched = true;
    }
    touched
}
