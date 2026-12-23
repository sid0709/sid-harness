use std::cell::RefCell;

use super::*;

/// A picture of this many points across and down.
fn picture(format: ImageFormat, [width, height]: [u32; 2]) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image::RgbImage::new(width, height).write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// The size, in tenths of a point, of the same picture asked for in different ways.
fn sizes(ask: &[([Option<f32>; 2], f32)]) -> Vec<[i32; 2]> {
    let beside = |_: &str| Some(picture(ImageFormat::Png, [400, 200]));
    let mut pictures = Pictures::new(&beside, &|_, _, _| None);
    let sizes = ask.iter().map(|(said, room)| pictures.take(Asked::Named("a.png"), "a", *said, *room).unwrap().1.map(|side| (side * 10.).round() as i32)).collect();
    assert_eq!(pictures.kept.len(), 1, "it is kept once, however often it is shown");
    sizes
}

#[test]
fn a_picture_is_as_large_as_it_says_or_is_and_no_wider_than_there_is_room() {
    let asked = [([None, None], 500.), ([Some(100.), None], 500.), ([None, Some(30.)], 500.), ([Some(100.), Some(100.)], 500.), ([None, None], 150.), ([Some(200.), Some(100.)], 50.), ([Some(0.), None], 500.)];
    assert_eq!(sizes(&asked), [[3000, 1500], [1000, 500], [600, 300], [1000, 1000], [1500, 750], [500, 250], [3000, 1500]]);
}

#[test]
fn what_word_does_not_take_is_drawn_first_and_what_is_not_there_is_told_once() {
    let files = [("a.jpg", picture(ImageFormat::Jpeg, [8, 8])), ("b.webp", b"RIFF....WEBPVP8 ".to_vec()), ("c.svg?v=2", b"<svg viewBox='0 0 40 20'/>".to_vec()), ("bad.png", b"no picture".to_vec())];
    let beside = |name: &str| files.iter().find(|(known, _)| *known == name).map(|(_, bytes)| bytes.clone());
    let drawn = RefCell::new(Vec::new());
    let draws = |bytes: &[u8], end: &str, size: [f32; 2]| {
        drawn.borrow_mut().push((end.to_owned(), size));
        (bytes != b"no picture").then(|| picture(ImageFormat::Png, [80, 40]))
    };
    let mut pictures = Pictures::new(&beside, &draws);
    let written = format!("data:image/png;base64,{}", STANDARD.encode(picture(ImageFormat::Png, [16, 8])));
    let own = "data:image/svg+xml,%3Csvg width='10pt' height='20pt'%3E%3C/svg%3E";
    let names = ["a.jpg", "b.webp", "c.svg?v=2", "bad.png", "gone.png", "gone.png", &written, own, "data:image/png;base64,!"];
    let mut took: Vec<Option<[f32; 2]>> = names.iter().map(|name| pictures.take(Asked::Named(name), "", [None; 2], 500.).map(|(_, size)| size)).collect();
    took.push(pictures.take(Asked::Drawing("<svg width='30' height='30'></svg>"), "", [None; 2], 500.).map(|(_, size)| size));
    assert_eq!(took, [Some([6., 6.]), Some([60., 30.]), Some([30., 15.]), None, None, None, Some([12., 6.]), Some([10., 20.]), None, Some([22.5, 22.5])]);
    assert_eq!(pictures.missing, ["bad.png", "gone.png", "a picture written into the page"]);
    assert_eq!(pictures.kept.iter().map(|one| one.end).collect::<Vec<_>>(), ["jpeg", "png", "png", "png", "png", "png"]);
    let drawn: Vec<String> = drawn.borrow().iter().map(|(end, _)| end.clone()).collect();
    assert_eq!(drawn, ["webp", "svg", "png", "svg", "svg"], "a photograph Word takes is left as it is");
}

#[test]
fn a_name_is_read_with_its_signs_as_they_are() {
    assert_eq!(["my%20photo.png", "100%.png", "%ED%95%9C.png", "%ff.png", "plain.png"].map(|name| named(name).into_owned()), ["my photo.png", "100%.png", "한.png", "%ff.png", "plain.png"]);
}

#[test]
fn a_drawing_has_the_size_it_says_or_that_of_what_it_shows() {
    let size = |attributes: &str| size_of_drawing(format!("<?xml version='1.0'?><svg {attributes}><rect width='3' height='3'/></svg>").as_bytes());
    assert_eq!(size("width='100' height='40px'"), Some([75., 30.]));
    assert_eq!(size("width='100pt' viewBox='0 0 50 25'"), Some([100., 50.]));
    assert_eq!(size("height='20' viewBox='0,0,50,25'"), Some([30., 15.]));
    assert_eq!([size("viewBox='0 0 40 20'"), size("width='100%'"), size_of_drawing(b"<p>no drawing</p>"), size_of_drawing(&[0xff, 0xfe])], [Some([30., 15.]), Some([225., 112.5]), None, None]);
}
