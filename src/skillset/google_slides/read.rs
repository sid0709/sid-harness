//! A presentation as it is read: from the view Slides gives of it as a page of text (`/htmlpresent`), with the person's login and
//! nothing opened. It has every slide by its number, with its boxes, its lists and its tables, and what the speaker says.

use serde_json::{Value, json};

use super::super::Ctx;
use super::super::google_docs::{Doc, address, refused};
use super::KIND;
use crate::work::{Piece, attribute, pieces_of_html};

/// A slide as it is read.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Page {
    /// What Slides calls it by, whatever number it has.
    pub(super) id: String,
    pub(super) title: String,
    /// Its other words, a paragraph or the row of a table a line, points with their marks.
    pub(super) lines: Vec<String>,
    pub(super) notes: Vec<String>,
}

impl Page {
    pub(super) fn told(&self, number: usize) -> Value {
        let mut told = json!({"slide": number, "title": self.title});
        for (key, lines) in [("text", &self.lines), ("notes", &self.notes)] {
            if !lines.is_empty() {
                told[key] = json!(lines.join("\n"));
            }
        }
        told
    }

    /// Whether the slide shows `words`, however its lines break.
    pub(super) fn shows(&self, words: &str) -> bool {
        let all = [std::slice::from_ref(&self.title), &self.lines, &self.notes].concat().join(" ");
        squeeze(&all).contains(&squeeze(words))
    }
}

pub(super) fn squeeze(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What stands together on a slide: a box of text or a table.
#[derive(Default)]
struct Block {
    lines: Vec<String>,
    /// Whether it is lines of text alone, and how large the largest of its words are, and how far down it stands.
    plain: bool,
    size: f64,
    top: f64,
}

/// The number behind `name` in a style (`top:119px`, `font-size:40.0pt`).
fn number(style: &str, name: &str) -> Option<f64> {
    let rest = &style[style.find(name)? + name.len()..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-'))).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The slides of the page of text.
pub(super) fn pages(html: &str) -> Vec<Page> {
    let mut pages: Vec<Page> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    // The lists that are open, by whether they count; the mark and the words of the paragraph that is; the cells of the row that is.
    let (mut lists, mut line, mut cells): (Vec<bool>, Option<(String, String)>, Option<Vec<String>>) = (Vec::new(), None, None);
    let mut noted = false;
    for piece in pieces_of_html(html) {
        match piece {
            Piece::Open { name, attributes, .. } => {
                let of = |name: &str| attribute(attributes, name).unwrap_or_default().into_owned();
                match name {
                    "div" if of("class") == "slide" => pages.push(Page::default()),
                    "section" => {
                        let style = of("style");
                        if let (Some(page), Some(at)) = (pages.last_mut(), style.find("pageid=")) {
                            page.id = style[at + "pageid=".len()..].split(['&', ')', '"']).next().unwrap_or_default().to_string();
                        }
                    }
                    "div" if of("class") == "shape" => blocks.push(Block { plain: true, top: number(&of("style"), "top:").unwrap_or(0.0), ..Block::default() }),
                    "table" => blocks.push(Block::default()),
                    "aside" => noted = true,
                    "ul" | "ol" => lists.push(name == "ol"),
                    "tr" => cells = Some(Vec::new()),
                    "td" => {
                        if let Some(cells) = &mut cells {
                            cells.push(String::new());
                        }
                    }
                    "p" | "li" => {
                        let mark = match lists.last().filter(|_| name == "li") {
                            Some(counts) => format!("{}{}", "  ".repeat(lists.len() - 1), if *counts { "1. " } else { "- " }),
                            None => String::new(),
                        };
                        if let Some(block) = blocks.last_mut().filter(|_| !noted) {
                            block.plain &= mark.is_empty();
                            block.size = block.size.max(number(&of("style"), "font-size:").unwrap_or(0.0));
                        }
                        line = Some((mark, String::new()));
                    }
                    "br" => {
                        if let Some((_, words)) = &mut line {
                            words.push(' ');
                        }
                    }
                    _ => {}
                }
            }
            Piece::Words(said) => {
                if let Some((_, words)) = &mut line {
                    words.push_str(&said);
                }
            }
            Piece::Close(name) => match name {
                "p" | "li" => {
                    let Some((mark, words)) = line.take().filter(|(_, words)| !words.trim().is_empty()) else { continue };
                    let words = words.trim();
                    match (cells.as_mut().and_then(|cells| cells.last_mut()), pages.last_mut(), blocks.last_mut()) {
                        (Some(cell), ..) => {
                            cell.push_str(if cell.is_empty() { "" } else { " " });
                            cell.push_str(words);
                        }
                        (_, Some(page), _) if noted => page.notes.push(format!("{mark}{words}")),
                        (.., Some(block)) => block.lines.push(format!("{mark}{words}")),
                        _ => {}
                    }
                }
                "ul" | "ol" => {
                    lists.pop();
                }
                "tr" => {
                    if let (Some(cells), Some(block)) = (cells.take(), blocks.last_mut()) {
                        block.lines.push(format!("| {} |", cells.join(" | ")));
                    }
                }
                "section" => {
                    if let Some(page) = pages.last_mut() {
                        (page.title, page.lines) = placed(std::mem::take(&mut blocks));
                    }
                }
                "aside" => noted = false,
                _ => {}
            },
        }
    }
    pages
}

/// The title among what stands on a slide, and the other lines. The page does not say which it is: it is the box with the largest
/// words, the highest of them when several are as large; a list or a table is none.
fn placed(mut blocks: Vec<Block>) -> (String, Vec<String>) {
    blocks.retain(|block| !block.lines.is_empty());
    let first = |one: &Block, other: &Block| other.size.total_cmp(&one.size).then(one.top.total_cmp(&other.top));
    let title = blocks.iter().enumerate().filter(|(_, block)| block.plain && block.lines.len() <= 3).min_by(|(_, one), (_, other)| first(one, other)).map(|(at, _)| at);
    let title = title.map(|at| blocks.remove(at).lines.join(" ")).unwrap_or_default();
    (title, blocks.into_iter().flat_map(|block| block.lines).collect())
}

/// What Slides gives at `rest` of a presentation's address (`export/txt`, `htmlpresent`), or why it gives none, in words the run can
/// act on.
pub(super) fn given(ctx: &mut Ctx<'_>, doc: &Doc, rest: &str) -> Result<String, String> {
    let reply = ctx.get(&address(KIND, doc, rest))?;
    // The page of a presentation says that it is one; any other page in its place asks for a sign-in or for access.
    let is_it = if rest == "htmlpresent" { reply.text.contains("/PresentationObject\"") } else { !refused(&reply.text) && !reply.text.trim_start().starts_with("<!DOCTYPE") };
    if matches!(reply.status, 401 | 403 | 404) || (reply.ok() && !is_it) {
        if let Some(signed_out) = super::super::google_accounts::signed_out(ctx, doc.uid) {
            return Err(ctx.signed_out(&format!("Google Slides did not give presentation {}: {signed_out}", doc.id)));
        }
        let account = doc.uid.map_or_else(|| "the default account".to_string(), |uid| format!("uid {uid}"));
        return Err(format!(
            "Google Slides did not give presentation {} to {account} (HTTP {}): it may be another account's (pass {{presentationId, uid}} with another uid from googleAccounts.list), or not shared with them.",
            doc.id, reply.status
        ));
    }
    if reply.status == 429 {
        return Err("Google was asked for too much in a short time (HTTP 429): wait some seconds and read the presentation again, once".into());
    }
    let cut = reply.cut;
    let text = reply.expect_ok("Google Slides")?.text;
    if cut && rest == "htmlpresent" {
        return Err("the presentation is too long to be read slide by slide: read its text with googleSlides.getPresentationText".into());
    }
    Ok(text)
}

/// The slides of a presentation as they are saved.
pub(super) fn saved(ctx: &mut Ctx<'_>, doc: &Doc) -> Result<Vec<Page>, String> {
    let pages = pages(&given(ctx, doc, "htmlpresent")?);
    if pages.is_empty() { Err("Google Slides' page of the presentation held no slides: read its text with googleSlides.getPresentationText".into()) } else { Ok(pages) }
}
