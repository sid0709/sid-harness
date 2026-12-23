use super::*;
use crate::work::{
    markup::{Piece, xml},
    office::{self, Office},
    zip::Zip,
};

#[path = "tests/any.rs"]
mod any;

/// A page made into a document: its parts, by their names.
struct Made(Zip<'static>);

impl Made {
    fn part(&self, name: &str) -> String {
        self.0.text(name).unwrap()
    }

    fn body(&self) -> String {
        self.part("word/document.xml")
    }

    /// The document as it is read back.
    fn words(&self) -> String {
        office::words(&self.0, Office::Word).unwrap()
    }

    /// The paragraphs of its body that hold these words, as they are written.
    fn paragraph(&self, words: &str) -> String {
        let body = self.body();
        let found: Vec<&str> = body.split("<w:p>").skip(1).filter(|one| one.contains(&format!(">{words}"))).collect();
        assert_eq!(found.len(), 1, "{words:?} stands in {} paragraphs of {body}", found.len());
        found[0].split("</w:p>").next().unwrap().to_owned()
    }

    fn has(&self, words: &str, parts: &[&str]) {
        let paragraph = self.paragraph(words);
        parts.iter().for_each(|part| assert!(paragraph.contains(part), "{part} is not in {paragraph}"));
    }
}

/// Every value an attribute has in the text.
fn values<'a>(text: &'a str, start: &str) -> Vec<&'a str> {
    text.split(start).skip(1).filter_map(|rest| rest.split('"').next()).collect()
}

fn made(page: &str) -> Made {
    let png = |_: &[u8], _: &str, _: [f32; 2]| Some(picture());
    let document = written(page, &|name| (name == "photo.png").then(picture), &png);
    let zip = Zip::open(Box::leak(document.bytes.into_boxed_slice())).unwrap();
    // Each of its parts opens and closes what it opens.
    for name in zip.names().filter(|name| name.ends_with(".xml") || name.ends_with(".rels")) {
        let mut open = Vec::new();
        for piece in xml(&zip.text(name).unwrap()) {
            match piece {
                Piece::Open { name, closed: false, .. } => open.push(name.to_owned()),
                Piece::Close(closed) => assert_eq!(open.pop().as_deref(), Some(closed), "in {name}"),
                _ => {}
            }
        }
        assert!(open.is_empty(), "{name} leaves {open:?} open");
    }
    Made(zip)
}

/// A page with nothing around it: the browser's own margins of the body and the paragraphs are none.
fn plain(style: &str, body: &str) -> Made {
    made(&format!("<style>@page{{size:400pt 600pt;margin:50pt}}body,p,ul,ol,h1,h2{{margin:0}}body{{font:10pt Arial}}{style}</style>{body}"))
}

fn picture() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(40, 20).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn a_page_says_the_same_as_a_document() {
    let page = "<!DOCTYPE html><html lang=en><head><title>Not said</title><style>.gone{display:none}</style></head><body>\
        <h1>Plan &amp; notes</h1><p>One <b>bold</b>\n  word, <i>one</i>&nbsp;more.<br>Next line.</p>\
        <ul><li>first<ol><li>deep<li>deeper</ol><li>second</ul><p class=gone>hidden</p>\
        <table><tr><th>Tool<th>Years<tr><td>Crane<td>5</table><pre>a  b\n c</pre>\
        <p>See <a href='https://example.org/a'>the site</a>, or <a href='mailto:ada@example.org'>ada@example.org</a>.</p>\
        <select><option>no<option selected>yes</select><script>no()</script></body></html>";
    assert_eq!(
        made(page).words(),
        "# Plan & notes\nOne bold word, one\u{A0}more.\nNext line.\n- first\n  1. deep\n  2. deeper\n- second\nTool | Years\nCrane | 5\na  b\n c\nSee the site (https://example.org/a), or ada@example.org.\nyes"
    );
}

#[test]
fn headings_and_links_are_words_own_and_the_page_is_named() {
    let made = made("<html lang=de><title>The plan</title><h1 id=top>One</h1><h3>Three</h3><p><a href='#top'>up</a> <a href='https://example.org/?a=1&b=2'>out</a> <a href='#nowhere'>nowhere</a>");
    made.has("One", &["<w:pStyle w:val=\"Heading1\"/>", "<w:bookmarkStart w:id=\"1\" w:name=\"place1_top\"/>", "<w:bookmarkEnd w:id=\"1\"/>"]);
    made.has("Three", &["<w:pStyle w:val=\"Heading3\"/>"]);
    made.has("up", &["<w:hyperlink w:anchor=\"place1_top\"", "<w:hyperlink r:id=\"link1\""]);
    assert_eq!(made.body().matches("<w:hyperlink").count(), 2, "a link to nothing is words");
    assert!(made.part("word/_rels/document.xml.rels").contains("Target=\"https://example.org/?a=1&amp;b=2\" TargetMode=\"External\""));
    assert!(made.part("word/styles.xml").contains("<w:outlineLvl w:val=\"2\"/>") && made.part("word/styles.xml").contains("w:val=\"de"));
    assert!(made.part("docProps/core.xml").contains("The plan"));
}

#[test]
fn words_at_both_ends_of_a_line_stay_one_line() {
    let ends = "<div class=r><span>Uber alles</span><span>2020</span></div>";
    for (style, body) in [
        (".r{display:flex;justify-content:space-between}", ends),
        (".r{display:grid;grid-template-columns:1fr auto}", ends),
        (".r{display:flex}.r span:last-child{margin-left:auto}", ends),
        ("i{float:right}", "<p><i>2020</i>Uber alles</p>"),
        ("p{position:relative}i{position:absolute;right:0}", "<p>Uber alles <i>2020</i></p>"),
    ] {
        let made = plain(style, body);
        assert_eq!(made.words(), "Uber alles\t2020", "{style}");
        made.has("Uber alles", &["<w:tabs><w:tab w:val=\"right\" w:pos=\"6000\"/></w:tabs>", "<w:tab/>"]);
    }
    let title = plain(".r{display:flex;justify-content:space-between}", "<div class=r><h2>Work</h2><span>2020</span></div>");
    title.has("Work", &["<w:pStyle w:val=\"Heading2\"/>", "<w:tab/>"]);
}

#[test]
fn columns_are_as_wide_as_the_page_has_them() {
    let widths = |style: &str, body: &str| values(&plain(style, body).body(), "<w:gridCol w:w=\"").into_iter().map(|width| width.parse::<i32>().unwrap() / 20).collect::<Vec<_>>();
    let two = "<div class=r><div><p>a<p>b</div><div><p>c<p>d</div></div>";
    assert_eq!(widths(".r{display:grid;grid-template-columns:1fr 2fr}", two), [100, 200]);
    assert_eq!(widths(".r{display:flex;gap:20pt}.r div{flex:1}", two), [160, 140], "the room between them is a part of the first");
    assert_eq!(widths(".r{display:flex}.r div:first-child{width:80pt;padding:0 10pt}.r div:last-child{flex:1}", two), [100, 200]);
    assert_eq!(widths("*{box-sizing:border-box}.r{display:flex}.r div:first-child{width:80pt;padding:0 10pt}.r div:last-child{flex:1}", two), [80, 220]);
    assert_eq!(widths(".r div{display:inline-block;width:50%}", two), [150, 150]);
    assert_eq!(widths(".r div{float:left;width:30%}.r div:last-child{width:70%}", two), [90, 210]);
    let table = |cols: &str, cells: &str| format!("<table class=r>{cols}<tr>{cells}</tr></table>");
    assert_eq!(widths(".r{width:100%}td{padding:0}", &table("<col width='20%'><col width='50%'><col>", "<td>a<td>b<td>c")), [60, 150, 90]);
    assert_eq!(widths(".r{width:100%;table-layout:fixed}td{padding:0}", &table("", "<td style='width:60pt'>a<td>b<td>much longer than the others are")), [60, 120, 120]);
    assert_eq!(widths("td{padding:0 5pt}", &table("", "<td style='width:40pt'>a<td style='width:60pt'>b")), [50, 70]);
    assert_eq!(widths("td{padding:0}.r{width:200pt}", &table("", "<td style='width:40pt'>a<td style='width:60pt'>b")), [80, 120], "columns that say less than their table grow alike");
}

#[test]
fn a_table_keeps_its_spans_its_head_and_its_order() {
    let made = plain(
        "td,th{border:1px solid #333;padding:2pt}caption{caption-side:bottom}",
        "<table>stray<caption>Below it</caption><tfoot><tr><td colspan=3>foot</tfoot><tr><th>a<th>b<th>c<tr><td rowspan=2>down<td colspan=2>over<tr><td>x<td>y</table>",
    );
    assert_eq!(made.words(), "stray\na | b | c\ndown | over\n | x | y\nfoot\nBelow it");
    let body = made.body();
    assert_eq!((values(&body, "<w:gridSpan w:val=\""), body.matches("<w:tblHeader/>").count()), (vec!["2", "3"], 1));
    assert_eq!((body.matches("<w:vMerge w:val=\"restart\"/>").count(), body.matches("<w:vMerge/>").count()), (1, 1));
    assert!(body.contains("<w:top w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/>"));
    made.has("Below it", &["<w:pStyle w:val=\"Caption\"/>"]);
}

#[test]
fn a_cell_goes_down_no_further_than_its_part_of_the_table() {
    let made = plain("td,th{border:1px solid #333}", "<table><thead><tr><th rowspan=3>a<th>b</thead><tbody><tr><td>c<td>d<tr><td rowspan=9>e<td>f<tr><td>g</tbody></table>");
    assert_eq!(made.words(), "a | b\nc | d\ne | f\n | g");
    let body = made.body();
    assert_eq!((body.matches("<w:vMerge/>").count(), body.matches("<w:bottom w:val=\"single\"").count()), (1, 7), "every cell but the one that goes on below has its line: {body}");
}

#[test]
fn the_marks_of_a_list_are_those_the_page_draws() {
    let made = plain(
        "ul,ol{padding-left:30pt}.own{list-style:none;padding:0}.own li{position:relative;padding-left:20pt}.own li::before{content:'✓';position:absolute;left:0;color:#008000}\
         .step{list-style:none;counter-reset:s}.step li{counter-increment:s}.step li::before{content:'Step ' counter(s) ': ';font-weight:bold}li.m::marker{color:#ff0000}",
        "<ul><li>sign</ul><ul class=own><li>checked</ul><ol class=step><li>open</ol><ol start=4 type=a><li class=m>fourth</ol><ol><li>first</ol><ul style='list-style:inside'><li>within</ul>",
    );
    assert_eq!(made.words(), "- sign\n- checked\nStep 1: open\nd. fourth\n1. first\n- within");
    made.has("sign", &["<w:ind w:left=\"600\" w:hanging=\"300\"/>"]);
    made.has("checked", &["<w:ind w:left=\"400\" w:hanging=\"400\"/>"]);
    made.has("open", &["<w:ind w:left=\"600\"/>"]);
    let numbering = made.part("word/numbering.xml");
    let level = |list: usize| numbering.split("<w:abstractNum ").nth(list + 1).unwrap().split("</w:lvl>").next().unwrap();
    assert!(level(1).contains("<w:lvlText w:val=\"✓\"/>") && level(1).contains("<w:rPr><w:color w:val=\"008000\"/></w:rPr>"), "{}", level(1));
    assert!(level(2).contains("<w:suff w:val=\"space\"/><w:lvlText w:val=\"Step %1:\"/>") && level(2).contains("<w:b/>"), "{}", level(2));
    assert!(level(3).contains("<w:start w:val=\"4\"/><w:numFmt w:val=\"lowerLetter\"/>") && level(3).contains("FF0000"), "{}", level(3));
    assert!(level(5).contains("<w:suff w:val=\"space\"/>") && !level(4).contains("<w:suff"), "{numbering}");
}

#[test]
fn the_room_between_two_is_the_larger_of_theirs_and_is_said_once() {
    let made = plain("p{margin:10pt 0}h2{margin:20pt 0 4pt;font-size:14pt}.b{padding:6pt 0}", "<p>one<p>two<h2>head</h2><p>three<div class=b><p>four</div><p>five");
    let room = |words: &str| {
        let paragraph = made.paragraph(words);
        let own = [values(&paragraph, "w:before=\"").first().copied().map(str::to_owned), values(&paragraph, "w:after=\"").first().copied().map(str::to_owned)];
        own.map(|room| room.map_or("-".into(), |room| room))
    };
    let expected = [["200", "200"], ["-", "-"], ["0", "520"], ["0", "520"]].map(|room| room.map(str::to_owned));
    assert_eq!([room("one"), room("two"), room("three"), room("four")], expected, "a padding keeps two margins apart; before a heading there is none");
    let styles = made.part("word/styles.xml");
    let of = |id: &str| styles.split(&format!("w:styleId=\"{id}\"")).nth(1).unwrap().split("</w:style>").next().unwrap().to_owned();
    assert!(of("Heading2").contains("<w:spacing w:before=\"400\" w:after=\"200\""), "{}", of("Heading2"));
}

#[test]
fn a_line_above_stands_between_the_room_outside_and_the_room_within() {
    let room = |style: &str, body: &str| {
        let made = plain(&format!("div{{margin:20pt 0;padding:10pt 0}}{style}"), &format!("<p>a<p>b<p>c<p>d<p>one{body}<p>end<p>e<p>f"));
        let told = |words: &str, name: &str| values(&made.paragraph(words), name).first().map_or("-".into(), |value| value.to_string());
        let line = |words: &str| made.paragraph(words).split("<w:pBdr>").nth(1).map_or("-".into(), |lines| values(lines, "w:space=\"").join(" "));
        (told("one", "w:after=\""), line("two"), told("two", "w:after=\""))
    };
    let of = |after: &str, line: &str, end: &str| (after.to_owned(), line.to_owned(), end.to_owned());
    assert_eq!(room("div{border-top:1pt solid}", "<div><p>two</div>"), of("400", "10", "600"));
    assert_eq!(room("div{border-top:1pt solid;border-bottom:1pt solid}div p{margin:4pt 0}", "<div><p>two</div>"), of("400", "14 14", "400"), "the margins within are within the lines");
    assert_eq!(room("div{border-top:1pt solid;padding:0}div p{margin:30pt 0 0}", "<div><p>two</div>"), of("400", "30", "400"), "a line keeps the two margins apart");
    let made = plain("div{border-top:1pt solid;border-bottom:2pt solid;padding:6pt 0}section{display:flex}article{width:50%}", "<p>one<div><section><article><p>a<p>b</article><article><p>c<p>d</article></section></div><p>end");
    let body = made.body();
    let (before, after) = body.split_once("<w:tbl>").unwrap();
    assert!(before.rsplit("<w:p>").next().unwrap().contains("<w:top w:val=\"single\" w:sz=\"8\""), "above columns the line is one of its own: {before}");
    assert!(after.split("</w:tbl>").nth(1).unwrap().contains("<w:top w:val=\"single\" w:sz=\"16\""), "and below them: {after}");
}

#[test]
fn the_paper_its_margins_and_what_stands_at_its_edges_are_the_pages() {
    let made = made("<style>@page{size:A4 landscape;margin:20mm 15mm;@bottom-center{content:'Page ' counter(page) ' of ' counter(pages)}@top-right{content:'Plan'}}body{margin:0}</style><p>a");
    let body = made.body();
    assert!(body.contains("<w:pgSz w:w=\"16838\" w:h=\"11906\" w:orient=\"landscape\"/>"), "{body}");
    assert!(body.contains("w:right=\"850\"") && body.contains("w:left=\"850\"") && body.contains("w:top=\"1134\""), "{body}");
    assert!(body.contains("<w:headerReference") && body.contains("<w:footerReference"));
    let footer = made.part("word/footer.xml");
    assert!(footer.contains("Page ") && footer.contains("\" PAGE \"") && footer.contains("\" NUMPAGES \"") && footer.contains("w:val=\"center\""), "{footer}");
    assert_eq!(made.words(), "Plan\n\na\n\nPage 1 of 1");
    let none = plain("@page{margin:0}body{padding:30pt}", "<p>a<p>b<p>c").body();
    assert_eq!((values(&none, "w:left=\""), values(&none, "w:top=\""), values(&none, "w:before=\"")), (vec!["600"], vec!["600"], vec![]), "the room a page keeps itself is the margin of the paper, once");
    let lined = |paper: &str| plain(&format!("@page{{margin:{paper}}}body{{padding:30pt}}div{{border-top:1pt solid;padding-top:8pt}}"), "<div><p>a</div><p>b<p>c<p>d");
    let (none, some) = (lined("0").body(), lined("40pt"));
    assert_eq!((values(&none, "w:top=\""), values(&none, "w:space=\""), values(&none, "w:before=\"")), (vec!["600"], vec!["8"], vec![]), "{none}");
    assert_eq!((values(&some.body(), "w:top=\""), values(&some.paragraph("a"), "w:before=\"")), (vec!["800"], vec!["600"]), "what stands within a line is not above it");
}

#[test]
fn what_is_painted_behind_words_and_around_them_is_kept() {
    let made = plain(
        ".n{background:#ffeeaa;padding:6pt;border-left:3pt solid #cc0000}.b{border:1pt solid #000;padding:8pt}.c{background:#112233;color:#fff;border-radius:4px;padding:0 4px}",
        "<p class=n>note</p><div class=b><p>boxed one<p>boxed two</div><p>a <span class=c>chip</span> in words<hr><p>end",
    );
    made.has("note", &["w:fill=\"FFEEAA\"", "<w:left w:val=\"single\" w:sz=\"24\" w:space=\"6\" w:color=\"CC0000\"/>"]);
    let body = made.body();
    assert!(body.contains("<w:tbl>") && body.split("<w:tbl>").nth(1).unwrap().split("</w:tbl>").next().unwrap().matches("boxed").count() == 2, "more than one paragraph in a box is a cell");
    made.has("chip", &["<w:color w:val=\"FFFFFF\"/>", "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"112233\"/>"]);
    assert_eq!(made.words(), "note\nboxed one\nboxed two\na chip in words\nend");
}

#[test]
fn a_ground_goes_as_far_as_the_margins_within_it() {
    let made = plain(".n{background:#eeeeee;padding:6pt;margin:20pt 0}.n p{margin:4pt 0 10pt}", "<p>a<p>b<p>c<p>one<div class=n><p>two</div><p>end<p>e");
    let two = made.paragraph("two");
    assert_eq!(values(two.split("<w:pBdr>").nth(1).unwrap().split("</w:pBdr>").next().unwrap(), "w:space=\""), ["10", "6", "16", "6"], "{two}");
    assert_eq!((values(&made.paragraph("one"), "w:after=\""), values(&two, "w:after=\""), values(&two, "w:before=\"")), (vec!["400"], vec!["400"], vec!["0"]));
}

#[test]
fn pictures_stand_where_they_do_and_say_what_they_show() {
    let page = "<style>body{margin:0}</style><p>Before <img src=photo.png alt='A boat' width=20> after<p><img src=photo.png style='float:right;width:30pt' alt=boat>Around it<p><img src=gone.png alt='Not there'><svg width=10 height=10></svg>";
    let made = made(page);
    let body = made.body();
    assert_eq!((body.matches("<wp:inline").count(), body.matches("<wp:anchor").count(), body.matches("<wp:wrapSquare").count()), (2, 1, 1));
    assert!(body.contains("descr=\"A boat\"") && body.contains("<wp:extent cx=\"190500\" cy=\"95250\"/>") && body.contains("<wp:align>right</wp:align>"), "{body}");
    assert_eq!(made.0.names().filter(|name| name.starts_with("word/media/")).count(), 2, "one picture shown twice is kept once");
    assert_eq!(made.words(), "Before  after\nAround it\nNot there");
    assert_eq!(written(page, &|_| None, &|_, _, _| None).missing, ["photo.png", "gone.png"]);
}

#[test]
fn signs_a_document_cannot_hold_are_in_no_part_of_it() {
    let page = "<html lang='de&#6;'><title>The&#2; plan</title><style>li::marker{content:'\\1 -'}</style><p style='font-family:A&#5;rial'><a href='https://example.org/&#3;x'>to</a><img src=photo.png alt='A&#4; boat'><ul><li>one</ul>";
    let made = made(page);
    for name in made.0.names().filter(|name| name.ends_with(".xml") || name.ends_with(".rels")) {
        let bad: Vec<char> = made.part(name).chars().filter(|sign| sign.is_control() && !matches!(sign, '\n' | '\r' | '\t')).collect();
        assert!(bad.is_empty(), "{bad:?} in {name}");
    }
    assert!(made.part("docProps/core.xml").contains("The plan") && made.body().contains("A boat") && made.part("word/numbering.xml").contains("w:val=\"-\""));
}

#[test]
fn what_is_read_from_the_right_begins_there() {
    let made = plain("ul{padding-right:30pt}", "<div dir=rtl><p>שלום<ul><li>אחד</ul></div>");
    made.has("שלום", &["<w:bidi/>", "<w:jc w:val=\"left\"/>", "<w:rtl/>"]);
    made.has("אחד", &["<w:bidi/>", "<w:ind w:left=\"600\" w:hanging=\"300\"/>"]);
}
