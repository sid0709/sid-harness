//! One kind of file made into another. A web page is the middle of every way to a document: words are laid out as one, a
//! document is opened as one, and one is printed or written out.

use std::path::{Path, PathBuf};

use image::ImageFormat;

use super::{
    Origin, Shape, WorkFile, Workspace, deck, docx,
    kind::{self, extension},
    office::{self, Office},
    read, sheets, text,
    workshop::Workshop,
    zip::Zip,
};
use crate::browse::markdown;

/// How a page made of plain words looks when nothing says otherwise.
const LOOK: &str = "@page{margin:18mm}body{font:11pt/1.5 -apple-system,\"Helvetica Neue\",Arial,sans-serif;color:#1a1a1a}\
    h1{font-size:20pt}h2{font-size:15pt}h3{font-size:12pt}h1,h2,h3{line-height:1.25;break-after:avoid}\
    table{border-collapse:collapse;margin:8pt 0}th,td{border:1px solid #bbb;padding:4pt 7pt;text-align:left;vertical-align:top}\
    pre{white-space:pre-wrap;font:9.5pt/1.45 Menlo,Consolas,monospace}img{max-width:100%}";

/// The kinds a table is written as, and the kinds a picture is.
const TABLES: &[&str] = &["csv", "tsv"];
const PICTURES: &[&str] = &["png", "jpg", "jpeg"];

/// Makes `file` into the kind the end of `to` says, under that name (or its own name with that end, when `to` is an end
/// alone). `page` is the page drawn when a document becomes a picture.
pub(super) fn convert(files: &Workspace, shop: &dyn Workshop, file: &WorkFile, to: &str, page: usize) -> Result<WorkFile, String> {
    let to = named(file, to)?;
    let end = extension(&to);
    let from = files.folder().join(&file.name);
    let shape = kind::of(&from)?;
    let note = format!("made from {}", file.name);
    if end == shape.extension {
        return Err(format!("{} is {} already.", file.name, shape.called));
    }
    if TABLES.contains(&end.as_str()) || end == "xlsx" {
        let tables = tables(&from, shape.shape, shape.extension)?;
        if end == "xlsx" {
            let note = match sheets::formulas(&tables) {
                (0, words) if words.is_empty() => note,
                (count, words) if words.is_empty() => format!("{note}, with {count} formula{}", if count == 1 { "" } else { "s" }),
                (count, words) => format!("{note}, with {count} formulas; kept as words, for it is no formula that is taken here: {}", words.join(", ")),
            };
            return files.write(&to, &sheets::workbook(&tables), Origin::Made, &note);
        }
        let mark = if end == "tsv" { '\t' } else { ',' };
        return files.write(&to, one(&tables)?.iter().map(|row| sheets::line(row, mark)).collect::<String>().as_bytes(), Origin::Made, &note);
    }
    if PICTURES.contains(&end.as_str()) {
        let picture = picture(files, shop, file, page)?;
        let format = if end == "png" { ImageFormat::Png } else { ImageFormat::Jpeg };
        return files.write(&to, &drawn_as(&picture, format)?, Origin::Made, &note);
    }
    match end.as_str() {
        "txt" | "md" => files.write(&to, read::words(shop, &from)?.words.as_bytes(), Origin::Made, &note),
        "html" | "htm" => files.write(&to, page_of(files, shop, file)?.as_bytes(), Origin::Made, &note),
        "pdf" => {
            let (name, pdf) = files.place(&to)?;
            let missing = on_page(files, shop, file, |page| shop.print(page, &pdf))?;
            files.wrote(&name, Origin::Made, &without(note, &missing))
        }
        "docx" => {
            let page = page_of(files, shop, file)?;
            let made = docx::written(&page, &|name| named_beside(files, file, name), &|picture, end, size| as_png(shop, &from, picture, end, size).ok());
            files.write(&to, &made.bytes, Origin::Made, &without(note, &made.missing))
        }
        "pptx" => {
            if shape.shape != Shape::Words {
                return Err(format!("Slides are made of words written as Markdown (.md), not of {}. {}", shape.called, deck::SHAPES));
            }
            let words = std::fs::read(&from).map(|words| text::decode(&words)).map_err(|error| error.to_string())?;
            let name = to.rsplit('/').next().unwrap_or(&to);
            let title = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            files.write(&to, &deck::pptx(title, &words)?, Origin::Made, &note)
        }
        _ if shop.offers().writes.contains(&end) => {
            let (name, document) = files.place(&to)?;
            on_page(files, shop, file, |page| shop.rewrite(page, &document))?;
            files.wrote(&name, Origin::Made, &note)
        }
        _ => Err(format!("There is no way here from {} to {end:?}. {}", shape.called, ways(shop))),
    }
}

/// What a file can be made into here, for the run to be told.
pub(super) fn ways(shop: &dyn Workshop) -> String {
    let offers = shop.offers();
    let mut ends: Vec<&str> = Vec::new();
    if offers.prints {
        ends.push("pdf");
    }
    ends.push("docx");
    ends.extend(offers.writes.iter().map(String::as_str).filter(|end| *end != "docx"));
    ends.extend(["pptx", "html", "txt", "csv", "xlsx", "png", "jpg"]);
    format!("Files are made here as: {}.", ends.join(", "))
}

/// The name of the new file.
fn named(file: &WorkFile, to: &str) -> Result<String, String> {
    let to = to.trim();
    let bare = to.trim_start_matches('.');
    if bare.is_empty() {
        return Err("Say what to make of it: the name of the new file, whose end tells its kind (report.pdf).".into());
    }
    if !extension(to).is_empty() {
        return Ok(to.to_owned());
    }
    if bare.len() > 5 || !bare.chars().all(|sign| sign.is_ascii_alphanumeric()) {
        return Err(format!("{to:?} does not say what kind of file to make: give the new name with its end (report.pdf)."));
    }
    let stem = file.name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty() && !stem.ends_with('/')).map_or(file.name.as_str(), |(stem, _)| stem);
    Ok(format!("{stem}.{}", bare.to_lowercase()))
}

/// The note of a new file, with what its page names and could not be put in it: a picture that is not there leaves a hole
/// nobody hears of otherwise.
fn without(note: String, missing: &[String]) -> String {
    if missing.is_empty() { note } else { format!("{note}, without what is not among the files: {}", missing.join(", ")) }
}

/// Does something with the file as a web page: the file itself when it is one, else a page made for it beside it, so that
/// the pictures it names are found, and taken away after.
fn on_page<T>(files: &Workspace, shop: &dyn Workshop, file: &WorkFile, work: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let from = files.folder().join(&file.name);
    if kind::of(&from)?.shape == Shape::Page {
        return work(&from);
    }
    let page = beside(&from, "html");
    std::fs::write(&page, page_of(files, shop, file)?).map_err(|error| format!("The page to work from could not be written: {error}"))?;
    let done = work(&page);
    let _ = std::fs::remove_file(&page);
    done
}

/// A hidden file beside another, for a step in the middle.
fn beside(file: &Path, end: &str) -> PathBuf {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    file.with_file_name(format!(".{name}.{:?}.{end}", std::thread::current().id()))
}

/// The file that a page names, from the folder the page is in: one of the chat's files and nothing else.
fn named_beside(files: &Workspace, page: &WorkFile, name: &str) -> Option<Vec<u8>> {
    let name = docx::named(name.split(['?', '#']).next().unwrap_or(name));
    let mut path: Vec<&str> = page.name.split('/').collect();
    path.pop();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(path.pop()?),
            part => path.push(part),
        }
    }
    // An address of another place has no file here, whatever it is called.
    if name.starts_with('/') || name.contains(':') {
        return None;
    }
    let file = files.find(&path.join("/"))?;
    std::fs::read(files.folder().join(file.name)).ok()
}

/// A picture of a kind that a document does not take, as a PNG. A drawing is printed first, large enough to stay sharp on paper;
/// `size` is its size in points.
fn as_png(shop: &dyn Workshop, from: &Path, picture: &[u8], end: &str, size: [f32; 2]) -> Result<Vec<u8>, String> {
    let drawing = end == "svg";
    let kept = beside(from, if drawing { "html" } else { end });
    let page = || {
        let [width, height] = size.map(|side| side * (1_200. / size[0].max(size[1])).clamp(1., 4.));
        let look = format!("@page{{size:{width}pt {height}pt;margin:0}}html,body{{margin:0}}svg{{display:block;width:{width}pt;height:{height}pt}}");
        format!("<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>{look}</style></head><body>{}</body></html>", text::decode(picture)).into_bytes()
    };
    std::fs::write(&kept, if drawing { page() } else { picture.to_vec() }).map_err(|error| error.to_string())?;
    let drawn = if drawing {
        let pdf = beside(from, "pdf");
        let drawn = shop.print(&kept, &pdf).and_then(|_| shop.draw(&pdf, 1));
        let _ = std::fs::remove_file(&pdf);
        drawn
    } else {
        shop.draw(&kept, 1)
    };
    let _ = std::fs::remove_file(&kept);
    drawn
}

/// The file as a web page's HTML.
fn page_of(files: &Workspace, shop: &dyn Workshop, file: &WorkFile) -> Result<String, String> {
    let from = files.folder().join(&file.name);
    let what = kind::of(&from)?;
    let last = file.name.rsplit('/').next().unwrap_or(&file.name);
    let body = match what.shape {
        Shape::Page => return std::fs::read(&from).map(|page| text::decode(&page)).map_err(|error| error.to_string()),
        Shape::Picture => format!("<img src=\"{}\">", markdown::escape(last)),
        Shape::Words if what.extension == "md" => markdown::written(&words(shop, &from)?).html,
        Shape::Words if TABLES.contains(&what.extension) => laid_out(&tables(&from, what.shape, what.extension)?),
        Shape::Words => format!("<pre>{}</pre>", markdown::escape(&words(shop, &from)?)),
        Shape::Office(Office::Sheet) => laid_out(&tables(&from, what.shape, what.extension)?),
        Shape::Office(_) | Shape::Document => {
            // The platform's own reader keeps how the document looks; its words alone are what is left without it.
            if shop.offers().writes.iter().any(|end| end == what.extension) {
                let page = beside(&from, "html");
                let kept = shop.rewrite(&from, &page).and_then(|()| std::fs::read(&page).map_err(|error| error.to_string()));
                let _ = std::fs::remove_file(&page);
                if let Ok(kept) = kept {
                    return Ok(text::decode(&kept));
                }
            }
            markdown::written(&words(shop, &from)?).html
        }
        Shape::Sound | Shape::Video | Shape::Archive | Shape::Other => return Err(format!("{} is a {}: it cannot be laid out as a document.", file.name, what.called)),
    };
    Ok(format!("<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title><style>{LOOK}</style></head><body>{body}</body></html>", markdown::escape(last)))
}

fn words(shop: &dyn Workshop, from: &Path) -> Result<String, String> {
    read::words(shop, from).map(|document| document.words)
}

impl Workspace {
    /// The rows of the table a file holds.
    pub(crate) fn rows(&self, file: &WorkFile) -> Result<Vec<Vec<String>>, String> {
        let from = self.folder().join(&file.name);
        let what = kind::of(&from)?;
        one(&tables(&from, what.shape, what.extension)?).cloned()
    }

    /// Writes a table as a file of words, beside the others: over none of them.
    pub(crate) fn add_table(&self, name: &str, rows: &[Vec<String>], note: &str) -> Result<WorkFile, String> {
        self.add(name, rows.iter().map(|row| sheets::line(row, ',')).collect::<String>().as_bytes(), Origin::Made, note)
    }
}

/// The tables of a file: the sheets of a workbook, or the one table a file of words is.
fn tables(from: &Path, shape: Shape, end: &str) -> Result<Vec<sheets::Table>, String> {
    let bytes = std::fs::read(from).map_err(|error| error.to_string())?;
    match shape {
        Shape::Office(Office::Sheet) => office::tables(&Zip::open(&bytes)?),
        Shape::Words => {
            let words = text::decode(&bytes);
            if end == "md" {
                let tables = sheets::under_headings(&words);
                if !tables.is_empty() {
                    return Ok(tables);
                }
            }
            let mark = if end == "tsv" { '\t' } else { sheets::mark(&words) };
            Ok(vec![sheets::Table { name: "Sheet1".into(), rows: sheets::rows(&words, mark) }])
        }
        _ => Err("Only a table or a workbook can be written as a table.".into()),
    }
}

/// The one table to write: a file of words holds one.
fn one(tables: &[sheets::Table]) -> Result<&Vec<Vec<String>>, String> {
    let filled: Vec<&sheets::Table> = tables.iter().filter(|table| !table.rows.is_empty()).collect();
    match filled.as_slice() {
        [] => Err("The workbook holds nothing.".into()),
        [table] => Ok(&table.rows),
        [_, ..] => Err(format!(
            "The workbook has {} sheets with something in them ({}), and a table is one: read it, and write the one you need.",
            filled.len(),
            filled.iter().map(|table| table.name.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

fn laid_out(tables: &[sheets::Table]) -> String {
    let mut out = markdown::Written::default();
    for table in tables.iter().filter(|table| !table.rows.is_empty()) {
        if tables.len() > 1 {
            out.html.push_str(&format!("<h2>{}</h2>", markdown::escape(&table.name)));
        }
        markdown::push_table(&table.rows, &mut out);
    }
    out.html
}

/// How a file looks, as a picture: a picture itself, or the page of a document, which one that is none is first printed as.
pub(super) fn picture(files: &Workspace, shop: &dyn Workshop, file: &WorkFile, page: usize) -> Result<Vec<u8>, String> {
    let from = files.folder().join(&file.name);
    let what = kind::of(&from)?;
    if what.shape == Shape::Picture {
        let bytes = std::fs::read(&from).map_err(|error| error.to_string())?;
        // A picture of a kind that is not read here is drawn by the platform.
        return if matches!(what.extension, "png" | "jpg") { Ok(bytes) } else { shop.draw(&from, 1) };
    }
    if what.extension == "pdf" {
        return shop.draw(&from, page);
    }
    let pdf = beside(&from, "pdf");
    let drawn = on_page(files, shop, file, |web| shop.print(web, &pdf)).and_then(|_| shop.draw(&pdf, page));
    let _ = std::fs::remove_file(&pdf);
    drawn
}

/// A picture written as another kind of picture.
pub(super) fn drawn_as(picture: &[u8], format: ImageFormat) -> Result<Vec<u8>, String> {
    if image::guess_format(picture).is_ok_and(|kind| kind == format) {
        return Ok(picture.to_vec());
    }
    let picture = image::load_from_memory(picture).map_err(|error| format!("The picture could not be read: {error}"))?;
    let mut out = std::io::Cursor::new(Vec::new());
    // A JPEG has no see-through parts: they come out white, as on paper.
    let picture = if format == ImageFormat::Jpeg { on_white(picture) } else { picture };
    picture.write_to(&mut out, format).map_err(|error| format!("The picture could not be written: {error}"))?;
    Ok(out.into_inner())
}

fn on_white(picture: image::DynamicImage) -> image::DynamicImage {
    if !picture.color().has_alpha() {
        return picture;
    }
    let mut paper = image::RgbaImage::from_pixel(picture.width(), picture.height(), image::Rgba([255; 4]));
    image::imageops::overlay(&mut paper, &picture.to_rgba8(), 0, 0);
    image::DynamicImage::ImageRgba8(paper).to_rgb8().into()
}
