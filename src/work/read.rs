//! The words of a file, whatever it is: as it is written, out of the XML of a document, or by the platform's reader.

use std::path::Path;

use super::{
    Shape,
    kind::{self, FileKind},
    markup, office, text,
    workshop::{Document, Workshop},
    zip::Zip,
};

/// The words of the file at `path`. A picture, a recording and a file of an unknown kind have none here.
pub(super) fn words(shop: &dyn Workshop, path: &Path) -> Result<Document, String> {
    let what = kind::of(path)?;
    let bytes = || std::fs::read(path).map_err(|error| format!("The file could not be read: {error}"));
    let plain = |words: String| Document { words, pages: 0 };
    match what.shape {
        Shape::Words => Ok(plain(text::decode(&bytes()?))),
        Shape::Page => Ok(plain(markup::words_of_html(&text::decode(&bytes()?)))),
        Shape::Office(kind) => {
            let bytes = bytes()?;
            Ok(plain(office::words(&Zip::open(&bytes)?, kind)?))
        }
        Shape::Document if shop.offers().reads => shop.read(path),
        Shape::Archive if what.extension == "zip" => {
            let bytes = bytes()?;
            let zip = Zip::open(&bytes)?;
            Ok(plain(zip.sizes().map(|(name, size)| format!("{name} — {}\n", super::size(size as u64))).collect()))
        }
        _ => Err(wordless(what)),
    }
}

/// Said of a file whose words cannot be read.
fn wordless(what: FileKind) -> String {
    match what.shape {
        Shape::Picture | Shape::Sound | Shape::Video => format!("It is a {}, which has no words to read: ask about it instead.", what.called),
        Shape::Document => format!("Nothing on this device opens a {}.", what.called),
        Shape::Archive => format!("Nothing here opens a {}.", what.called),
        _ => format!("It is a {}: its first bytes are of no kind that is known here.", what.called),
    }
}
