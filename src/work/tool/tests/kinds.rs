//! What a file is made into, how it is looked at, and what is said of a call that lacks something.

use image::{DynamicImage, GenericImageView as _, ImageFormat, Rgba, RgbaImage};

use super::*;
use crate::work::{Nothing, sheets};

/// A picture of a kind that nothing but the platform reads here.
const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";

fn written(picture: DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, format).unwrap();
    out.into_inner()
}

#[test]
fn a_call_that_lacks_something_is_told_what() {
    let bench = Bench::new();
    bench.files.write("a.txt", b"aaaa and aa", Origin::Made, "").unwrap();
    assert_eq!(bench.call(json!({"do": "read"})), "Not done: Say which file. The files: a.txt.");
    assert_eq!(bench.call(json!({"do": "find", "words": " "})), "Not done: Say which words to find.");
    assert_eq!(bench.call(json!({"do": "write", "file": "b.txt"})), "Not done: Give the text to write.");
    assert_eq!(bench.call(json!({"do": "change", "file": "a.txt", "old": "and"})), "Not done: Give the words to put there, as new (empty takes the old ones out).");
    assert!(bench.call(json!({"do": "convert", "file": "a.txt"})).starts_with("Not done: Say what to make of it"));
    assert!(bench.call(json!({"do": "convert", "file": "a.txt", "to": "report"})).contains("\"report\" does not say what kind of file to make"));
    assert!(bench.call(json!({"do": "convert", "file": "a.txt", "to": ".PDF"})).starts_with("Made: a.pdf — PDF"));
    assert_eq!(bench.names(), ["a.txt", "a.pdf"]);
    let found = bench.call(json!({"do": "find", "words": "aa", "file": "a.txt"}));
    assert_eq!(found, ["0", "2", "9"].map(|at| format!("a.txt at character {at}: aaaa and aa")).join("\n"), "no place is told that begins within another");
}

#[test]
fn a_page_is_read_as_it_is_written_and_a_file_as_far_as_is_asked() {
    let bench = Bench::new();
    let page = "<html><body><p>One</p></body></html>";
    bench.files.write("a.html", page.as_bytes(), Origin::Made, "").unwrap();
    bench.files.write("b.txt", b"abcdefghij", Origin::Made, "").unwrap();
    bench.files.write("none.txt", b"", Origin::Given, "").unwrap();
    assert_eq!(bench.call(json!({"do": "read", "file": "a.html"})), "a.html (web page, 3 characters):\nOne");
    assert_eq!(bench.call(json!({"do": "read", "file": "a.html", "source": true})), format!("a.html (web page, {} characters):\n{page}", page.len()));
    assert_eq!(bench.call(json!({"do": "read", "file": "b.txt", "characters": 4})), "b.txt (text, 10 characters), characters 0 to 4:\nabcd\n[It goes on: read on with from: 4, or give all: true.]");
    assert_eq!(bench.call(json!({"do": "read", "file": "b.txt", "characters": -4})), "b.txt (text, 10 characters):\nabcdefghij", "a number below nought is none");
    assert_eq!(bench.call(json!({"do": "read", "file": "none.txt"})), "none.txt (empty file, 0 characters) holds no words.");
}

#[test]
fn a_long_document_is_read_back_in_part_and_an_empty_one_is_said_to_be() {
    let bench = Bench::new();
    bench.files.write("long.html", format!("<p>{}</p>", "word ".repeat(2_000)).as_bytes(), Origin::Made, "").unwrap();
    bench.files.write("none.html", b"<html><body><div></div></body></html>", Origin::Made, "").unwrap();
    let long = bench.call(json!({"do": "convert", "file": "long.html", "to": "pdf"}));
    assert!(long.ends_with(&format!("\n[The first {READ_BACK} of 9999 characters.]")) && long.len() < READ_BACK + 300, "{}", long.len());
    let none = bench.call(json!({"do": "convert", "file": "none.html", "to": "pdf"}));
    assert!(none.ends_with(" It has 1 page. It holds no words."), "{none}");
    // A page is printed as the file it is, so that what it names is found from where it stands.
    assert_eq!(bench.desk.0.lock().unwrap().iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["long.html", "none.html"]);
}

#[test]
fn a_file_becomes_a_page_that_shows_all_it_holds() {
    let bench = Bench::new();
    let there = |name: &str| std::fs::read_to_string(bench.files.folder().join(name)).unwrap();
    bench.files.write("notes.txt", b"use <b> & </b>", Origin::Made, "").unwrap();
    assert!(bench.call(json!({"do": "convert", "file": "notes.txt", "to": "html"})).ends_with("Read back, it says:\nnotes.txt\nuse <b> & </b>"));
    bench.files.write("costs.csv", b"Item,Price\nTea,3\n", Origin::Made, "").unwrap();
    bench.call(json!({"do": "convert", "file": "costs.csv", "to": "html"}));
    assert!(there("costs.html").contains("<table>"));
    // How a document of the platform's looks is kept by its own reader.
    bench.files.write("old.rtf", b"{\\rtf1 An old letter", Origin::Given, "").unwrap();
    bench.call(json!({"do": "convert", "file": "old.rtf", "to": "html"}));
    assert_eq!(there("old.html"), "<p class=\"kept\">An old letter</p>");
    bench.files.write("plan.md", b"# Plan", Origin::Made, "").unwrap();
    assert!(bench.call(json!({"do": "convert", "file": "plan.md", "to": "pdf"})).ends_with("# Plan"));
    assert!(bench.call(json!({"do": "ask", "file": "plan.md", "question": "Is it one page?"})).ends_with("A cat on a chair."));
    assert!(bench.left().is_empty(), "{:?}", bench.left());
}

#[test]
fn a_table_keeps_its_cells_whatever_marks_them_and_of_several_sheets_none_is_lost_unsaid() {
    let bench = Bench::new();
    let there = |name: &str| std::fs::read_to_string(bench.files.folder().join(name)).unwrap();
    bench.files.write("costs.csv", b"Item,Price\n\"Tea, green\",3.5\n", Origin::Made, "").unwrap();
    bench.call(json!({"do": "convert", "file": "costs.csv", "to": "tsv"}));
    assert_eq!(there("costs.tsv"), "Item\tPrice\nTea, green\t3.5\n");
    bench.call(json!({"do": "convert", "file": "costs.tsv", "to": "back.csv"}));
    assert_eq!(there("back.csv"), there("costs.csv"));
    bench.files.write("names.tsv", b"Last, first\tAge\nKim, Ada\t36\n", Origin::Given, "").unwrap();
    bench.call(json!({"do": "convert", "file": "names.tsv", "to": "csv"}));
    assert_eq!(there("names.csv"), "\"Last, first\",Age\n\"Kim, Ada\",36\n");
    let sheet = |name: &str, cells: &[&str]| sheets::Table { name: name.into(), rows: cells.iter().map(|cell| vec![(*cell).to_owned()]).collect() };
    bench.files.write("two.xlsx", &sheets::workbook(&[sheet("May", &["1"]), sheet("June", &["2"]), sheet("Notes", &[])]), Origin::Given, "").unwrap();
    let refused = bench.call(json!({"do": "convert", "file": "two.xlsx", "to": "csv"}));
    assert!(refused.contains("The workbook has 2 sheets with something in them (May, June)"), "{refused}");
    let page = bench.call(json!({"do": "convert", "file": "two.xlsx", "to": "html"}));
    assert!(page.ends_with("two.xlsx\n## May\n1\n## June\n2"), "{page}");
    bench.files.write("one.xlsx", &sheets::workbook(&[sheet("Notes", &[]), sheet("May", &["1"])]), Origin::Given, "").unwrap();
    bench.call(json!({"do": "convert", "file": "one.xlsx", "to": "csv"}));
    assert_eq!(there("one.csv"), "1\n");
}

#[test]
fn a_word_file_has_the_pictures_its_page_names_and_says_which_were_not_there() {
    let bench = Bench::new();
    bench.files.write("cat.png", &drawing(), Origin::Given, "").unwrap();
    bench.files.write("in/dog.png", &drawing(), Origin::Given, "").unwrap();
    bench.files.write("in/old.gif", GIF, Origin::Given, "").unwrap();
    let made = |page: &str| {
        bench.files.write("in/page.html", page.as_bytes(), Origin::Made, "").unwrap();
        bench.call(json!({"do": "convert", "file": "in/page.html", "to": "in/page.docx"})).lines().next().unwrap().to_owned()
    };
    let all = made("<p>x</p><img src=\"dog.png?v=2\"><img src=\"../cat.png#top\"><img src=\"./old.gif\"><svg width=\"100\" height=\"50\"><rect width=\"9\" height=\"9\"/></svg>");
    assert!(all.contains("made from in/page.html.") && !all.contains("without"), "{all}");
    // What starts at the top of an address, or is of another place, is no file of the chat, though one is called so.
    let some = made("<p>x</p><img src=\"/dog.png\"><img src=\"https://shop.example/cat.png\"><img src=\"cat.png\"><img src=\"../../cat.png\">");
    assert!(some.contains("without what is not among the files: /dog.png, https://shop.example/cat.png, cat.png, ../../cat.png"), "{some}");
    let printed = bench.desk.0.lock().unwrap();
    assert!(printed.len() == 1 && printed[0].1.contains("@page{size:300pt 150pt;"), "a drawing is drawn large enough to be sharp: {printed:?}");
    let within: Vec<_> = std::fs::read_dir(bench.files.folder().join("in")).unwrap().flatten().map(|entry| entry.file_name()).filter(|name| name.to_string_lossy().starts_with('.')).collect();
    assert!(within.is_empty(), "{within:?}");
}

#[test]
fn a_picture_becomes_another_kind_of_picture_and_a_page_of_a_document_one() {
    let bench = Bench::new();
    let there = |name: &str| std::fs::read(bench.files.folder().join(name)).unwrap();
    bench.files.write("clear.png", &drawing(), Origin::Given, "").unwrap();
    bench.call(json!({"do": "convert", "file": "clear.png", "to": "jpg"}));
    let seen = image::load_from_memory(&there("clear.jpg")).unwrap();
    assert!(seen.get_pixel(1, 1).0.iter().all(|part| *part > 250), "what is see-through comes out white, as on paper");
    bench.files.write("old.gif", GIF, Origin::Given, "").unwrap();
    bench.call(json!({"do": "convert", "file": "old.gif", "to": "png"}));
    assert!(there("old.png") == drawing(), "the platform draws what is not read here");
    bench.files.write("two.pdf", b"%PDF-Two", Origin::Given, "").unwrap();
    assert!(bench.call(json!({"do": "convert", "file": "two.pdf", "to": "png"})).starts_with("Made: two.png"));
    assert_eq!(bench.call(json!({"do": "convert", "file": "two.pdf", "to": "png", "page": 2})), "Not done: There is no page 2.");
    assert!(bench.left().is_empty(), "{:?}", bench.left());
}

#[test]
fn a_file_is_shown_to_the_model_that_sees_as_it_is_and_no_larger_than_it_looks_at() {
    let bench = Bench::new();
    let dots = |width, height| DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, Rgba([200, 10, 10, 255])));
    bench.files.write("photo.jpg", &written(dots(4, 4).to_rgb8().into(), ImageFormat::Jpeg), Origin::Given, "").unwrap();
    bench.files.write("wide.png", &written(dots(2_100, 2), ImageFormat::Png), Origin::Given, "").unwrap();
    bench.files.write("long.mp3", &[b"ID3\x03".as_slice(), &vec![b'a'; 22 << 20]].concat(), Origin::Given, "").unwrap();
    for file in ["photo.jpg", "wide.png"] {
        assert_eq!(bench.call(json!({"do": "ask", "file": file, "question": " "})), format!("Of {file}: A cat on a chair."));
    }
    let asked = std::mem::take(&mut *bench.eyes.0.lock().unwrap());
    assert!(asked.iter().all(|(asked, shown)| asked.ends_with(media::WRITE_DOWN) && shown.starts_with("data:image/jpeg;")), "{asked:?}");
    assert_eq!(bench.call(json!({"do": "ask", "file": "long.mp3", "question": "Who speaks?"})), "Not done: long.mp3 is 23.1 MB, and no more than 21.0 MB can be sent to be looked at: cut a part out of it first.");
    assert_eq!(bench.call(json!({"do": "ask", "file": "photo.jpg", "question": "blank"})), "Not done: The model that looks at files gave an empty answer.");
}

#[test]
fn what_nothing_here_opens_is_said_to_be_so() {
    let bench = Bench::new();
    bench.files.write("scan.pdf", b"%PDF-Scan", Origin::Given, "").unwrap();
    bench.files.write("cat.png", &drawing(), Origin::Given, "").unwrap();
    let bare = Files { workspace: &bench.files, shop: &Nothing, eyes: None };
    assert_eq!(bare.call(&json!({"do": "read", "file": "scan.pdf"})), "Not done: Nothing on this device opens a PDF.");
    assert_eq!(bare.call(&json!({"do": "read", "file": "cat.png"})), "Not done: It is a PNG picture, which has no words to read: ask about it instead.");
    assert_eq!(bare.call(&json!({"do": "ask", "file": "cat.png", "question": "What is it?"})), "Not done: There is no model here that sees or hears.");
}
