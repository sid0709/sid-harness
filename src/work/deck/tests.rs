use serde_json::json;

use super::*;
use crate::work::{markup::{Piece, attribute, xml}, office, zip::Zip};
use read::Mark;

const PLAN: &str = "# Launch plan\nWhat we do before March\n\n## Goal\n- Launch on **March 1**\n- Ten first customers\n  - five from partners\n1. Read *what* people write\nA line of text\nNotes: Say thanks first.\nThen the date.\n\n## Who does what\n| Who | Task |\n|---|---|\n| Ana | Price list & page |\n\n---\n- No title, see [the plan](https://example.com/plan?a=1&b=2)\n\n# Thank you\n";

/// The slides of `markdown`, each as its title and its lines: their marks, how deep they stand, and their words.
fn told(markdown: &str) -> Vec<(String, Vec<String>)> {
    let mark = |mark| match mark {
        Mark::Plain => "",
        Mark::Point => "- ",
        Mark::Number => "1. ",
    };
    slides(Some(&json!(markdown))).unwrap().into_iter().map(|slide| (slide.title, slide.lines.iter().map(|line| format!("{}{}{}", "  ".repeat(line.level), mark(line.mark), line.words())).collect())).collect()
}

/// The words of a file, as they are read of any PowerPoint file.
fn words(bytes: &[u8]) -> String {
    let zip = Zip::open(bytes).unwrap();
    assert_eq!(office::kind(&zip), Some(office::Office::Slides));
    office::words(&zip, office::Office::Slides).unwrap()
}

#[test]
fn slides_are_read_from_markdown() {
    let slides = slides(Some(&json!(PLAN))).unwrap();
    let of = |at: usize| (slides[at].title.as_str(), slides[at].opening, slides[at].lines.len(), slides[at].table.len());
    assert_eq!((0..slides.len()).map(of).collect::<Vec<_>>(), [("Launch plan", true, 1, 0), ("Goal", false, 5, 0), ("Who does what", false, 0, 2), ("", false, 1, 0), ("Thank you", true, 0, 0)]);
    assert_eq!(slides[1].notes, "Say thanks first.\nThen the date.");
    assert_eq!(told(PLAN)[1].1, ["- Launch on March 1", "- Ten first customers", "  - five from partners", "1. Read what people write", "A line of text"]);
    let link = &slides[3].lines[0].runs[1];
    assert_eq!((link.text.as_str(), link.link.as_deref()), ("the plan", Some("https://example.com/plan?a=1&b=2")));
    // A deck whose slides all begin with one sign: what has points is no title slide.
    assert!(told("# One\n- a\n# Two\nText\n- b").iter().all(|(_, lines)| !lines.is_empty()));
    assert!(!super::slides(Some(&json!("# One\n- a"))).unwrap()[0].opening);
    // A smaller heading is a line in bold, and the second line of a point belongs to it.
    assert_eq!(told("## A\n### Part\n- one\n  goes on\n\n---\n---\n## B"), [("A".into(), vec!["Part".into(), "- one goes on".into()]), ("B".into(), vec![])]);
}

#[test]
fn slides_are_read_from_a_list_too() {
    let given = json!([{"title": "Launch", "subtitle": "in March"}, {"title": "Goal", "points": ["Ten customers", ["from partners", ["by April"]], "Low cost"], "notes": "Say thanks."}, {"title": "Costs", "table": [["What", "Sum"], ["Video", 300]]}, "## Last\n- done"]);
    let slides = slides(Some(&given)).unwrap();
    assert_eq!(slides.iter().map(|slide| slide.opening).collect::<Vec<_>>(), [true, false, false, false]);
    assert_eq!(slides[1].lines.iter().map(|line| (line.level, line.words())).collect::<Vec<_>>(), [(0, "Ten customers".into()), (1, "from partners".into()), (2, "by April".into()), (0, "Low cost".into())]);
    assert_eq!((slides[1].notes.as_str(), slides[2].shown(), slides[3].title.as_str()), ("Say thanks.", ["Costs", "What", "Sum", "Video", "300"].map(String::from).to_vec(), "Last"));
}

#[test]
fn what_cannot_be_put_in_is_refused_before_anything_is_made() {
    for (given, why) in [
        (json!(""), "no slide to make"),
        (json!([{"title": "A", "image": "cat.png"}]), "has no \"image\""),
        (json!("## A\n![cat](https://example.com/cat.png)"), "a picture cannot be put in"),
        (json!([{"title": "A", "table": "x"}]), "a table is a list of rows"),
        (json!([{"points": []}]), "holds nothing"),
    ] {
        let error = slides(Some(&given)).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
    assert!(pptx("A", " \n").is_err());
}

#[test]
fn a_deck_is_a_powerpoint_file_whose_parts_hold_together() {
    let bytes = pptx("Launch & plan", PLAN).unwrap();
    let read = words(&bytes);
    for said in ["## Slide 1\nLaunch plan\nWhat we do before March", "Launch on March 1", "Notes: Say thanks first. Then the date.", "Price list & page", "No title, see the plan", "## Slide 5\nThank you"] {
        assert!(read.contains(said), "{said:?} in {read}");
    }
    let zip = Zip::open(&bytes).unwrap();
    let names: Vec<String> = zip.names().map(str::to_owned).collect();
    let kinds = zip.text("[Content_Types].xml").unwrap();
    for name in &names {
        // Each tag that is opened is closed.
        let mut open: Vec<String> = Vec::new();
        for piece in xml(&zip.text(name).unwrap()) {
            match piece {
                Piece::Open { name, closed: false, .. } if !name.starts_with('?') => open.push(name.to_owned()),
                Piece::Close(close) => assert_eq!(open.pop().as_deref(), Some(close), "{name}"),
                _ => {}
            }
        }
        assert!(open.is_empty(), "{name}: {open:?}");
        assert!(name.ends_with(".rels") || name == "[Content_Types].xml" || kinds.contains(&format!("PartName=\"/{name}\"")), "{name} has no kind");
        // Each part it leads to is there.
        let folder = name.strip_suffix(".rels").and_then(|name| name.split_once("_rels/")).map(|(folder, _)| folder);
        for piece in folder.map(|_| zip.text(name).unwrap()).iter().flat_map(|links| xml(links)) {
            let Piece::Open { name: "Relationship", attributes, .. } = piece else { continue };
            let target = attribute(attributes, "Target").unwrap().into_owned();
            if attribute(attributes, "TargetMode").is_none() {
                let path = match target.strip_prefix("../") {
                    Some(beside) => format!("ppt/{beside}"),
                    None => format!("{}{target}", folder.unwrap()),
                };
                assert!(names.contains(&path), "{name} leads to {path}");
            }
        }
    }
    assert!(zip.text("ppt/slides/_rels/slide4.xml.rels").unwrap().contains("https://example.com/plan?a=1&amp;b=2"));
    assert!(zip.text("docProps/core.xml").unwrap().contains("<dc:title>Launch &amp; plan</dc:title>"));
}

/// The sizes a slide's words are written in, in hundredths of a point; none where the layout's own is taken.
fn sizes(markdown: &str) -> Vec<u32> {
    let bytes = pptx("A", markdown).unwrap();
    let slide = Zip::open(&bytes).unwrap().text("ppt/slides/slide1.xml").unwrap();
    slide.split(" sz=\"").skip(1).map(|rest| rest.split('"').next().unwrap().parse().unwrap()).collect()
}

#[test]
fn words_are_written_as_large_as_they_fit() {
    assert_eq!(sizes("## Goal\n- one\n- two"), [0u32; 0], "the layout's sizes will do");
    let many = |count: usize| format!("## Goal\n{}", "- a point that says something of some length, so that it takes two lines of the slide at a large size\n".repeat(count));
    let (some, more, most) = (sizes(&many(6)), sizes(&many(9)), sizes(&many(40)));
    assert!(some[0] < 2000 && more[0] < some[0] && most[0] == 1000, "{some:?} {more:?} {most:?}");
    assert!(sizes(&format!("## {}\n- one", "A title of many words ".repeat(6)))[0] < 2600);
    assert!(sizes(&format!("## 제목\n{}", "- 한국어로 쓴 긴 문장은 같은 글자 수라도 영어보다 자리를 더 많이 차지합니다, 그래서 더 작게 씁니다\n".repeat(7)))[0] < 2000);
}
