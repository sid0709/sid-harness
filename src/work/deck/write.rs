//! The files a presentation is made of. Its words stand in the boxes of a few plain layouts (`*.xml` beside this), so that whoever
//! goes on with it in an editor finds titles and points and not loose text; and they are written as large as they fit.

use crate::work::{markup::in_xml, zip::pack};

use super::read::{Line, Mark, Run, Slide};

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const SPACES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const TREE: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>";
const LINKS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The layouts, as the master lists them: a title slide, a title with points, a title alone.
const LAYOUTS: [&str; 3] = [include_str!("opening.xml"), include_str!("points.xml"), include_str!("alone.xml")];
/// How many of PowerPoint's units are a point.
const POINT: f64 = 12_700.0;
/// The box under a title: how far from the left and the top, how wide, how high.
const BODY: [f64; 4] = [457_200.0, 1_188_720.0, 8_229_600.0, 3_497_580.0];
/// What a box keeps free at its edges, both sides together, in points.
const EDGES: (f64, f64) = (14.4, 7.2);
/// The colours of a table's lines: those of its first row, which is dark, and those between the others.
const HEADER: &str = "12263F";
const RULE: &str = "D5DCE6";
/// The sizes tried for the points, the largest first: that of the layout, then smaller ones.
const SIZES: [f64; 7] = [20.0, 18.0, 16.0, 14.0, 12.0, 11.0, 10.0];

pub(super) fn packed(title: &str, slides: &[Slide]) -> Vec<u8> {
    let mut parts: Vec<(String, String)> = Vec::new();
    let mut kinds = String::new();
    let mut listed = String::new();
    let mut linked = link(1, "slideMaster", "slideMasters/slideMaster1.xml") + &link(2, "notesMaster", "notesMasters/notesMaster1.xml") + &link(3, "theme", "theme/theme1.xml");
    let kind = |kinds: &mut String, name: &str, kind: &str| kinds.push_str(&format!("<Override PartName=\"/ppt/{name}\" ContentType=\"application/vnd.openxmlformats-officedocument.{kind}+xml\"/>"));
    kind(&mut kinds, "presentation.xml", "presentationml.presentation.main");
    kind(&mut kinds, "slideMasters/slideMaster1.xml", "presentationml.slideMaster");
    kind(&mut kinds, "notesMasters/notesMaster1.xml", "presentationml.notesMaster");
    for (at, layout) in LAYOUTS.iter().enumerate() {
        let name = format!("slideLayouts/slideLayout{}.xml", at + 1);
        kind(&mut kinds, &name, "presentationml.slideLayout");
        parts.push((format!("ppt/{name}"), (*layout).to_string()));
        parts.push((format!("ppt/slideLayouts/_rels/slideLayout{}.xml.rels", at + 1), links(&link(1, "slideMaster", "../slideMasters/slideMaster1.xml"))));
    }
    for (at, theme) in ["theme/theme1.xml", "theme/theme2.xml"].into_iter().enumerate() {
        kind(&mut kinds, theme, "theme");
        parts.push((format!("ppt/theme/theme{}.xml", at + 1), include_str!("theme.xml").to_string()));
    }
    for (at, slide) in slides.iter().enumerate() {
        let number = at + 1;
        kind(&mut kinds, &format!("slides/slide{number}.xml"), "presentationml.slide");
        listed.push_str(&format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 255 + number, 9 + number));
        linked.push_str(&link(9 + number, "slide", &format!("slides/slide{number}.xml")));
        let (written, mut its) = page(slide);
        parts.push((format!("ppt/slides/slide{number}.xml"), written));
        if !slide.notes.is_empty() {
            kind(&mut kinds, &format!("notesSlides/notesSlide{number}.xml"), "presentationml.notesSlide");
            its.push_str(&link(2, "notesSlide", &format!("../notesSlides/notesSlide{number}.xml")));
            parts.push((format!("ppt/notesSlides/notesSlide{number}.xml"), said(&slide.notes)));
            parts.push((format!("ppt/notesSlides/_rels/notesSlide{number}.xml.rels"), links(&(link(1, "notesMaster", "../notesMasters/notesMaster1.xml") + &link(2, "slide", &format!("../slides/slide{number}.xml"))))));
        }
        parts.push((format!("ppt/slides/_rels/slide{number}.xml.rels"), links(&its)));
    }
    let layouts: String = (1..=LAYOUTS.len()).map(|at| link(at, "slideLayout", &format!("../slideLayouts/slideLayout{at}.xml"))).collect();
    parts.push(("ppt/slideMasters/slideMaster1.xml".into(), include_str!("master.xml").to_string()));
    parts.push(("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), links(&(layouts + &link(9, "theme", "../theme/theme1.xml")))));
    parts.push(("ppt/notesMasters/notesMaster1.xml".into(), include_str!("notes.xml").to_string()));
    parts.push(("ppt/notesMasters/_rels/notesMaster1.xml.rels".into(), links(&link(1, "theme", "../theme/theme2.xml"))));
    parts.push(("ppt/_rels/presentation.xml.rels".into(), links(&linked)));
    let presentation = format!("{HEAD}<p:presentation {SPACES}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id=\"rId2\"/></p:notesMasterIdLst><p:sldIdLst>{listed}</p:sldIdLst><p:sldSz cx=\"9144000\" cy=\"5143500\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>");
    let kinds = format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>{kinds}</Types>");
    let core = format!("{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>", in_xml(title));
    let top = links(&(link(1, "officeDocument", "ppt/presentation.xml") + "<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>"));
    let first = [("[Content_Types].xml".to_string(), kinds), ("_rels/.rels".to_string(), top), ("docProps/core.xml".to_string(), core), ("ppt/presentation.xml".to_string(), presentation)];
    let all: Vec<(&str, &[u8])> = first.iter().chain(&parts).map(|(name, text)| (name.as_str(), text.as_bytes())).collect();
    pack(&all)
}

fn link(number: usize, kind: &str, target: &str) -> String {
    format!("<Relationship Id=\"rId{number}\" Type=\"{LINKS}/{kind}\" Target=\"{target}\"/>")
}

fn links(links: &str) -> String {
    format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{links}</Relationships>")
}

/// A slide, and the links of its part.
fn page(slide: &Slide) -> (String, String) {
    let layout = if slide.opening { 1 } else if slide.lines.is_empty() { 3 } else { 2 };
    let mut writer = Writer { links: link(1, "slideLayout", &format!("../slideLayouts/slideLayout{layout}.xml")), next: 3 };
    let mut boxes = String::new();
    if !slide.title.is_empty() {
        let (place, sizes, wide, high): (_, &[f64], _, _) = if slide.opening { ("ctrTitle", &[40.0, 36.0, 32.0, 28.0, 24.0, 20.0], 7_772_400.0, 1_645_920.0) } else { ("title", &[26.0, 24.0, 22.0, 20.0, 18.0, 16.0], 8_229_600.0, 731_520.0) };
        let size = fitting(sizes, high, |size| rows(&slide.title, size, wide) * size * 1.15);
        let run = Run { text: slide.title.clone(), ..Run::default() };
        boxes.push_str(&shape(2, "Title", &format!("type=\"{place}\""), "", &format!("<a:p>{}</a:p>", writer.run(&run, (size < sizes[0]).then_some(size), None))));
    }
    let mut under = BODY[1];
    if !slide.lines.is_empty() {
        let (place, sizes, wide, high): (_, &[f64], _, _) = if slide.opening { ("subTitle", &[20.0, 18.0, 16.0, 14.0, 12.0], 7_772_400.0, 1_005_840.0) } else { ("body", &SIZES, BODY[2], BODY[3]) };
        // A table takes what is left of the box: at least half of it.
        let high = if slide.table.is_empty() { high } else { high / 2.0 };
        let size = fitting(sizes, high, |size| height(&slide.lines, size, wide));
        let place_of = if slide.table.is_empty() { String::new() } else {
            let own = (height(&slide.lines, size, wide) + EDGES.1 + 4.0) * POINT;
            under += own;
            format!("<a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{own:.0}\"/></a:xfrm>", BODY[0], BODY[1], BODY[2])
        };
        let lines: String = slide.lines.iter().map(|line| writer.line(line, (size < sizes[0]).then_some(size), slide.opening)).collect();
        boxes.push_str(&shape(3, "Text", &format!("type=\"{place}\" idx=\"1\""), &place_of, &lines));
    }
    if !slide.table.is_empty() {
        boxes.push_str(&writer.table(&slide.table, under));
    }
    (format!("{HEAD}<p:sld {SPACES}><p:cSld><p:spTree>{TREE}{boxes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"), writer.links)
}

fn shape(id: usize, name: &str, place: &str, at: &str, lines: &str) -> String {
    format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {place}/></p:nvPr></p:nvSpPr><p:spPr>{at}</p:spPr><p:txBody><a:bodyPr><a:normAutofit/></a:bodyPr><a:lstStyle/>{lines}</p:txBody></p:sp>")
}

/// The page of what the speaker says.
fn said(notes: &str) -> String {
    let lines: String = notes.lines().map(|line| format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{}</a:t></a:r></a:p>", in_xml(line))).collect();
    let picture = "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>";
    format!("{HEAD}<p:notes {SPACES}><p:cSld><p:spTree>{TREE}{picture}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>", shape(3, "Notes", "type=\"body\" idx=\"1\"", "", &lines))
}

struct Writer {
    links: String,
    next: usize,
}

impl Writer {
    fn line(&mut self, line: &Line, size: Option<f64>, small: bool) -> String {
        let of = match line.mark {
            Mark::Plain if small => String::new(),
            Mark::Plain => "<a:pPr marL=\"0\" indent=\"0\"><a:buNone/></a:pPr>".into(),
            Mark::Point => format!("<a:pPr lvl=\"{}\"/>", line.level),
            Mark::Number => format!("<a:pPr lvl=\"{}\"><a:buFont typeface=\"+mj-lt\"/><a:buAutoNum type=\"arabicPeriod\"/></a:pPr>", line.level),
        };
        let runs: String = line.runs.iter().map(|run| self.run(run, size.map(|size| deeper(size, line.level)), None)).collect();
        format!("<a:p>{of}{runs}</a:p>")
    }

    /// `ink`: the colour of the words, for a cell of a table, which takes neither that nor the font from the layout.
    fn run(&mut self, run: &Run, size: Option<f64>, ink: Option<&str>) -> String {
        let mut looks = size.map(|size| format!(" sz=\"{:.0}\"", size * 100.0)).unwrap_or_default();
        for (on, name) in [(run.bold, " b=\"1\""), (run.italic, " i=\"1\"")] {
            looks.push_str(if on { name } else { "" });
        }
        let mut inside = ink.map(|ink| format!("<a:solidFill><a:schemeClr val=\"{ink}\"/></a:solidFill>")).unwrap_or_default();
        let font = if run.code { Some("Roboto Mono") } else { ink.map(|_| "+mn-lt") };
        inside.push_str(&font.map(|font| format!("<a:latin typeface=\"{font}\"/><a:ea typeface=\"{font}\"/><a:cs typeface=\"{font}\"/>")).unwrap_or_default());
        if let Some(address) = &run.link {
            self.links.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"{LINKS}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>", self.next, in_xml(address)));
            inside.push_str(&format!("<a:hlinkClick r:id=\"rId{}\"/>", self.next));
            self.next += 1;
        }
        format!("<a:r><a:rPr lang=\"en-US\"{looks}>{inside}</a:rPr><a:t>{}</a:t></a:r>", in_xml(&run.text))
    }

    /// A table from `top` down, as wide as the box for text.
    fn table(&mut self, table: &[Vec<Vec<Run>>], top: f64) -> String {
        let columns = table.iter().map(Vec::len).max().unwrap_or(1);
        let words = |cell: Option<&Vec<Run>>| cell.map(|runs| runs.iter().map(|run| run.text.as_str()).collect::<String>()).unwrap_or_default();
        // A column is as wide as its longest words ask for, and none takes the room of the others.
        let wants: Vec<f64> = (0..columns).map(|at| table.iter().map(|row| width(&words(row.get(at)))).fold(3.0, f64::max).min(28.0) + 2.0).collect();
        let all: f64 = wants.iter().sum();
        let widths: Vec<f64> = wants.iter().map(|want| BODY[2] * want / all).collect();
        let high = |row: &Vec<Vec<Run>>, size: f64| widths.iter().enumerate().map(|(at, wide)| rows(&words(row.get(at)), size, *wide)).fold(1.0, f64::max) * size * 1.2 + 9.0;
        let size = fitting(&[16.0, 14.0, 12.0, 11.0, 10.0, 9.0, 8.0], BODY[1] + BODY[3] - top, |size| table.iter().map(|row| high(row, size)).sum());
        let line = |side: &str, colour: &str| format!("<a:{side} w=\"9525\"><a:solidFill><a:srgbClr val=\"{colour}\"/></a:solidFill></a:{side}>");
        let mut out = String::new();
        for (at, row) in table.iter().enumerate() {
            out.push_str(&format!("<a:tr h=\"{:.0}\">", high(row, size) * POINT));
            for column in 0..columns {
                let (ink, fill, sides, ends) = if at == 0 { ("bg1", "tx2", HEADER, HEADER) } else { ("tx1", "bg1", "FFFFFF", RULE) };
                let runs: String = row.get(column).into_iter().flatten().map(|run| self.run(&Run { bold: run.bold || at == 0, ..run.clone() }, Some(size), Some(ink))).collect();
                let lines: String = [("lnL", sides), ("lnR", sides), ("lnT", ends), ("lnB", ends)].map(|(side, colour)| line(side, colour)).concat();
                out.push_str(&format!("<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p>{runs}</a:p></a:txBody><a:tcPr marL=\"91425\" marR=\"91425\" marT=\"45720\" marB=\"45720\" anchor=\"ctr\">{lines}<a:solidFill><a:schemeClr val=\"{fill}\"/></a:solidFill></a:tcPr></a:tc>"));
            }
            out.push_str("</a:tr>");
        }
        let grid: String = widths.iter().map(|wide| format!("<a:gridCol w=\"{wide:.0}\"/>")).collect();
        let all: f64 = table.iter().map(|row| high(row, size)).sum::<f64>() * POINT;
        format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"4\" name=\"Table\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x=\"{}\" y=\"{top:.0}\"/><a:ext cx=\"{}\" cy=\"{all:.0}\"/></p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr firstRow=\"1\"/><a:tblGrid>{grid}</a:tblGrid>{out}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>", BODY[0], BODY[2])
    }
}

/// The first of the sizes with which `high` comes to no more than the box, `whole` high; else the smallest.
fn fitting(sizes: &[f64], whole: f64, high: impl Fn(f64) -> f64) -> f64 {
    let room = whole / POINT - EDGES.1;
    sizes.iter().copied().find(|size| high(*size) <= room).unwrap_or(sizes[sizes.len() - 1])
}

/// How high lines are together, in points.
fn height(lines: &[Line], size: f64, wide: f64) -> f64 {
    lines.iter().map(|line| {
        let own = deeper(size, line.level);
        let left = if line.mark == Mark::Plain { 0.0 } else { 22.5 * (line.level as f64 + 1.0) * POINT };
        rows(&line.words(), own, wide - left) * own * 1.32 + if line.level == 0 { 6.0 } else { 3.0 }
    }).sum()
}

/// The size of a point that stands under others.
fn deeper(size: f64, level: usize) -> f64 {
    (size - 2.0 * level.min(2) as f64).max(size.min(10.0))
}

/// How many rows words take in a box `wide` across.
fn rows(words: &str, size: f64, wide: f64) -> f64 {
    (width(words) * size / (wide / POINT - EDGES.0)).ceil().max(1.0)
}

/// About how wide words are for each point of their size. A letter of East Asia, or a picture, is as wide as it is high.
fn width(words: &str) -> f64 {
    words.chars().map(|c| match c {
        ' ' | '.' | ',' | ':' | ';' | '\'' | 'i' | 'l' | 'j' | '|' | '!' => 0.29,
        'A'..='Z' | 'm' | 'w' | '%' | '&' | '@' => 0.72,
        c if (c as u32) >= 0x1100 => 1.0,
        _ => 0.58,
    }).sum()
}
