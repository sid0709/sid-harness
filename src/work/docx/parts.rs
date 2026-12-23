//! The files a Word document is made of, beside its words.

use super::{
    fonts,
    lists::{Lists, Mark, Sign, Sort},
    model::{Block, Item},
    pictures::Picture,
    styles::twips,
};
use crate::{browse::markdown::escape, work::zip::pack};

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
/// The names of the formats a document is written in.
pub(super) const NAMES: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
    xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
    xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"";
const KINDS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WORD: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";
/// How far the marks of a list stand from each other, a list within another.
const STEP: f32 = 18.;

/// What a document is packed from.
pub(super) struct Parts<'a> {
    pub(super) title: &'a str,
    /// The language of its words, as the page says it.
    pub(super) language: &'a str,
    /// All the fonts it is set in, as the page lists them.
    pub(super) faces: Vec<&'a str>,
    pub(super) styles: String,
    pub(super) numbering: String,
    pub(super) body: String,
    /// What stands at the top and at the bottom of every page.
    pub(super) header: Option<String>,
    pub(super) footer: Option<String>,
    pub(super) links: &'a [String],
    pub(super) pictures: &'a [Picture],
}

pub(super) fn packed(parts: &Parts) -> Vec<u8> {
    let running = [("header", &parts.header), ("footer", &parts.footer)];
    let running: Vec<(&str, &String)> = running.iter().filter_map(|(name, words)| words.as_ref().map(|words| (*name, words))).collect();

    let mut kinds = format!(
        "{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
         <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
         <Override PartName=\"/word/document.xml\" ContentType=\"{WORD}.document.main+xml\"/>"
    );
    let mut ties = String::new();
    for name in ["styles", "numbering", "settings", "fontTable"].into_iter().chain(running.iter().map(|(name, _)| *name)) {
        kinds.push_str(&format!("<Override PartName=\"/word/{name}.xml\" ContentType=\"{WORD}.{name}+xml\"/>"));
        ties.push_str(&format!("<Relationship Id=\"{name}\" Type=\"{KINDS}/{name}\" Target=\"{name}.xml\"/>"));
    }
    kinds.push_str("</Types>");
    for (at, link) in parts.links.iter().enumerate() {
        ties.push_str(&format!("<Relationship Id=\"link{}\" Type=\"{KINDS}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>", at + 1, escape(link)));
    }
    let pictures: Vec<String> = parts.pictures.iter().enumerate().map(|(at, picture)| format!("media/picture{}.{}", at + 1, picture.end)).collect();
    for (at, name) in pictures.iter().enumerate() {
        ties.push_str(&format!("<Relationship Id=\"picture{}\" Type=\"{KINDS}/image\" Target=\"{name}\"/>", at + 1));
    }
    let tied = |ties: &str| format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{ties}</Relationships>");
    let root = tied(&format!(
        "<Relationship Id=\"document\" Type=\"{KINDS}/officeDocument\" Target=\"word/document.xml\"/>\
         <Relationship Id=\"core\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>"
    ));
    let core = format!(
        "{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>",
        escape(parts.title)
    );
    let document = format!("{HEAD}<w:document {NAMES}><w:body>{}</w:body></w:document>", parts.body);
    let numbering = format!("{HEAD}<w:numbering {NAMES}>{}</w:numbering>", parts.numbering);
    let (styles, settings, fonts, ties) = (styles(parts), settings(), fonts(&parts.faces), tied(&ties));
    let running: Vec<(String, String)> = running
        .into_iter()
        .map(|(name, words)| {
            let tag = if name == "header" { "hdr" } else { "ftr" };
            (format!("word/{name}.xml"), format!("{HEAD}<w:{tag} {NAMES}>{words}</w:{tag}>"))
        })
        .collect();

    let mut files: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", kinds.as_bytes()),
        ("_rels/.rels", root.as_bytes()),
        ("docProps/core.xml", core.as_bytes()),
        ("word/document.xml", document.as_bytes()),
        ("word/_rels/document.xml.rels", ties.as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
        ("word/numbering.xml", numbering.as_bytes()),
        ("word/settings.xml", settings.as_bytes()),
        ("word/fontTable.xml", fonts.as_bytes()),
    ];
    files.extend(running.iter().map(|(name, words)| (name.as_str(), words.as_bytes())));
    let kept: Vec<String> = pictures.iter().map(|name| format!("word/{name}")).collect();
    files.extend(kept.iter().zip(parts.pictures).map(|(name, picture)| (name.as_str(), picture.bytes.as_slice())));
    pack(&files)
}

/// The language as Word names it: with a country, and that of East Asia by itself.
fn languages(said: &str) -> String {
    let own = said.trim();
    let named = match own.to_ascii_lowercase().as_str() {
        "" | "en" => "en-US",
        "ko" => "ko-KR",
        "ja" => "ja-JP",
        "zh" => "zh-CN",
        _ => own,
    };
    let is_eastern = ["ko", "ja", "zh"].iter().any(|start| named.to_ascii_lowercase().starts_with(start));
    if is_eastern { format!("<w:lang w:val=\"en-US\" w:eastAsia=\"{}\"/>", escape(named)) } else { format!("<w:lang w:val=\"{}\"/>", escape(named)) }
}

fn styles(parts: &Parts) -> String {
    let none: String = ["top", "left", "bottom", "right"].iter().map(|side| format!("<w:{side} w:w=\"0\" w:type=\"dxa\"/>")).collect();
    format!(
        "{HEAD}<w:styles {NAMES}><w:docDefaults><w:rPrDefault><w:rPr>{}</w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>{}\
         <w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:uiPriority w:val=\"99\"/><w:semiHidden/><w:unhideWhenUsed/>\
         <w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/><w:tblCellMar>{none}</w:tblCellMar></w:tblPr></w:style></w:styles>",
        languages(parts.language),
        parts.styles
    )
}

fn settings() -> String {
    let compat = "http://schemas.microsoft.com/office/word";
    format!(
        "{HEAD}<w:settings {NAMES}><w:zoom w:percent=\"100\"/><w:defaultTabStop w:val=\"720\"/><w:characterSpacingControl w:val=\"doNotCompress\"/>\
         <w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"{compat}\" w:val=\"15\"/></w:compat></w:settings>"
    )
}

/// The fonts of the document, each with the one to be taken where it is not there.
fn fonts(faces: &[&str]) -> String {
    let mut known: Vec<String> = Vec::new();
    let mut out = String::new();
    for faces in faces {
        let (name, other) = fonts::chosen(faces);
        if known.contains(&name) {
            continue;
        }
        let other = other.map(|other| format!("<w:altName w:val=\"{}\"/>", escape(&other))).unwrap_or_default();
        let like = match faces.rsplit(',').next().unwrap_or("").trim() {
            "serif" => "<w:family w:val=\"roman\"/>",
            "sans-serif" => "<w:family w:val=\"swiss\"/>",
            "monospace" => "<w:family w:val=\"modern\"/>",
            _ => "",
        };
        out.push_str(&format!("<w:font w:name=\"{}\">{other}{like}</w:font>", escape(&name)));
        known.push(name);
    }
    format!("{HEAD}<w:fonts {NAMES}>{out}</w:fonts>")
}

/// The lists of a document as Word counts them. A list has nine levels, also those nobody has written yet: an item that is
/// moved in finds the mark that goes there.
pub(super) fn numbering(lists: &Lists, blocks: &[Block]) -> String {
    let mut places: Vec<Option<(f32, f32)>> = vec![None; lists.sorts.len()];
    of_items(blocks, &mut |item, left| {
        let at = &mut places[lists.lists[item.list]];
        at.get_or_insert((left, item.hang));
    });
    let mut out = String::new();
    for (at, (Sort { sign: Sign { mark, within, letters }, depth, start }, place)) in lists.sorts.iter().zip(&places).enumerate() {
        let after = if *within { "<w:suff w:val=\"space\"/>" } else { "" };
        let look = if letters.is_empty() { String::new() } else { format!("<w:rPr>{letters}</w:rPr>") };
        let (left, hang) = place.unwrap_or((STEP * f32::from(*depth + 1), STEP));
        let levels: String = (0..9u8).map(|level| {
            let steps = f32::from(level) - f32::from(*depth);
            let own = if level == *depth { mark.clone() } else { usual(mark, level) };
            let first = if level == *depth { *start } else { 1 };
            let (kind, words) = match &own {
                Mark::Words(words) => ("bullet", escape(words)),
                Mark::Count { kind, before, after } => (*kind, format!("{}%{}{}", escape(before), level + 1, escape(after))),
            };
            format!(
                "<w:lvl w:ilvl=\"{level}\"><w:start w:val=\"{first}\"/><w:numFmt w:val=\"{kind}\"/>{after}<w:lvlText w:val=\"{words}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"{}\"/></w:pPr>{look}</w:lvl>",
                twips((left + STEP * steps).max(hang)),
                twips(hang)
            )
        }).collect();
        out.push_str(&format!("<w:abstractNum w:abstractNumId=\"{at}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{levels}</w:abstractNum>"));
    }
    for (at, of) in lists.lists.iter().enumerate() {
        let Sort { sign: Sign { mark, .. }, depth, start } = &lists.sorts[*of];
        // Each list counts by itself, from the number it says.
        let begins = if mark.counts() { format!("<w:lvlOverride w:ilvl=\"{depth}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride>") } else { String::new() };
        out.push_str(&format!("<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{of}\"/>{begins}</w:num>", at + 1));
    }
    out
}

/// The mark a list has at a level that the page says nothing of, by the one it has at another.
fn usual(mark: &Mark, level: u8) -> Mark {
    let at = usize::from(level) % 3;
    match mark {
        Mark::Words(_) => Mark::Words(["•", "◦", "▪"][at].into()),
        Mark::Count { .. } => Mark::Count { kind: ["decimal", "lowerLetter", "lowerRoman"][at], before: String::new(), after: ".".into() },
    }
}

fn of_items(blocks: &[Block], work: &mut impl FnMut(Item, f32)) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => {
                if let Some(item) = paragraph.item {
                    work(item, paragraph.setting.left);
                }
            }
            Block::Table(table) => table.rows.iter().flat_map(|row| &row.cells).for_each(|cell| of_items(&cell.blocks, work)),
        }
    }
}
