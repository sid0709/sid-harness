//! Markdown as Docs' editor takes it in a paste: the HTML of its blocks, in the looks of the document they go into. The document's
//! export says what those are (its headings, its text, how far its paragraphs stand apart); without them Docs gives a block the
//! looks a browser would, and what is added stands out from the rest.

use std::collections::HashMap;

use crate::browse::markdown::written;
use crate::skillset::text::decode_entities;

/// Blocks to put into a document.
pub(super) struct Blocks {
    /// The blocks as HTML; empty when they are plain paragraphs, which take the looks of the place they come to.
    pub(super) html: String,
    /// The paragraphs, one a line.
    pub(super) plain: String,
    /// All the words, in their order, as they stand in the document afterwards.
    pub(super) words: String,
    /// The first block is a list: it may go on with one that is there.
    pub(super) list: bool,
}

/// Whether the blocks need the document's looks.
pub(super) fn formatted(markdown: &str) -> bool {
    written(markdown).html.replace("<p>", "").replace("</p>", "").contains('<')
}

pub(super) fn blocks(markdown: &str, export: &str) -> Blocks {
    let written = written(markdown);
    let html = if formatted(markdown) { dressed(&written.html, &Looks::of(export)) } else { String::new() };
    Blocks { html, plain: written.pieces.join("\n"), words: words(&written.html), list: written.html.starts_with("<ul>") || written.html.starts_with("<ol>") }
}

/// The words of the blocks: a new block stands apart from the one before, marks within a line do not.
fn words(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let end = rest[at..].find('>').map_or(rest.len(), |end| at + end + 1);
        let name = rest[at..end].trim_matches(['<', '>', '/']).split(' ').next().unwrap_or_default();
        if !matches!(name, "strong" | "em" | "code" | "a") {
            out.push(' ');
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    decode_entities(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

const MONO: &str = "font-family:'Roboto Mono'";
const CELL: &str = "border:1pt solid #000000;padding:5pt;vertical-align:top";

/// The HTML with the looks written into its tags.
fn dressed(html: &str, looks: &Looks) -> String {
    let mut out = String::with_capacity(html.len() * 3);
    let (mut quoted, mut code) = (false, false);
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        let words = &rest[..at];
        out.push_str(&if code { words.replace('\n', "<br>") } else { words.to_string() });
        let end = rest[at..].find('>').map_or(rest.len(), |end| at + end + 1);
        let tag = &rest[at..end];
        rest = &rest[end..];
        let (text, font) = (&looks.paragraph, &looks.font);
        match tag {
            "<p>" if quoted => out.push_str(&format!("<p style=\"{text};margin-left:30pt;margin-right:30pt\"><span style=\"{font}\">")),
            "<p>" => out.push_str(&format!("<p style=\"{text}\"><span style=\"{font}\">")),
            "</p>" => out.push_str("</span></p>"),
            "<blockquote>" | "</blockquote>" => quoted = tag == "<blockquote>",
            "<pre>" => {
                code = true;
                out.push_str(&format!("<p style=\"{text}\"><span style=\"{font};{MONO}\">"));
            }
            "</pre>" => {
                code = false;
                out.push_str("</span></p>");
            }
            "<code>" | "</code>" if code => {}
            "<code>" => out.push_str(&format!("<span style=\"{MONO}\">")),
            "</code>" => out.push_str("</span>"),
            "<ul>" | "<ol>" => out.push_str(&format!("{} style=\"margin-top:0pt;margin-bottom:0pt\">", tag.trim_end_matches('>'))),
            "<li>" => out.push_str(&format!("<li style=\"{font}\">")),
            "<table>" => out.push_str("<table style=\"border-collapse:collapse\">"),
            "<th>" => out.push_str(&format!("<td style=\"{CELL}\"><p style=\"{text}\"><span style=\"{font};font-weight:700\">")),
            "<td>" => out.push_str(&format!("<td style=\"{CELL}\"><p style=\"{text}\"><span style=\"{font}\">")),
            "</th>" | "</td>" => out.push_str("</span></p></td>"),
            _ => match (tag.strip_prefix("<h"), tag.strip_prefix("</h")) {
                (Some(level), _) if level != "r>" => {
                    let (block, font) = &looks.headings[level.trim_end_matches('>').parse::<usize>().unwrap_or(1).clamp(1, 6) - 1];
                    out.push_str(&format!("<h{} style=\"{block}\"><span style=\"{font}\">", level.trim_end_matches('>')));
                }
                (_, Some(_)) => out.push_str(&format!("</span>{tag}")),
                _ => out.push_str(tag),
            },
        }
    }
    out.push_str(rest);
    out
}

/// The headings of a new document, for one whose own looks are not known.
const HEADINGS: [&str; 6] = [
    "padding-top:20pt;padding-bottom:6pt;line-height:1.15;font-size:20pt;color:#000000",
    "padding-top:18pt;padding-bottom:6pt;line-height:1.15;font-size:16pt;color:#000000",
    "padding-top:16pt;padding-bottom:4pt;line-height:1.15;font-size:14pt;color:#434343",
    "padding-top:14pt;padding-bottom:4pt;line-height:1.15;font-size:12pt;color:#666666",
    "padding-top:12pt;padding-bottom:4pt;line-height:1.15;font-size:11pt;color:#666666",
    "padding-top:12pt;padding-bottom:4pt;line-height:1.15;font-size:11pt;color:#666666;font-style:italic",
];

/// How a document looks: each heading's block and letters, its paragraphs, and the letters of its text.
struct Looks {
    headings: [(String, String); 6],
    paragraph: String,
    font: String,
}

impl Looks {
    /// From the document's export as HTML: a rule for each kind of heading, and for the text the looks most of its words have.
    fn of(export: &str) -> Self {
        let css = export.split_once("<style").and_then(|(_, rest)| rest.split_once("</style>")).map_or("", |(css, _)| css);
        let rules: HashMap<&str, &str> = css.split('}').filter_map(|rule| rule.rsplit_once('{')).map(|(name, looks)| (name.rsplit(['>', ';']).next().unwrap_or(name).trim(), looks)).collect();
        let of = |classes: &str| classes.split(' ').filter_map(|class| rules.get(format!(".{class}").as_str())).copied().collect::<Vec<_>>().join(";");
        let body = export.split_once("<body").map_or("", |(_, body)| body);
        let (paragraph, letters) = (of(most(body, "<p class=\"")), of(most(body, "<span class=\"")));
        let text = rules.get("p").copied().unwrap_or_default();
        Looks {
            headings: std::array::from_fn(|at| {
                let looks = rules.get(format!("h{}", at + 1).as_str()).copied().unwrap_or(HEADINGS[at]);
                (block(looks), font(looks))
            }),
            paragraph: block(&paragraph),
            font: font(if letters.is_empty() { text } else { &letters }),
        }
    }
}

/// The classes that `tag` has over the most words of the document.
fn most<'e>(body: &'e str, tag: &str) -> &'e str {
    let mut words: HashMap<&str, usize> = HashMap::new();
    for part in body.split(tag).skip(1) {
        if let Some((classes, rest)) = part.split_once("\">") {
            let end = if tag.starts_with("<span") { rest.find('<') } else { rest.find("</p>") };
            *words.entry(classes).or_default() += end.unwrap_or(0);
        }
    }
    words.into_iter().max_by_key(|(classes, words)| (*words, std::cmp::Reverse(*classes))).map_or("", |(classes, _)| classes)
}

fn value<'l>(looks: &'l str, name: &str) -> Option<&'l str> {
    looks.split(';').filter_map(|look| look.split_once(':')).find(|(key, _)| key.trim() == name).map(|(_, value)| value.trim())
}

/// Where a block stands: Docs' export says the room above and below a paragraph as its padding.
fn block(looks: &str) -> String {
    let room = |name: &str| value(looks, name).unwrap_or("0pt");
    let line = value(looks, "line-height").map(|line| format!(";line-height:{line}")).unwrap_or_default();
    format!("margin-top:{};margin-bottom:{}{line}", room("padding-top"), room("padding-bottom"))
}

fn font(looks: &str) -> String {
    let mut out = format!("font-weight:{}", value(looks, "font-weight").unwrap_or("400"));
    for name in ["font-size", "font-family", "color", "font-style"] {
        if let Some(value) = value(looks, name) {
            out.push_str(&format!(";{name}:{}", value.replace('"', "'")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPORT: &str = r##"<html><head><style type="text/css">.lst-a>li:before{content:"x"}ol{margin:0;padding:0}.c1{padding-top:0pt;padding-bottom:8pt;line-height:1.5}.c2{color:#222222;font-weight:400;font-size:12pt;font-family:"Georgia"}.c3{font-weight:700}h1{padding-top:20pt;color:#000000;font-size:20pt;padding-bottom:6pt;font-family:"Arial";line-height:1.15}h2{padding-top:18pt;font-size:16pt;font-weight:700}p{margin:0;font-size:11pt;font-family:"Arial"}</style></head><body class="c9"><h1 class="c7"><span class="c4">Plan</span></h1><p class="c1"><span class="c2">Most of the words of the document.</span><span class="c3">Bold</span></p><p class="c8"><span class="c2">x</span></p></body></html>"##;

    #[test]
    fn plain_paragraphs_take_the_looks_of_their_place_and_blocks_those_of_the_document() {
        let plain = blocks("First line.\nSecond & last.", EXPORT);
        assert_eq!((plain.html.as_str(), plain.plain.as_str(), plain.words.as_str(), plain.list), ("", "First line.\nSecond & last.", "First line. Second & last.", false));
        let some = blocks("## Next\nA **bold** word.\n> quoted", EXPORT);
        assert_eq!(
            some.html,
            "<h2 style=\"margin-top:18pt;margin-bottom:0pt\"><span style=\"font-weight:700;font-size:16pt\">Next</span></h2>\
             <p style=\"margin-top:0pt;margin-bottom:8pt;line-height:1.5\"><span style=\"font-weight:400;font-size:12pt;font-family:'Georgia';color:#222222\">A <strong>bold</strong> word.</span></p>\
             <p style=\"margin-top:0pt;margin-bottom:8pt;line-height:1.5;margin-left:30pt;margin-right:30pt\"><span style=\"font-weight:400;font-size:12pt;font-family:'Georgia';color:#222222\">quoted</span></p>"
        );
        assert_eq!(some.words, "Next A bold word. quoted");
    }

    #[test]
    fn a_list_a_table_and_code_are_written_as_docs_reads_them() {
        let list = blocks("- one `x`\n- two", EXPORT);
        assert!(list.list && list.html.starts_with("<ul style=\"margin-top:0pt;margin-bottom:0pt\"><li style=\"font-weight:400;font-size:12pt"), "{}", list.html);
        assert!(list.html.contains("<span style=\"font-family:'Roboto Mono'\">x</span></li><li"), "{}", list.html);
        let table = blocks("| A | B |\n|---|---|\n| 1 < 2 | |", EXPORT);
        assert_eq!(table.words, "A B 1 < 2");
        assert!(table.html.ends_with("</table>") && table.html.contains("font-weight:700\">A</span></p></td>") && !table.html.contains("<th"), "{}", table.html);
        let code = blocks("```\nlet a = 1;\nlet b = 2;\n```\n***", EXPORT);
        assert!(code.html.contains("let a = 1;<br>let b = 2;</span></p>") && code.html.ends_with("<hr>") && !code.html.contains("<pre>"), "{}", code.html);
    }

    #[test]
    fn a_document_whose_looks_are_not_known_gets_those_of_a_new_one() {
        let some = blocks("# Title\n\nText *here*", "");
        assert_eq!(some.html, "<h1 style=\"margin-top:20pt;margin-bottom:6pt;line-height:1.15\"><span style=\"font-weight:400;font-size:20pt;color:#000000\">Title</span></h1><p style=\"margin-top:0pt;margin-bottom:0pt\"><span style=\"font-weight:400\">Text <em>here</em></span></p>");
    }
}
