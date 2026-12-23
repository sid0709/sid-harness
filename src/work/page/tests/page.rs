use super::*;
use crate::work::page::{
    look::{Align, BOTTOM, LEFT, TOP},
    value::Colour,
};

const RED: Colour = Colour([255, 0, 0]);
const BLUE: Colour = Colour([0, 0, 255]);

fn page(text: &str) -> Page<'_> {
    Page::read(text, &|_| None)
}

/// The element with this id.
fn at(page: &Page, id: &str) -> At {
    (0..page.tree.len()).find(|at| page.tree.element(*at).is_some_and(|element| element.id.as_deref() == Some(id))).unwrap()
}

fn look<'a>(page: &'a Page, id: &str) -> &'a Look {
    page.look(at(page, id))
}

#[test]
fn the_stronger_of_two_rules_holds_wherever_it_stands() {
    let page = page(
        "<style>#a{color:lime}p{color:blue}.x{color:red!important}p.x{color:black}h1{font-weight:normal}</style>\
         <p id=a class=x style='color:yellow'>one<p id=b>two<p id=c style='color:red'>three<h1 id=d>four</h1><h2 id=e>five</h2>",
    );
    assert_eq!(["a", "b", "c"].map(|id| look(&page, id).letters.colour), [RED, BLUE, RED]);
    assert_eq!(["d", "e"].map(|id| look(&page, id).letters.bold), [false, true], "a page's rule is stronger than the browser's own");
}

#[test]
fn a_length_in_letters_is_told_by_those_it_stands_in_and_what_is_said_of_words_goes_on_within() {
    let page = page("<style>body{font-size:20px}div{font-size:.5em;margin-left:2em;color:red;padding:5px}p{font-size:2rem;margin:0}</style><div id=a>a<b id=b>b</b><p id=c>c</div>");
    assert_eq!([look(&page, "a"), look(&page, "b"), look(&page, "c")].map(|look| look.letters.size), [7.5, 7.5, 24.]);
    assert_eq!(look(&page, "a").margin[LEFT], look::Margin::Room(Length::Points(15.)));
    assert_eq!([look(&page, "b").letters.colour, look(&page, "c").letters.colour], [RED; 2]);
    assert_eq!(look(&page, "c").padding[TOP], Length::Points(0.), "its room is its own");
}

#[test]
fn what_an_attribute_says_of_a_look_is_weaker_than_any_rule() {
    let old = "<table id=t width='50%' border=1 cellpadding=4 bgcolor='#ff0000' align=center><tr><td id=a align=right valign=top width=80>a<td id=b>b</table><font id=f color=blue size=5>f</font><ol id=l type=A><li id=i>i</ol>";
    let read = page(old);
    let (table, cell) = (look(&read, "t"), look(&read, "a"));
    assert_eq!((table.width, table.ground, table.margin[LEFT]), (Some(Length::Part(0.5)), Some(RED), look::Margin::Rest));
    assert_eq!((cell.align, cell.down, cell.width, cell.padding[TOP]), (Align::Right, Align::Left, Some(Length::Points(60.)), Length::Points(3.)));
    assert!(cell.lines.iter().all(Option::is_some));
    assert_eq!((look(&read, "f").letters.colour, look(&read, "f").letters.size), (BLUE, 18.));
    assert_eq!(&*look(&read, "i").marker, "upper-alpha");
    let ruled = format!("<style>td{{padding:0;border:none;text-align:left}}</style>{old}");
    let ruled = page(&ruled);
    let cell = look(&ruled, "a");
    assert_eq!((cell.align, cell.padding[TOP], cell.lines[BOTTOM]), (Align::Left, Length::Points(0.), None));
}

#[test]
fn the_sheets_a_page_names_are_read_where_they_are_named() {
    let text = "<link rel=stylesheet href=a.css><style>p{color:red}</style><link rel=stylesheet href=screen.css media=screen><link rel=stylesheet href=gone.css><p id=a>a";
    let page = Page::read(text, &|name| match name {
        "a.css" => Some("p{color:blue;font-size:20px}".into()),
        "screen.css" => Some("p{color:lime}".into()),
        _ => None,
    });
    assert_eq!((look(&page, "a").letters.colour, look(&page, "a").letters.size), (RED, 15.));
}

#[test]
fn the_paper_is_as_large_as_the_page_says() {
    let paper = |rule: &str| {
        let text = format!("<style>@page{{{rule}}}</style>a");
        let (size, margins) = page(&text).paper();
        (size.map(f32::round), margins.map(f32::round))
    };
    assert_eq!(paper(""), ([612., 792.], [29.; 4]));
    assert_eq!(paper("size:A4 landscape;margin:1cm 2cm"), ([842., 595.], [28., 57., 28., 57.]));
    assert_eq!(paper("size:6in 9in;margin:0;margin-left:1in"), ([432., 648.], [0., 0., 0., 72.]));
    assert_eq!(paper("size:landscape;margin:10%"), ([792., 612.], [61., 79., 61., 79.]), "a part is one of the side it stands at");
}

#[test]
fn what_a_sheet_puts_before_and_after_stands_among_what_is_held() {
    let page = page(
        "<style>p::before{content:'Note: ';color:red}p::after{content:'.'}img::before{content:'no'}\
         h2::after{content:'';display:block;height:3px;background:red}b::after{content:'';color:red}u::before{content:none}</style>\
         <p id=a>one<p id=b>two<img id=c><h2 id=e>title</h2><b id=f>bold</b><u id=g>under</u>",
    );
    assert_eq!([page.words(at(&page, "a")), page.words(at(&page, "b"))], ["Note: one.", "Note: two."]);
    let (put, said) = page.before(at(&page, "a")).unwrap();
    assert_eq!((page.look(*put).letters.colour, said.words.as_str()), (RED, "Note: "));
    let held = |id: &str| page.tree.children(at(&page, id)).len();
    assert_eq!([held("c"), held("e"), held("f"), held("g")], [0, 2, 1, 1], "nothing goes into a picture; a bar is seen, and an empty word is not");
}

#[test]
fn the_mark_of_an_item_has_a_look_of_its_own() {
    let page = page("<style>li::marker{color:red}li.own::marker{content:'→ '}</style><ul><li id=a>a<li id=b class=own>b</ul><p id=c>c");
    let mark = |id: &str| page.mark(at(&page, id)).map(|(look, said)| (look.letters.colour, said.as_ref().map(|said| said.words.clone())));
    assert_eq!([mark("a"), mark("b"), mark("c")], [Some((RED, None)), Some((RED, Some("→ ".into()))), None]);
    assert_eq!(page.words(at(&page, "b")), "b", "it is not among the item's words");
}

#[test]
fn what_stands_at_the_edges_of_the_paper_is_kept_with_its_look() {
    let page = page("<style>body{font-size:10px}@page{@bottom-right{content:counter(page);color:red}@top-left{content:'Plan';font-size:2em}}</style>a");
    let edges: Vec<(&str, f32, Colour)> = page.running.iter().map(|(name, look)| (name.as_str(), look.letters.size, look.letters.colour)).collect();
    assert_eq!(edges, [("bottom-right", 7.5, RED), ("top-left", 15., Colour::BLACK)]);
}
