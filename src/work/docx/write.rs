//! The paragraphs and tables of a document as Word writes them.

use std::collections::HashMap;

use super::{
    model::{Bit, Block, Cell, Down, Kind, Link, Paragraph, Table},
    pictures::Picture,
    styles::{Styles, aligned, letters, line, spacing, twips},
};
use crate::{
    browse::markdown::escape,
    work::page::look::{Align, BOTTOM, LEFT, Letters, RIGHT, TOP},
};

/// The unit of a picture's size, to a point.
const EMU: f32 = 12_700.;

pub(super) struct Page<'a> {
    pub(super) styles: &'a Styles,
    pub(super) pictures: &'a [Picture],
    /// The places that links lead to, by their names in the page, as Word names them.
    pub(super) places: &'a HashMap<String, String>,
    /// Where links lead out of the document, each once.
    pub(super) links: Vec<String>,
    /// How many places and pictures have been written: each has a number of its own.
    marks: usize,
    drawn: usize,
}

impl<'a> Page<'a> {
    pub(super) fn new(styles: &'a Styles, pictures: &'a [Picture], places: &'a HashMap<String, String>) -> Self {
        Self { styles, pictures, places, links: Vec::new(), marks: 0, drawn: 0 }
    }

    pub(super) fn blocks(&mut self, blocks: &[Block], out: &mut String) {
        for block in blocks {
            match block {
                Block::Paragraph(paragraph) => self.paragraph(paragraph, out),
                Block::Table(table) => self.table(table, out),
            }
        }
    }

    pub(super) fn paragraph(&mut self, paragraph: &Paragraph, out: &mut String) {
        out.push_str("<w:p>");
        self.setting(paragraph, out);
        let marks: Vec<usize> = paragraph.names.iter().filter_map(|name| self.places.get(name)).map(|name| {
            self.marks += 1;
            out.push_str(&format!("<w:bookmarkStart w:id=\"{}\" w:name=\"{name}\"/>", self.marks));
            self.marks
        }).collect();
        // A line that is kept free holds nothing.
        let is_free = matches!(paragraph.bits.as_slice(), [Bit::Words { said, link: None, .. }] if said == "\u{A0}");
        let bits = if is_free { &[][..] } else { &paragraph.bits };
        let base = self.styles.style(paragraph.kind).letters.clone();
        let mut last = paragraph.letters.clone();
        let mut open: Option<&Link> = None;
        for bit in bits {
            let link = match bit {
                Bit::Words { link, .. } | Bit::Picture { link, .. } => link.as_ref(),
                // A line of a link goes on after a break or a tab in it.
                Bit::Break | Bit::Tab => open,
                Bit::Number { .. } => None,
            };
            if link != open {
                out.push_str(if open.is_some() { "</w:hyperlink>" } else { "" });
                out.push_str(&link.map(|link| self.link(link)).unwrap_or_default());
                open = link;
            }
            self.bit(bit, &mut last, &base, out);
        }
        out.push_str(if open.is_some() { "</w:hyperlink>" } else { "" });
        marks.iter().for_each(|mark| out.push_str(&format!("<w:bookmarkEnd w:id=\"{mark}\"/>")));
        out.push_str("</w:p>");
    }

    fn link(&mut self, link: &Link) -> String {
        match link {
            Link::In(name) => format!("<w:hyperlink w:anchor=\"{}\" w:history=\"1\">", self.places.get(name).map_or("", String::as_str)),
            Link::Out(to) => {
                let at = self.links.iter().position(|known| known == to).unwrap_or_else(|| {
                    self.links.push(to.clone());
                    self.links.len() - 1
                });
                format!("<w:hyperlink r:id=\"link{}\" w:history=\"1\">", at + 1)
            }
        }
    }

    fn bit(&mut self, bit: &Bit, last: &mut Letters, base: &Letters, out: &mut String) {
        let look = match bit {
            Bit::Words { letters, .. } | Bit::Number { letters, .. } => {
                *last = letters.clone();
                letters
            }
            // The line is as high as the letters around.
            _ => &Letters { under: false, strike: false, ground: None, frame: None, ..last.clone() },
        };
        let look = match letters(look, Some(base)) {
            said if said.is_empty() => said,
            said => format!("<w:rPr>{said}</w:rPr>"),
        };
        match bit {
            Bit::Words { said, .. } => {
                let look = if said.chars().any(is_from_right) { look.strip_suffix("</w:rPr>").map_or("<w:rPr><w:rtl/></w:rPr>".into(), |look| format!("{look}<w:rtl/></w:rPr>")) } else { look };
                out.push_str(&format!("<w:r>{look}<w:t xml:space=\"preserve\">{}</w:t></w:r>", escape(said)));
            }
            Bit::Break => out.push_str(&format!("<w:r>{look}<w:br/></w:r>")),
            Bit::Tab => out.push_str(&format!("<w:r>{look}<w:tab/></w:r>")),
            Bit::Number { all, .. } => {
                let of = if *all { "NUMPAGES" } else { "PAGE" };
                out.push_str(&format!("<w:fldSimple w:instr=\" {of} \"><w:r>{look}<w:t>1</w:t></w:r></w:fldSimple>"));
            }
            Bit::Picture { at, width, height, side, .. } => out.push_str(&format!("<w:r>{}</w:r>", self.picture(*at, *width, *height, *side))),
        }
    }

    fn picture(&mut self, at: usize, width: f32, height: f32, side: Option<Align>) -> String {
        self.drawn += 1;
        let (number, shown) = (self.drawn, escape(&self.pictures[at].shown));
        let (wide, high) = ((width * EMU).round() as i64, (height * EMU).round() as i64);
        let name = format!("Picture {number}");
        let (begins, wraps, ends) = match side {
            None => ("<wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">".to_owned(), "", "</wp:inline>"),
            // At a side of the column, with the words around it.
            Some(side) => (
                format!(
                    "<wp:anchor distT=\"0\" distB=\"76200\" distL=\"114300\" distR=\"114300\" simplePos=\"0\" relativeHeight=\"{number}\" behindDoc=\"0\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"0\">\
                     <wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"column\"><wp:align>{}</wp:align></wp:positionH><wp:positionV relativeFrom=\"paragraph\"><wp:posOffset>0</wp:posOffset></wp:positionV>",
                    aligned(side, false)
                ),
                "<wp:wrapSquare wrapText=\"bothSides\"/>",
                "</wp:anchor>",
            ),
        };
        format!(
            "<w:drawing>{begins}<wp:extent cx=\"{wide}\" cy=\"{high}\"/>{wraps}<wp:docPr id=\"{number}\" name=\"{name}\" descr=\"{shown}\"/>\
             <wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></wp:cNvGraphicFramePr>\
             <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic>\
             <pic:nvPicPr><pic:cNvPr id=\"{number}\" name=\"{name}\" descr=\"{shown}\"/><pic:cNvPicPr/></pic:nvPicPr>\
             <pic:blipFill><a:blip r:embed=\"picture{}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
             <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{wide}\" cy=\"{high}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
             </pic:pic></a:graphicData></a:graphic>{ends}</w:drawing>",
            at + 1
        )
    }

    /// How a paragraph is set, where its style does not say it.
    fn setting(&self, paragraph: &Paragraph, out: &mut String) {
        let (setting, style) = (&paragraph.setting, self.styles.style(paragraph.kind));
        let mut said = String::new();
        match paragraph.kind {
            Kind::Text => {}
            Kind::Heading(level) => said.push_str(&format!("<w:pStyle w:val=\"Heading{level}\"/>")),
            Kind::Caption => said.push_str("<w:pStyle w:val=\"Caption\"/>"),
        }
        let is_heading = matches!(paragraph.kind, Kind::Heading(_));
        for (name, on) in [("keepNext", setting.with_next && !is_heading), ("keepLines", setting.whole && !is_heading), ("pageBreakBefore", setting.new_page)] {
            said.push_str(&if on { format!("<w:{name}/>") } else { String::new() });
        }
        if let Some(item) = paragraph.item {
            said.push_str(&format!("<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr>", item.depth, item.list + 1));
        }
        if setting.lines.iter().any(Option::is_some) {
            let sides = [("top", TOP), ("left", LEFT), ("bottom", BOTTOM), ("right", RIGHT)];
            let lines: String = sides.iter().filter_map(|(name, side)| setting.lines[*side].map(|(one, space)| line(name, &one, space))).collect();
            said.push_str(&format!("<w:pBdr>{lines}</w:pBdr>"));
        }
        if let Some(ground) = setting.ground {
            said.push_str(&format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", ground.hex()));
        }
        if !setting.stops.is_empty() {
            let mut stops: Vec<(i32, &str)> = setting.stops.iter().map(|(align, at)| (twips(*at), aligned(*align, false))).collect();
            stops.sort();
            let stops: String = stops.iter().map(|(at, align)| format!("<w:tab w:val=\"{align}\" w:pos=\"{at}\"/>")).collect();
            said.push_str(&format!("<w:tabs>{stops}</w:tabs>"));
        }
        if setting.from_right {
            said.push_str("<w:bidi/>");
        }
        let own = spacing(setting.before, setting.after, setting.line);
        if own != spacing(style.before, style.after, style.line) {
            said.push_str(&own);
        }
        let (start, end) = if setting.from_right { (setting.right, setting.left) } else { (setting.left, setting.right) };
        let hang = paragraph.item.map_or(-setting.first, |item| item.hang);
        let indents = [("left", start), ("right", end), ("hanging", hang), ("firstLine", -hang)];
        let indents: String = indents.iter().filter(|(_, long)| twips(*long) > 0).map(|(name, long)| format!(" w:{name}=\"{}\"", twips(*long))).collect();
        if !indents.is_empty() || paragraph.item.is_some() {
            said.push_str(&format!("<w:ind{}/>", if indents.is_empty() { " w:left=\"0\" w:firstLine=\"0\"" } else { &indents }));
        }
        if setting.align != style.align || setting.from_right {
            said.push_str(&format!("<w:jc w:val=\"{}\"/>", aligned(setting.align, setting.from_right)));
        }
        // The mark at the end has letters too: they are those of an empty line, and of an item's number.
        let mark = if paragraph.is_thin() { "<w:sz w:val=\"2\"/><w:szCs w:val=\"2\"/>".into() } else { letters(&paragraph.letters, Some(&style.letters)) };
        if !mark.is_empty() {
            said.push_str(&format!("<w:rPr>{mark}</w:rPr>"));
        }
        if !said.is_empty() {
            out.push_str(&format!("<w:pPr>{said}</w:pPr>"));
        }
    }

    fn table(&mut self, table: &Table, out: &mut String) {
        let whole: f32 = table.widths.iter().sum();
        let align = if table.align == Align::Left { String::new() } else { format!("<w:jc w:val=\"{}\"/>", aligned(table.align, false)) };
        let indent = if table.align == Align::Left { format!("<w:tblInd w:w=\"{}\" w:type=\"dxa\"/>", twips(table.left)) } else { String::new() };
        let from_right = if table.from_right { "<w:bidiVisual/>" } else { "" };
        out.push_str(&format!("<w:tbl><w:tblPr>{from_right}<w:tblW w:w=\"{}\" w:type=\"dxa\"/>{align}{indent}<w:tblLayout w:type=\"fixed\"/><w:tblLook w:val=\"0000\"/></w:tblPr><w:tblGrid>", twips(whole)));
        table.widths.iter().for_each(|width| out.push_str(&format!("<w:gridCol w:w=\"{}\"/>", twips(*width))));
        out.push_str("</w:tblGrid>");
        for row in &table.rows {
            let mut said = String::new();
            said.push_str(if row.whole { "<w:cantSplit/>" } else { "" });
            if row.high > 0. {
                said.push_str(&format!("<w:trHeight w:val=\"{}\" w:hRule=\"atLeast\"/>", twips(row.high)));
            }
            said.push_str(if row.head { "<w:tblHeader/>" } else { "" });
            out.push_str("<w:tr>");
            if !said.is_empty() {
                out.push_str(&format!("<w:trPr>{said}</w:trPr>"));
            }
            let mut column = 0;
            for cell in &row.cells {
                let width = table.widths[column..column + cell.over].iter().sum();
                column += cell.over;
                self.cell(cell, width, out);
            }
            out.push_str("</w:tr>");
        }
        out.push_str("</w:tbl>");
    }

    fn cell(&mut self, cell: &Cell, width: f32, out: &mut String) {
        out.push_str(&format!("<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>", twips(width)));
        if cell.over > 1 {
            out.push_str(&format!("<w:gridSpan w:val=\"{}\"/>", cell.over));
        }
        out.push_str(match cell.down {
            Down::Alone => "",
            Down::Begins => "<w:vMerge w:val=\"restart\"/>",
            Down::GoesOn => "<w:vMerge/>",
        });
        let sides = [("top", TOP), ("left", LEFT), ("bottom", BOTTOM), ("right", RIGHT)];
        if cell.lines.iter().any(Option::is_some) {
            let lines: String = sides.iter().filter_map(|(name, side)| cell.lines[*side].map(|one| line(name, &one, 0.))).collect();
            out.push_str(&format!("<w:tcBorders>{lines}</w:tcBorders>"));
        }
        if let Some(ground) = cell.ground {
            out.push_str(&format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", ground.hex()));
        }
        let room: String = sides.iter().map(|(name, side)| format!("<w:{name} w:w=\"{}\" w:type=\"dxa\"/>", twips(cell.padding[*side].max(0.)))).collect();
        let stands = match cell.stands {
            Align::Centre => "center",
            Align::Right => "bottom",
            _ => "top",
        };
        out.push_str(&format!("<w:tcMar>{room}</w:tcMar><w:vAlign w:val=\"{stands}\"/></w:tcPr>"));
        self.blocks(&cell.blocks, out);
        // A cell ends with a paragraph, whatever is in it.
        match cell.blocks.last() {
            None => out.push_str("<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\"/></w:pPr></w:p>"),
            Some(Block::Table(_)) => out.push_str(END),
            Some(Block::Paragraph(_)) => {}
        }
        out.push_str("</w:tc>");
    }
}

/// The paragraph Word wants after a table at the end, as low as one can be.
pub(super) const END: &str = "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"20\" w:lineRule=\"exact\"/><w:rPr><w:sz w:val=\"2\"/><w:szCs w:val=\"2\"/></w:rPr></w:pPr></w:p>";

/// Whether a letter is of a script that is read from the right.
fn is_from_right(sign: char) -> bool {
    matches!(sign, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFE}')
}
