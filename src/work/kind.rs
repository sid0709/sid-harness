//! What a file is, told from what is in it: the name a person or a page gave it may say nothing, or something else. Only
//! for words does the name help, since a table, a note and a program are all kept as plain words.

use std::{fs::File, io::Read, path::Path};

use super::{
    office::{self, Office},
    zip::Zip,
};

/// How much of a file tells what it is.
const HEAD: usize = 8 * 1024;
/// The largest archive looked into to tell whether it is a document. A document is far smaller; a larger one is an archive.
const LOOKED_INTO: u64 = 512 * 1024 * 1024;

/// What can be done with a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Words kept as they are read: a note, a table, a program, data.
    Words,
    /// A page's HTML.
    Page,
    /// A document made of XML in an archive, which the harness reads itself.
    Office(Office),
    /// A document the platform's reader opens: a PDF, an old Word file, RTF.
    Document,
    Picture,
    Sound,
    Video,
    Archive,
    Other,
}

/// What a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileKind {
    pub media: &'static str,
    /// What a person calls it.
    pub called: &'static str,
    /// The end of a name that says what it is.
    pub extension: &'static str,
    pub shape: Shape,
}

const fn kind(media: &'static str, called: &'static str, extension: &'static str, shape: Shape) -> FileKind {
    FileKind { media, called, extension, shape }
}

const PDF: FileKind = kind("application/pdf", "PDF", "pdf", Shape::Document);
const TEXT: FileKind = kind("text/plain", "text", "txt", Shape::Words);
const HTML: FileKind = kind("text/html", "web page", "html", Shape::Page);
const ZIP: FileKind = kind("application/zip", "zip archive", "zip", Shape::Archive);
const OTHER: FileKind = kind("application/octet-stream", "file of an unknown kind", "", Shape::Other);
const EMPTY: FileKind = kind("text/plain", "empty file", "txt", Shape::Words);

/// The kinds told by the signs at the start of the file.
const SIGNS: &[(&[u8], FileKind)] = &[
    (b"\x89PNG\r\n\x1a\n", kind("image/png", "PNG picture", "png", Shape::Picture)),
    (b"\xFF\xD8\xFF", kind("image/jpeg", "JPEG picture", "jpg", Shape::Picture)),
    (b"GIF87a", kind("image/gif", "GIF picture", "gif", Shape::Picture)),
    (b"GIF89a", kind("image/gif", "GIF picture", "gif", Shape::Picture)),
    (b"BM", kind("image/bmp", "BMP picture", "bmp", Shape::Picture)),
    (b"II*\0", kind("image/tiff", "TIFF picture", "tiff", Shape::Picture)),
    (b"MM\0*", kind("image/tiff", "TIFF picture", "tiff", Shape::Picture)),
    (b"{\\rtf", kind("application/rtf", "RTF document", "rtf", Shape::Document)),
    (b"ID3", kind("audio/mpeg", "MP3 sound", "mp3", Shape::Sound)),
    (b"OggS", kind("audio/ogg", "Ogg sound", "ogg", Shape::Sound)),
    (b"fLaC", kind("audio/flac", "FLAC sound", "flac", Shape::Sound)),
    (b"\x1A\x45\xDF\xA3", kind("video/webm", "WebM video", "webm", Shape::Video)),
    (b"\x1F\x8B", kind("application/gzip", "gzip archive", "gz", Shape::Archive)),
    (b"7z\xBC\xAF\x27\x1C", kind("application/x-7z-compressed", "7-Zip archive", "7z", Shape::Archive)),
    (b"Rar!\x1A\x07", kind("application/vnd.rar", "RAR archive", "rar", Shape::Archive)),
];

/// The kinds of words the end of the name tells apart. What is in the file has already said that it is words.
const NAMED: &[(&[&str], FileKind)] = &[
    (&["csv"], kind("text/csv", "CSV table", "csv", Shape::Words)),
    (&["tsv", "tab"], kind("text/tab-separated-values", "TSV table", "tsv", Shape::Words)),
    (&["md", "markdown"], kind("text/markdown", "Markdown text", "md", Shape::Words)),
    (&["json", "jsonl", "ndjson", "geojson", "ipynb"], kind("application/json", "JSON data", "json", Shape::Words)),
    (&["xml", "plist", "rss"], kind("application/xml", "XML data", "xml", Shape::Words)),
    (&["yaml", "yml"], kind("application/yaml", "YAML data", "yaml", Shape::Words)),
    (&["html", "htm", "xhtml"], HTML),
    (&["py"], kind("text/x-python", "Python program", "py", Shape::Words)),
    (&["js", "mjs", "ts"], kind("text/javascript", "JavaScript program", "js", Shape::Words)),
    (&["css"], kind("text/css", "style sheet", "css", Shape::Words)),
    (&["svg"], kind("image/svg+xml", "SVG drawing", "svg", Shape::Words)),
    (&["ics"], kind("text/calendar", "calendar file", "ics", Shape::Words)),
    (&["vcf"], kind("text/vcard", "contact card", "vcf", Shape::Words)),
    (&["eml"], kind("message/rfc822", "e-mail", "eml", Shape::Words)),
];

/// What the file at `path` is.
pub fn of(path: &Path) -> Result<FileKind, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    of_file(path, &name).map_err(|error| format!("{name} could not be read: {error}"))
}

/// What the file at `path` is, by the name it is to have.
pub(super) fn of_file(path: &Path, name: &str) -> std::io::Result<FileKind> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut head = Vec::with_capacity(HEAD);
    file.by_ref().take(HEAD as u64).read_to_end(&mut head)?;
    if head.starts_with(b"PK\x03\x04") && size <= LOOKED_INTO {
        file.read_to_end(&mut head)?;
        return Ok(of_archive(&head));
    }
    Ok(of_bytes(&head, name))
}

/// What a file that starts with these bytes is, by the name it has.
pub fn of_bytes(head: &[u8], name: &str) -> FileKind {
    if head.is_empty() {
        return EMPTY;
    }
    if head.starts_with(b"PK\x03\x04") {
        return of_archive(head);
    }
    // A PDF may have a few bytes before its sign.
    if head[..head.len().min(1024)].windows(5).any(|sign| sign == b"%PDF-") {
        return PDF;
    }
    if let Some(found) = boxed(head) {
        return found;
    }
    // Two letters begin many a text ("BMW is …"): a picture of that kind has its size and four empty bytes after them.
    let signed = SIGNS.iter().find(|(sign, _)| head.starts_with(sign) && (*sign != b"BM" || head.get(6..10) == Some(&[0; 4])));
    if let Some((_, found)) = signed {
        return *found;
    }
    if head.len() > 2 && head[0] == 0xFF && head[1] & 0xE6 == 0xE2 {
        return kind("audio/mpeg", "MP3 sound", "mp3", Shape::Sound);
    }
    if head.get(257..262) == Some(b"ustar") {
        return kind("application/x-tar", "tar archive", "tar", Shape::Archive);
    }
    // Word, Excel and PowerPoint before 2007 keep their files alike: only the name tells them apart.
    if head.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1") {
        return match extension(name).as_str() {
            "xls" => kind("application/vnd.ms-excel", "old Excel file", "xls", Shape::Document),
            "ppt" => kind("application/vnd.ms-powerpoint", "old PowerPoint file", "ppt", Shape::Document),
            _ => kind("application/msword", "old Word document", "doc", Shape::Document),
        };
    }
    if super::text::is_words(head) { of_words(head, name) } else { OTHER }
}

/// A file made of named boxes (`ftyp`, `RIFF`): the name of its first box tells what it is.
fn boxed(head: &[u8]) -> Option<FileKind> {
    let brand = head.get(8..12)?;
    if head.starts_with(b"RIFF") {
        return match brand {
            b"WAVE" => Some(kind("audio/wav", "WAV sound", "wav", Shape::Sound)),
            b"WEBP" => Some(kind("image/webp", "WebP picture", "webp", Shape::Picture)),
            b"AVI " => Some(kind("video/x-msvideo", "AVI video", "avi", Shape::Video)),
            _ => None,
        };
    }
    (head.get(4..8)? == b"ftyp").then(|| match brand {
        b"heic" | b"heix" | b"mif1" | b"msf1" | b"hevc" => kind("image/heic", "HEIC picture", "heic", Shape::Picture),
        b"avif" | b"avis" => kind("image/avif", "AVIF picture", "avif", Shape::Picture),
        b"M4A " | b"M4B " => kind("audio/mp4", "M4A sound", "m4a", Shape::Sound),
        b"qt  " => kind("video/quicktime", "QuickTime video", "mov", Shape::Video),
        _ => kind("video/mp4", "MP4 video", "mp4", Shape::Video),
    })
}

/// What an archive is: a document made of XML, or files kept together.
fn of_archive(bytes: &[u8]) -> FileKind {
    let Ok(zip) = Zip::open(bytes) else { return ZIP };
    let Some(document) = office::kind(&zip) else { return ZIP };
    let shape = Shape::Office(document);
    let open = |media: &'static str| match media {
        "application/vnd.oasis.opendocument.spreadsheet" => kind(media, "OpenDocument sheet", "ods", shape),
        "application/vnd.oasis.opendocument.presentation" => kind(media, "OpenDocument slides", "odp", shape),
        _ => kind("application/vnd.oasis.opendocument.text", "OpenDocument text", "odt", shape),
    };
    match document {
        Office::Word => kind("application/vnd.openxmlformats-officedocument.wordprocessingml.document", "Word document", "docx", shape),
        Office::Sheet => kind("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "Excel file", "xlsx", shape),
        Office::Slides => kind("application/vnd.openxmlformats-officedocument.presentationml.presentation", "PowerPoint file", "pptx", shape),
        Office::Book => kind("application/epub+zip", "e-book", "epub", shape),
        Office::Open => match zip.text("mimetype").unwrap_or_default().trim() {
            media if media.contains("spreadsheet") => open("application/vnd.oasis.opendocument.spreadsheet"),
            media if media.contains("presentation") => open("application/vnd.oasis.opendocument.presentation"),
            _ => open(""),
        },
    }
}

/// Which kind of words these are: by how they start, else by the end of the name.
fn of_words(head: &[u8], name: &str) -> FileKind {
    let start = super::text::decode(head).trim_start_matches('\u{feff}').trim_start().chars().take(200).collect::<String>().to_lowercase();
    if start.starts_with("<!doctype html") || start.starts_with("<html") {
        return HTML;
    }
    if start.starts_with("<svg") || (start.starts_with("<?xml") && start.contains("<svg")) {
        return kind("image/svg+xml", "SVG drawing", "svg", Shape::Words);
    }
    let end = extension(name);
    if let Some((_, found)) = NAMED.iter().find(|(ends, _)| ends.contains(&end.as_str())) {
        return *found;
    }
    if start.starts_with("<?xml") {
        return kind("application/xml", "XML data", "xml", Shape::Words);
    }
    TEXT
}

/// The end of a name after its last dot, in small letters.
pub fn extension(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, end)| end.to_lowercase()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::zip::pack;

    #[test]
    fn a_file_is_told_by_what_is_in_it_and_not_by_its_name() {
        let word = pack(&[("word/document.xml", b"<w:document/>")]);
        assert_eq!(of_bytes(&word, "letter.pdf").extension, "docx");
        assert_eq!(of_bytes(b"%PDF-1.7\n...", "letter.docx").media, "application/pdf");
        assert_eq!(of_bytes(b"\xEF\xBB\xBF\n%PDF-1.4", "x").media, "application/pdf");
        assert_eq!(of_bytes(b"\x89PNG\r\n\x1a\n....", "photo.jpg").media, "image/png");
        assert_eq!(of_bytes(b"\0\0\0\x18ftypheic....", "photo").media, "image/heic");
        assert_eq!(of_bytes(b"\0\0\0\x18ftypisom....", "clip").shape, Shape::Video);
        assert_eq!(of_bytes(b"\0\0\0\x18ftypM4A ....", "memo.mp4").shape, Shape::Sound);
        assert_eq!(of_bytes(b"RIFF\x10\0\0\0WAVEfmt ", "a").media, "audio/wav");
        assert_eq!(of_bytes(b"RIFF\x10\0\0\0WEBPVP8 ", "a").media, "image/webp");
        assert_eq!(of_bytes(b"\xFF\xFB\x90\x64\0\0\0\0", "song").media, "audio/mpeg");
        assert_eq!(of_bytes(&[0, 1, 2, 3, 0, 9, 8, 255], "a.txt").shape, Shape::Other);
        assert_eq!(of_bytes(&pack(&[("a.txt", b"x")]), "a.docx").shape, Shape::Archive);
        assert_eq!(of_bytes(b"\0\0\0\x18ftypavif....", "photo").media, "image/avif");
        assert_eq!(of_bytes(b"\0\0\0\x18ftypqt  ....", "clip.mp4").extension, "mov");
        assert_eq!(of_bytes(b"RIFF\x10\0\0\0AVI LIST", "a").shape, Shape::Video);
        assert_eq!(of_bytes(&[&[0; 257], b"ustar\x0000".as_slice()].concat(), "all").extension, "tar");
    }

    #[test]
    fn documents_kept_alike_are_told_apart() {
        // Those from before 2007 by their names, for nothing else in their first bytes tells.
        let old = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1\0\0";
        assert_eq!(["a.xls", "a.PPT", "a.doc", "a"].map(|name| of_bytes(old, name).extension), ["xls", "ppt", "doc", "doc"]);
        let open = |media: &str| of_bytes(&pack(&[("mimetype", media.as_bytes()), ("content.xml", b"<a/>")]), "a").extension;
        assert_eq!(["text", "spreadsheet", "presentation"].map(|named| open(&format!("application/vnd.oasis.opendocument.{named}\n"))), ["odt", "ods", "odp"]);
    }

    #[test]
    fn words_are_told_apart_by_how_they_start_and_then_by_their_name() {
        assert_eq!(of_bytes(b"  <!DOCTYPE html><p>x", "notes.txt").shape, Shape::Page);
        assert_eq!(of_bytes(b"a,b\n1,2\n", "costs.CSV").media, "text/csv");
        assert_eq!(of_bytes(b"BMW is a car maker.", "notes").media, "text/plain");
        assert_eq!(of_bytes(b"BM\x36\x10\0\0\0\0\0\0\x36\0", "x").media, "image/bmp");
        assert_eq!(of_bytes(b"{\"a\": 1}", "data").media, "text/plain", "nothing but the name says it is data");
        assert_eq!(of_bytes(b"<svg xmlns='x'/>", "a.txt").extension, "svg");
        assert_eq!(of_bytes(b"<?xml version='1.0'?>\n<svg/>", "a.xml").extension, "svg");
        assert_eq!(of_bytes(b"<?xml version='1.0'?>\n<a/>", "a").extension, "xml");
        assert_eq!(of_bytes(b"", "x.pdf").called, "empty file");
        assert_eq!(extension("a.tar.GZ"), "gz");
        assert_eq!(extension("folder.d/file"), "");
        assert_eq!(extension(".hidden"), "");
    }

    #[test]
    fn a_file_on_disk_is_looked_into_when_it_is_an_archive() {
        let folder = tempfile::tempdir().unwrap();
        // Bytes that cannot be packed smaller: the list of what is in an archive stands at its end, past what tells the other kinds.
        let padding: Vec<u8> = (0..3 * HEAD as u32).scan(1u32, |last, _| Some({ *last = last.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (*last >> 24) as u8 })).collect();
        let book = pack(&[("a.bin", &padding), ("xl/workbook.xml", b"<workbook/>")]);
        assert!(book.len() > 2 * HEAD);
        let path = folder.path().join("figures");
        std::fs::write(&path, book).unwrap();
        assert_eq!(of(&path).unwrap().extension, "xlsx");
        assert!(of(&folder.path().join("none")).is_err());
    }
}
