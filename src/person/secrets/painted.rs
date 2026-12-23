//! A value typed is taken out of what a look says and painted over in what it shows (the app's
//! docs/diary-memory-keys.md §6.6).

use std::collections::BTreeMap;

use super::*;
use crate::observe::{Focus, SurveyScreen, Viewport};
use crate::page::{PageMap, PageNode};

const CARD: &str = "4242424242424242";

fn pixel(data_url: &str, x: u32, y: u32) -> [u8; 3] {
    let raw = crate::change::decode_data_url(data_url).unwrap();
    image::load_from_memory(&raw).unwrap().to_rgb8().get_pixel(x, y).0
}

fn dark(rgb: [u8; 3]) -> bool {
    rgb.iter().all(|channel| *channel < 90)
}

fn holding(value: &str) -> Secrets {
    let secrets = Secrets::default();
    secrets.set(BTreeMap::from([("key:visa.number".to_owned(), value.to_owned())]));
    secrets
}

#[test]
fn a_number_the_page_writes_in_groups_is_taken_out_and_its_box_painted_over_and_no_other() {
    let secrets = holding(CARD);
    let mut observation = Observation {
        screenshot: crate::change::test_screenshot(200, 100, false),
        url: "https://pay.shop.example/checkout#card".into(),
        viewport: Viewport { width: 200, height: 100, scroll_y: 50.0, ..Viewport::default() },
        page: Some(PageMap {
            nodes: vec![
                PageNode { id: 1, role: "textbox".into(), name: "Card number".into(), value: "4242 4242 4242 4242".into(), x: 20.0, y: 70.0, w: 120.0, h: 20.0, ..Default::default() },
                PageNode { id: 2, role: "text".into(), name: "Order 1234".into(), x: 20.0, y: 110.0, w: 60.0, h: 10.0, ..Default::default() },
            ],
        }),
        notes: vec!["The field shows 4242-4242-4242-4242.".into()],
        ..Observation::default()
    };
    let boxes = secrets.scrub(&mut observation);
    assert_eq!(boxes, [PageBox { x: 20.0, y: 70.0, w: 120.0, h: 20.0 }]);
    let words = serde_json::to_string(&observation).unwrap();
    assert!(!words.contains("4242"), "{words}");
    assert_eq!(observation.page.as_ref().unwrap().nodes[0].value, PRIVATE);
    assert_eq!(observation.notes[0], "The field shows [private].");
    let before = observation.screenshot.clone();
    secrets.paint(&mut observation, &boxes);
    assert_ne!(observation.screenshot, before);
    // The box is 70 to 90 down the page, which is scrolled 50: 20 to 40 down the picture.
    assert!(dark(pixel(&observation.screenshot, 60, 30)), "the field is painted over");
    assert!(!dark(pixel(&observation.screenshot, 180, 80)), "the rest of the picture is not");
}

#[test]
fn the_field_a_value_was_typed_into_is_painted_on_its_page_even_when_the_map_cannot_read_it() {
    let secrets = holding(CARD);
    secrets.typed_into("https://pay.shop.example/checkout", PageBox { x: 10.0, y: 10.0, w: 50.0, h: 20.0 });
    let look = |url: &str| Observation {
        screenshot: crate::change::test_screenshot(100, 60, false),
        url: url.into(),
        viewport: Viewport { width: 100, height: 60, ..Viewport::default() },
        survey: vec![SurveyScreen { screenshot: crate::change::test_screenshot(100, 60, false), scroll_y: 40.0 }],
        focus: Some(Focus { tag: "iframe".into(), ..Focus::default() }),
        ..Observation::default()
    };
    let mut here = look("https://pay.shop.example/checkout#step-2");
    let boxes = secrets.scrub(&mut here);
    assert_eq!(boxes.len(), 1, "the same page, its fragment aside");
    secrets.paint(&mut here, &boxes);
    assert!(dark(pixel(&here.screenshot, 30, 20)));
    assert!(!dark(pixel(&here.survey[0].screenshot, 30, 20)), "a screen scrolled past the box is not painted there");
    let mut elsewhere = look("https://shop.example/thanks");
    assert!(secrets.scrub(&mut elsewhere).is_empty(), "another page");
    assert!(Secrets::default().scrub(&mut look("https://pay.shop.example/checkout")).is_empty(), "nothing held, nothing painted");
}

#[test]
fn a_picture_that_cannot_be_read_or_that_no_box_falls_on_is_given_as_it_was() {
    let picture = crate::change::test_screenshot(40, 40, false);
    let far = [PageBox { x: 500.0, y: 500.0, w: 10.0, h: 10.0 }];
    assert_eq!(paint::painted(&picture, &far, 0.0, 0.0), picture);
    assert_eq!(paint::painted("data:image/png;base64,AAAA", &far, 0.0, 0.0), "data:image/png;base64,AAAA");
}

/// A picture of the part of a page at (100, 200), 60 by 40 of its own pixels, all light, drawn `sharp` times as large.
fn part(sharp: u32) -> (Vec<u8>, PageBox) {
    let mut bytes = Vec::new();
    image::RgbImage::from_pixel(60 * sharp, 40 * sharp, image::Rgb([240, 240, 240])).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
    (bytes, PageBox { x: 100.0, y: 200.0, w: 60.0, h: 40.0 })
}

/// The size of a kept picture, and the first and the last pixel painted over, across and down.
fn painted_from(kept: &[u8]) -> ((u32, u32), Option<[u32; 4]>) {
    let picture = image::load_from_memory(kept).unwrap().to_rgb8();
    let over: Vec<(u32, u32)> = picture.enumerate_pixels().filter(|(_, _, pixel)| dark(pixel.0)).map(|(x, y, _)| (x, y)).collect();
    let span = |all: Vec<u32>| (*all.iter().min().unwrap(), *all.iter().max().unwrap());
    let found = (!over.is_empty()).then(|| {
        let (across, down) = (span(over.iter().map(|at| at.0).collect()), span(over.iter().map(|at| at.1).collect()));
        assert_eq!(over.len() as u32, (across.1 - across.0 + 1) * (down.1 - down.0 + 1), "one whole box and nothing beside it");
        [across.0, down.0, across.1, down.1]
    });
    (picture.dimensions(), found)
}

/// A box is painted with the 3 pixels around it, where it stands in the part of the page the picture is of, and as large as the
/// picture draws it; at an edge as far as the picture goes.
#[test]
fn a_kept_picture_is_painted_over_where_the_value_stands_in_it() {
    let (picture, of) = part(1);
    let at = |x: f64, y: f64| [PageBox { x, y, w: 20.0, h: 10.0 }];
    let kept = |boxes: &[PageBox]| painted_from(&paint::cover(&picture, of, of, boxes, true).unwrap());
    assert_eq!(kept(&at(110.0, 215.0)), ((60, 40), Some([7, 12, 32, 27])));
    assert_eq!(kept(&at(95.0, 195.0)), ((60, 40), Some([0, 0, 17, 7])));
    assert_eq!(kept(&at(150.0, 235.0)), ((60, 40), Some([47, 32, 59, 39])));
    for beside in [at(60.0, 215.0), at(170.0, 215.0), at(110.0, 170.0), at(110.0, 250.0)] {
        assert_eq!(kept(&beside), ((60, 40), None), "{beside:?}");
    }
    let (sharp, of) = part(2);
    assert_eq!(painted_from(&paint::cover(&sharp, of, of, &at(110.0, 215.0), true).unwrap()), ((120, 80), Some([14, 24, 65, 55])));
}

/// Cut to a part of what was drawn, the picture is that part, and the value is painted over in it.
#[test]
fn a_picture_cut_to_a_part_shows_that_part() {
    let at = [PageBox { x: 110.0, y: 215.0, w: 20.0, h: 10.0 }];
    for (sharp, size, over) in [(1, (30, 20), [0, 2, 22, 17]), (2, (60, 40), [0, 4, 45, 35])] {
        let (picture, of) = part(sharp);
        let kept = PageBox { x: 110.0, y: 210.0, w: 30.0, h: 20.0 };
        assert_eq!(painted_from(&paint::cover(&picture, of, kept, &at, true).unwrap()), (size, Some(over)));
        // What reaches beyond the picture's edge ends there.
        let beyond = PageBox { x: 150.0, y: 230.0, w: 30.0, h: 20.0 };
        assert_eq!(painted_from(&paint::cover(&picture, of, beyond, &[], true).unwrap()), ((10 * sharp, 10 * sharp), None));
    }
}

/// The bytes that came are kept as they are when nothing is to be done to them; else a picture of the kind asked for is made.
#[test]
fn a_kept_picture_is_made_anew_only_when_it_must_be() {
    let (picture, of) = part(1);
    let less = PageBox { w: 30.0, ..of };
    let over = [PageBox { x: 110.0, y: 215.0, w: 20.0, h: 10.0 }];
    let kind = |kept: PageBox, boxes: &[PageBox], png: bool| {
        let made = paint::cover(&picture, of, kept, boxes, png).unwrap();
        if made == picture { "as it came" } else if made.starts_with(b"\x89PNG") { "png" } else if made.starts_with(&[0xff, 0xd8]) { "jpeg" } else { "?" }
    };
    assert_eq!([kind(of, &[], false), kind(of, &over, false), kind(less, &[], false), kind(less, &[], true)], ["as it came", "jpeg", "jpeg", "png"]);
    assert!(paint::cover(b"no picture", of, of, &[], true).unwrap_err().contains("could not be read"));
}

/// Each screen of a survey is painted at its own place down the page, and both are as far across as the page is scrolled.
#[test]
fn every_screen_of_a_survey_is_painted_at_its_own_scroll() {
    let screen = || crate::change::test_screenshot(100, 60, false);
    let mut look = Observation {
        screenshot: screen(),
        viewport: Viewport { width: 100, height: 60, scroll_x: 30.0, scroll_y: 100.0, ..Viewport::default() },
        survey: vec![SurveyScreen { screenshot: screen(), scroll_y: 130.0 }, SurveyScreen { screenshot: screen(), scroll_y: 300.0 }],
        ..Observation::default()
    };
    let before = look.clone();
    Secrets::default().paint(&mut look, &[]);
    assert_eq!((&look.screenshot, &look.survey[0].screenshot), (&before.screenshot, &before.survey[0].screenshot));
    Secrets::default().paint(&mut look, &[PageBox { x: 50.0, y: 140.0, w: 40.0, h: 10.0 }]);
    // 20 to 60 across; 40 to 50 down the first, 10 to 20 down the second, and not on the third.
    assert!(dark(pixel(&look.screenshot, 40, 45)) && !dark(pixel(&look.screenshot, 40, 15)) && !dark(pixel(&look.screenshot, 75, 45)));
    assert!(dark(pixel(&look.survey[0].screenshot, 40, 15)) && !dark(pixel(&look.survey[0].screenshot, 40, 45)));
    assert_eq!(look.survey[1].screenshot, before.survey[1].screenshot);
}
