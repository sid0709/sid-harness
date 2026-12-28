mod kinds;

use std::{path::Path, sync::Mutex};

use serde_json::json;

use super::*;
use crate::{
    ports::{Error, ErrorKind, ModelRequest, ModelResponse},
    work::{Document, Offers, zip::pack},
};

/// A platform whose PDFs are the words of the page printed, after the sign of a PDF. It keeps the name and the source of each
/// page it printed.
#[derive(Default)]
struct Desk(Mutex<Vec<(String, String)>>);

fn drawing() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(3, 2).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

impl Workshop for Desk {
    fn offers(&self) -> Offers {
        Offers { reads: true, draws: true, prints: true, writes: vec!["docx".into(), "rtf".into()], python: None }
    }
    fn read(&self, document: &Path) -> Result<Document, String> {
        let words = String::from_utf8(std::fs::read(document).unwrap()).unwrap();
        Ok(Document { words: words.trim_start_matches("%PDF-").trim_start_matches("{\\rtf1 ").to_owned(), pages: 1 })
    }
    fn draw(&self, _: &Path, page: usize) -> Result<Vec<u8>, String> {
        if page == 1 { Ok(drawing()) } else { Err(format!("There is no page {page}.")) }
    }
    fn print(&self, page: &Path, pdf: &Path) -> Result<Vec<String>, String> {
        let source = std::fs::read_to_string(page).unwrap();
        self.0.lock().unwrap().push((page.file_name().unwrap().to_string_lossy().into_owned(), source.clone()));
        std::fs::write(pdf, format!("%PDF-{}", crate::work::markup::words_of_html(&source))).map_err(|error| error.to_string())?;
        Ok(if source.contains("lost.png") { vec!["lost.png".into()] } else { Vec::new() })
    }
    fn rewrite(&self, from: &Path, to: &Path) -> Result<(), String> {
        let end = |path: &Path| path.extension().unwrap_or_default().to_string_lossy().into_owned();
        let read = || std::fs::read_to_string(from).unwrap();
        let made = match [end(from).as_str(), end(to).as_str()] {
            ["html", "rtf"] => format!("{{\\rtf1 {}", crate::work::markup::words_of_html(&read())),
            ["rtf", "html"] => format!("<p class=\"kept\">{}</p>", read().trim_start_matches("{\\rtf1 ")),
            _ => return Err("a Word document is no work of the platform's".into()),
        };
        std::fs::write(to, made).map_err(|error| error.to_string())
    }
}

/// A model that sees and hears: it keeps what it was asked and shown.
#[derive(Default)]
struct Eyes(Mutex<Vec<(String, String)>>);

impl Model for Eyes {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        let asked = request.messages.last().unwrap();
        self.0.lock().unwrap().push((asked.text.clone(), asked.images[0].chars().take(24).collect()));
        if asked.text.contains("silent") {
            return Err(Error::new(ErrorKind::Server, "no answer"));
        }
        if asked.text.contains("blank") {
            return Ok(ModelResponse { content: " \n".into(), ..ModelResponse::default() });
        }
        Ok(ModelResponse { content: "A cat on a chair.".into(), ..ModelResponse::default() })
    }
    fn name(&self) -> &str {
        "eyes"
    }
}

struct Bench {
    _folder: tempfile::TempDir,
    files: Workspace,
    desk: Desk,
    eyes: Eyes,
}

impl Bench {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        Self { files: Workspace::open(folder.path().join("files")), _folder: folder, desk: Desk::default(), eyes: Eyes::default() }
    }
    fn call(&self, arguments: Value) -> String {
        Files { workspace: &self.files, shop: &self.desk, eyes: Some(&self.eyes) }.call(&arguments)
    }
    fn names(&self) -> Vec<String> {
        self.files.files().into_iter().map(|file| file.name).collect()
    }
    /// What the folder holds that is no file of the chat: what a step in the middle left there.
    fn left(&self) -> Vec<String> {
        let names = std::fs::read_dir(self.files.folder()).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned());
        names.filter(|name| name.starts_with('.') && name.contains(".ThreadId")).collect()
    }
}

/// A value with a comma in it and no quotes moves all that comes after it by a column: said when it is written, and not found in what was
/// made of it.
#[test]
fn a_table_whose_rows_do_not_fit_its_columns_is_said_to_be_one() {
    let bench = Bench::new();
    let write = |name: &str, text: &str| bench.call(json!({"do": "write", "file": name, "text": text}));
    let said = write("towers.csv", "tower,city,height\nHarbour,Seoul, Korea,310\nGarden,Oslo,290\nRiver,Rome, Italy,280\n");
    assert!(said.starts_with("Written: towers.csv") && said.contains("rows do not fit its 3 columns: row 2 has 4 values (2 rows in all)"), "{said}");
    let mended = bench.call(json!({"do": "change", "file": "towers.csv", "old": "Seoul, Korea", "new": "\"Seoul, Korea\""}));
    assert!(mended.contains("Changed in 1 place") && mended.contains("row 4 has 4 values."), "{mended}");
    for (name, text) in [("a.csv", "tower,city\nHarbour,\"Seoul, Korea\"\n\nGarden,Oslo\n"), ("b.tsv", "tower\tcity\nHarbour\tSeoul, Korea\n"), ("c.csv", "one column\nof, words\n"), ("d.md", "a,b\nc,d,e\n"), ("e.csv", "")] {
        assert!(!write(name, text).contains("do not fit"), "{name}");
    }
}

#[test]
fn a_document_is_written_corrected_converted_and_read_back() {
    let bench = Bench::new();
    let page = "<html><head><style>p{margin:0}</style></head><body><h1>Plan</h1><p>Start on Mnday.</p></body></html>";
    assert_eq!(bench.call(json!({"do": "write", "file": "plan.html", "text": page, "note": "The plan"})), "Written: plan.html — web page, 100 bytes, made in this chat: The plan.");
    assert_eq!(bench.call(json!({"do": "change", "file": "plan.html", "old": "Mnday", "new": "Monday"})), "Changed in 1 place: plan.html — web page, 101 bytes, made in this chat: The plan.");
    let made = bench.call(json!({"do": "convert", "file": "plan.html", "to": "pdf"}));
    assert_eq!(made, "Made: plan.pdf — PDF, 28 bytes, made in this chat: made from plan.html. It has 1 page. Read back, it says:\n# Plan\nStart on Monday.");
    let word = bench.call(json!({"do": "convert", "file": "plan", "to": "for Ada/plan.docx"}));
    assert!(word.starts_with("Not done: There is no one file \"plan\". The files: plan.html, plan.pdf."), "{word}");
    let word = bench.call(json!({"do": "convert", "file": "plan.html", "to": "for Ada/plan.docx"}));
    assert!(word.contains("for Ada/plan.docx — Word document") && word.ends_with("# Plan\nStart on Monday."), "{word}");
    let other = bench.call(json!({"do": "convert", "file": "plan.html", "to": "rtf"}));
    assert!(other.starts_with("Made: plan.rtf — ") && other.ends_with("# Plan\nStart on Monday."), "what the harness does not write itself is the platform's to write: {other}");
    let look = |file: &str| bench.call(json!({"do": "ask", "file": file, "question": "Does it look well?"}));
    assert_eq!([look("plan.pdf"), look("for Ada/plan.docx")], ["Of plan.pdf: A cat on a chair.".to_owned(), format!("Of for Ada/plan.docx: A cat on a chair.{ROUGH}")]);
    assert_eq!(bench.names(), ["plan.html", "plan.pdf", "for Ada/plan.docx", "plan.rtf"]);
    assert!(bench.left().is_empty(), "no page of a step in the middle is left: {:?}", bench.left());
}

#[test]
fn a_picture_the_page_names_that_is_not_there_is_told() {
    let bench = Bench::new();
    bench.call(json!({"do": "write", "file": "plan.html", "text": "<html><body><p>Plan</p><img src=\"lost.png\"></body></html>"}));
    let made = bench.call(json!({"do": "convert", "file": "plan.html", "to": "pdf"}));
    assert!(made.contains("made from plan.html, without what is not among the files: lost.png"), "{made}");
}

#[test]
fn a_long_file_is_read_by_parts_or_whole_and_its_words_are_found() {
    let bench = Bench::new();
    let words: String = (0..5_000).map(|number| format!("line {number}\n")).collect();
    let whole = words.chars().count();
    bench.files.write("long.txt", words.as_bytes(), Origin::Given, "").unwrap();
    let first = bench.call(json!({"do": "read", "file": "long.txt"}));
    assert!(first.starts_with(&format!("long.txt (text, {whole} characters), characters 0 to {PART}:\nline 0\n")));
    assert!(first.ends_with(&format!("[It goes on: read on with from: {PART}, or give all: true.]")));
    let last = bench.call(json!({"do": "read", "file": "long.txt", "from": (whole - 10).to_string()}));
    assert_eq!(last, format!("long.txt (text, {whole} characters), from character {} to its end:\nline 4999\n", whole - 10));
    let all = bench.call(json!({"do": "read", "file": "long.txt", "all": "true"}));
    assert_eq!(all, format!("long.txt (text, {whole} characters):\n{words}"));
    assert!(bench.call(json!({"do": "read", "file": "long.txt", "from": 9_999_999})).starts_with("Not done: "));
    let found = bench.call(json!({"do": "find", "words": "LINE 4321"}));
    let at = words.find("line 4321").unwrap();
    assert!(found.starts_with(&format!("long.txt at character {at}: ")), "{found}");
    let many = bench.call(json!({"do": "find", "words": "line 1", "file": "long.txt"}));
    assert!(many.ends_with(&format!("\nThese are the first {PLACES} of 1111 places.")), "{}", &many[many.len() - 80..]);
    assert_eq!(bench.call(json!({"do": "find", "words": "nothing"})), "\"nothing\" stands nowhere in them.");
}

#[test]
fn a_picture_a_recording_and_a_scan_are_asked_about_and_reading_one_writes_down_what_it_says() {
    let bench = Bench::new();
    bench.files.write("cat.png", &drawing(), Origin::Given, "").unwrap();
    bench.files.write("memo.mp3", b"ID3\x03 words", Origin::Given, "").unwrap();
    bench.files.write("scan.pdf", b"%PDF-", Origin::Given, "").unwrap();
    bench.files.write("page.html", b"<html><p>Hello</p></html>", Origin::Made, "").unwrap();
    assert_eq!(bench.call(json!({"do": "ask", "file": "cat.png", "question": "What is it?"})), "Of cat.png: A cat on a chair.");
    assert_eq!(bench.call(json!({"do": "read", "file": "memo.mp3"})), "memo.mp3 (MP3 sound, 17 characters):\nA cat on a chair.");
    assert_eq!(bench.call(json!({"do": "read", "file": "scan.pdf"})), "scan.pdf (PDF, 1 page, 17 characters):\nA cat on a chair.");
    bench.call(json!({"do": "ask", "file": "page.html", "question": "Is it one page?"}));
    assert!(bench.call(json!({"do": "ask", "file": "page.html", "question": "?", "page": 2})).contains("There is no page 2."));
    assert!(bench.call(json!({"do": "ask", "file": "cat.png", "question": "silent"})).starts_with("Not done: The model that looks at files gave no answer"));
    let asked = bench.eyes.0.lock().unwrap();
    let shown: Vec<&str> = asked.iter().map(|(_, shown)| shown.split(';').next().unwrap()).collect();
    assert_eq!(shown, ["data:image/png", "data:audio/mpeg", "data:application/pdf", "data:image/png", "data:image/png"], "a page of a document is shown as it looks");
    assert!(asked[1].0.contains(media::WRITE_DOWN));
    assert_eq!(bench.names().len(), 4, "looking at a page leaves no file");
}

#[test]
fn a_table_becomes_a_workbook_and_a_workbook_a_table() {
    let bench = Bench::new();
    bench.call(json!({"do": "write", "file": "costs.csv", "text": "Item,Price\n\"Tea, green\",3.5\n"}));
    let made = bench.call(json!({"do": "convert", "file": "costs.csv", "to": "costs.xlsx"}));
    assert!(made.contains("costs.xlsx — Excel file") && made.ends_with("1: Item | Price\n2: Tea, green | 3.5"), "{made}");
    let back = bench.call(json!({"do": "convert", "file": "costs.xlsx", "to": "back.csv"}));
    assert!(back.ends_with("Read back, it says:\nItem,Price\n\"Tea, green\",3.5\n"), "{back}");
    bench.call(json!({"do": "write", "file": "sums.md", "text": "# Costs\n| Item | Price |\n|---|---|\n| Tea | 3.5 |\n| Cake | 2 |\n| Total | =SUM(B2:B3) |\n\n# Plan\n| Twice | =Costs!B4*2 |\n|---|---|\n| Bad | =NOSUCH(1) |\n"}));
    let made = bench.call(json!({"do": "convert", "file": "sums.md", "to": "xlsx"}));
    assert!(made.contains("with 2 formulas; kept as words, for it is no formula that is taken here: Plan!B2") && made.contains("4: Total | 5.5") && made.contains("1: Twice | 11"), "{made}");
    let printed = bench.call(json!({"do": "convert", "file": "costs.xlsx", "to": "costs.pdf"}));
    assert!(printed.ends_with("Item | Price\nTea, green | 3.5"), "{printed}");
    bench.call(json!({"do": "write", "file": "notes.md", "text": "# One\n\n- two\n"}));
    let page = bench.call(json!({"do": "convert", "file": "notes.md", "to": "html"}));
    assert!(page.contains("notes.html — web page") && page.ends_with("# One\n- two"), "{page}");
    bench.call(json!({"do": "write", "file": "talk.md", "text": "# Our team\nSpring 2027\n\n## What we do\n- Tea\n  - green\nNotes: Say hello.\n"}));
    let deck = bench.call(json!({"do": "convert", "file": "talk.md", "to": "Team intro.pptx"}));
    assert!(deck.starts_with("Made: Team intro.pptx — PowerPoint file") && ["Our team", "Spring 2027", "What we do", "green", "Say hello."].iter().all(|words| deck.contains(words)), "{deck}");
    assert!(bench.call(json!({"do": "convert", "file": "costs.xlsx", "to": "costs.pptx"})).contains("Slides are made of words written as Markdown"));
    let picture = bench.call(json!({"do": "convert", "file": "notes.md", "to": "notes.jpg"}));
    assert!(picture.starts_with("Made: notes.jpg — JPEG picture"), "{picture}");
}

#[test]
fn what_cannot_be_done_is_said_with_what_can_be() {
    let bench = Bench::new();
    assert_eq!(bench.call(json!({"do": "read", "file": "a.txt"})), "Not done: There is no one file \"a.txt\". There are no files yet.");
    assert_eq!(bench.call(json!({"do": "list"})), "There are no files yet.");
    assert!(bench.call(json!({"do": "fly"})).starts_with("Not done: \"fly\" is nothing this tool does."));
    assert!(bench.call(json!({"do": "write", "file": "cv.pdf", "text": "x"})).contains("convert that to cv.pdf"));
    assert!(bench.call(json!({"do": "write", "file": "../x.txt", "text": "x"})).contains("goes out of the folder"));
    bench.call(json!({"do": "write", "file": "a.txt", "text": "one one"}));
    assert!(bench.call(json!({"do": "convert", "file": "a.txt", "to": "a.key"})).contains("Files are made here as: pdf, docx, rtf, pptx, html, txt, csv, xlsx, png, jpg."));
    assert!(bench.call(json!({"do": "convert", "file": "a.txt", "to": "something nice"})).contains("does not say what kind"));
    assert!(bench.call(json!({"do": "convert", "file": "a.txt", "to": "b.txt"})).contains("a.txt is text already"));
    assert!(bench.call(json!({"do": "change", "file": "a.txt", "old": "one", "new": "two"})).contains("2 times"));
    assert!(bench.call(json!({"do": "change", "file": "a.txt", "old": "three", "new": "two"})).contains("does not stand in"));
    assert_eq!(bench.call(json!({"do": "change", "file": "a.txt", "old": "one", "new": "", "every": true})), "Changed in 2 places: a.txt — text, 1 bytes, made in this chat.");
    assert_eq!(bench.call(json!({"do": "write", "file": "a.txt", "text": "more", "add": true})), "Written: a.txt — text, 5 bytes, made in this chat.");
}

#[test]
fn what_a_page_or_the_person_gave_is_never_written_over_and_what_is_added_to_it_is_the_run_s_own() {
    let bench = Bench::new();
    bench.files.add("sent.png", &drawing(), Origin::Picture, "what shows of the page \"Sent\"").unwrap();
    bench.files.write("bill.pdf", b"%PDF-Bill", Origin::Made, "").unwrap();
    let there = |name: &str| std::fs::read(bench.files.folder().join(name)).unwrap();
    // Named without its end, a picture or a document is meant: words put at its end would leave neither.
    for name in ["sent", "bill"] {
        let said = bench.call(json!({"do": "write", "file": name, "text": "Accepted", "note": "Accepted", "add": true}));
        assert!(said.starts_with("Not done: ") && said.contains("which words are not put into"), "{said}");
    }
    assert!(there("sent.png") == drawing() && there("bill.pdf") == b"%PDF-Bill");
    assert!(bench.files.find("sent.png").unwrap().line().ends_with("picture of a page: what shows of the page \"Sent\""));
    // A picture of a page is what shows that something was done: another of its name goes beside it.
    let made = bench.call(json!({"do": "convert", "file": "bill.pdf", "to": "sent.png"}));
    assert!(made.starts_with("Made: sent (2).png — PNG picture") && there("sent.png") == drawing(), "{made}");
    bench.files.write("form.pdf", b"%PDF-Form", Origin::Given, "").unwrap();
    bench.call(json!({"do": "write", "file": "answers.html", "text": "<p>Yes</p>"}));
    let made = bench.call(json!({"do": "convert", "file": "answers.html", "to": "form.pdf"}));
    assert!(made.starts_with("Made: form (2).pdf — PDF") && there("form.pdf") == b"%PDF-Form", "{made}");
    for (name, origin) in [("told.txt", Origin::Given), ("rows.csv", Origin::Saved)] {
        bench.files.add(name, b"one\n", origin, "").unwrap();
        let (stem, end) = name.split_once('.').unwrap();
        let beside = format!("{stem} (2).{end}");
        let added = bench.call(json!({"do": "write", "file": name, "text": "two\n", "add": true}));
        assert!(added.starts_with(&format!("Written: {beside} — ")) && added.ends_with("made in this chat."), "{added}");
        // It is the run's own from then on, and grows in its place.
        bench.call(json!({"do": "write", "file": beside, "text": "three\n", "add": true}));
        let changed = bench.call(json!({"do": "change", "file": beside, "old": "two", "new": "2"}));
        assert!(changed.starts_with(&format!("Changed in 1 place: {beside} — ")), "{changed}");
        assert_eq!([there(name), there(&beside)], [b"one\n".to_vec(), b"one\n2\nthree\n".to_vec()]);
    }
}

#[test]
fn a_search_says_which_files_it_could_not_look_into() {
    let bench = Bench::new();
    bench.files.write("a.txt", b"the harbour", Origin::Made, "").unwrap();
    bench.files.write("photo.png", &drawing(), Origin::Given, "").unwrap();
    bench.files.write("scan.pdf", b"%PDF-", Origin::Given, "").unwrap();
    let unread = "\nThese hold no words that can be searched: photo.png, scan.pdf. Read them, or ask about them.";
    assert_eq!(bench.call(json!({"do": "find", "words": "ship"})), format!("\"ship\" stands nowhere in them.{unread}"));
    assert_eq!(bench.call(json!({"do": "find", "words": "harbour"})), format!("a.txt at character 4: the harbour{unread}"));
    assert_eq!(bench.call(json!({"do": "find", "words": "ship", "file": "a.txt"})), "\"ship\" stands nowhere in them.");
}

#[test]
fn an_archive_is_listed_and_unpacked_and_no_file_of_it_gets_out_of_the_folder() {
    let bench = Bench::new();
    bench.files.write("all.zip", &pack(&[("in/a.txt", b"one"), ("../../out.txt", b"two")]), Origin::Given, "").unwrap();
    assert_eq!(bench.call(json!({"do": "read", "file": "all.zip"})), "all.zip (zip archive, 43 characters):\nin/a.txt — 3 bytes\n../../out.txt — 3 bytes\n");
    let unpacked = bench.call(json!({"do": "unpack", "file": "all.zip"}));
    assert!(unpacked.starts_with("Unpacked:\nall/in/a.txt — text, 3 bytes") && unpacked.contains("Not unpacked:\n../../out.txt: "), "{unpacked}");
    assert_eq!(bench.names(), ["all.zip", "all/in/a.txt"]);
}

#[test]
fn the_run_is_told_of_what_the_platform_does_and_of_nothing_else() {
    let full = tool(&Desk::default(), true).description;
    assert!(full.contains("Files are made here as: pdf, docx, rtf, pptx, html") && full.contains("ask: file, question") && full.contains("ask how it looks"));
    let bare = tool(&crate::work::Nothing, false).description;
    assert!(!bare.contains("pdf, ") && !bare.contains("ask: file") && !bare.contains("ask how it looks"), "{bare}");
    assert!(!tool(&Desk::default(), false).description.contains("ask how it looks"), "nobody looks where no model sees");
    let told = |done: &str| changes(&json!({"do": done}));
    assert!(["Write", "change", "convert", "unpack"].into_iter().all(told) && !["read", "find", "ask", "list"].into_iter().any(told));
}
