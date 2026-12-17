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
