use super::*;
use crate::work::page::{
    css::sets,
    look::{LEFT, Letters, RIGHT},
    value::{Colour, Length},
};

const RED: Colour = Colour([255, 0, 0]);

/// The look of an element that says this of itself, in a page that says nothing.
fn look(said: &str) -> Look {
    within(&Look::plain(), said)
}

fn within(around: &Look, said: &str) -> Look {
    let sets = sets(said);
    around.within().with(&sets.iter().collect::<Vec<_>>(), around, 12.)
}

#[test]
fn a_box_is_as_wide_as_it_says_and_its_padding_comes_on_top_or_does_not() {
    let wide = |said: &str| look(&format!("display:block;padding:0 10px;border:2px solid;{said}")).wide(400.);
    assert_eq!(wide("width:100px"), Some(75. + 15. + 3.));
    assert_eq!(wide("width:100px;box-sizing:border-box"), Some(75.));
    assert_eq!(wide("width:50%;box-sizing:border-box"), Some(200.));
    assert_eq!(wide("width:100%;max-width:200px;box-sizing:border-box"), Some(150.), "the least of the two holds");
    assert_eq!([wide("max-width:200px"), wide("max-width:none"), wide("width:auto"), wide("")], [Some(168.), None, None, None]);
    assert_eq!(look("display:table;padding:9px;width:100px").wide(400.), Some(75.), "a table's width is all of it");
    let page = look("box-sizing:border-box");
    assert!(within(&page, "box-sizing:inherit").holds_all && !within(&page, "").holds_all);
}

#[test]
fn small_capitals_are_taken_back_and_other_capitals_are_not() {
    let caps = |said: &str| look(said).letters.caps;
    assert_eq!([caps("font-variant:small-caps"), caps("font-variant:small-caps;font-variant:normal"), caps("text-transform:uppercase;font-variant:normal")], [Caps::Small, Caps::AsWritten, Caps::Large]);
}

#[test]
fn how_a_box_stands_is_what_is_said_last_of_it_in_whatever_order() {
    let shown = |said: &str| look(said).shown;
    assert_eq!([shown("display:flex;flex-direction:column"), shown("flex-direction:column;display:flex"), shown("display:flex;flex-flow:column wrap")], [Shown::Block; 3]);
    assert_eq!([shown("display:flex"), shown("display:flex;flex-direction:column;flex-direction:row"), shown("flex-flow:row wrap;display:flex")], [Shown::Row; 3]);
    assert!(look("display:flex;flex-flow:row wrap").wraps && !look("display:flex;flex-flow:row").wraps);
    assert_eq!([shown("visibility:hidden;display:block"), shown("visibility:hidden;display:block;visibility:visible")], [Shown::None, Shown::Block]);
}

#[test]
fn a_font_is_told_at_once_or_one_by_one() {
    let letters = look("font:italic 700 20px/1.5 'Some Face', serif").letters;
    assert_eq!((letters.italic, letters.bold, letters.size, &*letters.faces), (true, true, 15., "'Some Face', serif"));
    assert_eq!(look("font:italic 700 20px/1.5 serif").line, Some(1.5));
    let letters = look("font-weight:600;font-style:oblique;font-size:150%;font-family:Mono;letter-spacing:1px;text-transform:uppercase;text-decoration:underline line-through").letters;
    assert_eq!((letters.bold, letters.italic, letters.size, &*letters.faces, letters.apart), (true, true, 18., "Mono", 0.75));
    assert_eq!((letters.caps, letters.under, letters.strike), (Caps::Large, true, true));
    let bold = look("font-weight:bold;color:red;font-size:20px");
    assert_eq!(within(&bold, "font-weight:normal;color:inherit;font-size:1.2em").letters, Letters { bold: false, size: 18., ..bold.letters.clone() });
}

#[test]
fn a_line_is_said_for_all_sides_or_one_and_is_taken_back() {
    let lines = |said: &str| look(&format!("display:block;color:red;{said}")).lines.map(|line| line.map(|line| (line.width, line.colour, line.kind)));
    let solid = Some((0.75, RED, Stroke::Solid));
    assert_eq!(lines("border:1px solid"), [solid; 4], "its colour is that of the words");
    assert_eq!(lines("border:1px solid;border-bottom:none"), [solid, solid, None, solid]);
    assert_eq!(lines("border-left:4px dashed #0000ff"), [None, None, None, Some((3., Colour([0, 0, 255]), Stroke::Dashed))]);
    assert_eq!(lines("border:0"), [None; 4]);
    assert_eq!(lines("border:1px solid;border-top-left-radius:4px;border-bottom-right-radius:0"), [solid; 4], "a round corner is no line");
    assert_eq!(lines("border:1px solid;border-width:2px 0"), [Some((1.5, RED, Stroke::Solid)), None, Some((1.5, RED, Stroke::Solid)), None]);
}

#[test]
fn the_start_of_a_line_is_where_it_is_read_from() {
    let left = look("margin-inline-start:10px;padding-inline-end:4px;text-align:start");
    let right = look("direction:rtl;margin-inline-start:10px;padding-inline-end:4px;text-align:start");
    let room = |points: f32| Margin::Room(Length::Points(points));
    assert_eq!((left.margin[LEFT], left.margin[RIGHT], left.padding[RIGHT], left.align), (room(7.5), room(0.), Length::Points(3.), Align::Left));
    assert_eq!((right.margin[LEFT], right.margin[RIGHT], right.padding[LEFT], right.align, right.from_right), (room(0.), room(7.5), Length::Points(3.), Align::Right, true));
}

#[test]
fn what_is_taken_out_to_the_right_ends_the_line_it_is_in() {
    assert_eq!([look("position:absolute;right:0").aside, look("position:absolute;left:0").aside, look("right:0").aside, look("float:right").aside], [Some(Align::Right), None, None, Some(Align::Right)]);
}

#[test]
fn a_value_is_known_by_the_name_it_was_given() {
    let page = look("--accent:red;--soft:var(--accent);--loop:var(--loop)");
    let colour = |said: &str| within(&page, said).letters.colour;
    assert_eq!([colour("color:var(--accent)"), colour("color:var(--soft)"), colour("color:var(--none, #ff0000)"), colour("color:var(--none, var(--accent))")], [RED; 4]);
    assert_eq!([colour("color:var(--none)"), colour("color:var(--loop)")], [Colour::BLACK; 2]);
    assert_eq!(within(&within(&page, "--accent:blue"), "color:var(--accent)").letters.colour, Colour([0, 0, 255]), "the nearest holds");
}

#[test]
fn a_ground_goes_behind_the_words_of_a_line_and_is_the_own_of_anything_else() {
    let chip = look("background:red;border:1px solid red");
    assert_eq!((chip.letters.ground, chip.letters.frame.is_some()), (Some(RED), true));
    let of = |said: &str| look(&format!("display:block;{said}")).ground;
    assert_eq!([of("background:#0000ff;background-image:linear-gradient(red, #0000ff)"), of("background:red;background-image:url(a.png)"), of("background:red;background:none")], [Some(RED), Some(RED), None]);
    let block = look("display:block;background:red;border:1px solid red");
    assert_eq!((block.letters.ground, block.letters.frame.is_some(), block.ground), (None, false, Some(RED)));
    assert_eq!(within(&chip, "font-weight:bold").letters.ground, Some(RED), "it goes on behind the words within");
    assert!(look("border-bottom:1px solid").letters.under, "a line below words is one under them");
}

#[test]
fn a_mark_stands_before_the_lines_or_in_the_first() {
    let of = |said: &str| (look(said).marker.to_string(), look(said).marked_within);
    assert_eq!(of("list-style:square inside"), ("square".into(), true));
    assert_eq!(of("list-style-position:inside;list-style-type:'- '"), ("'- '".into(), true));
    assert_eq!(of("list-style-position:inside;list-style:none"), ("none".into(), false));
    assert!(within(&look("list-style-position:inside"), "").marked_within);
}
