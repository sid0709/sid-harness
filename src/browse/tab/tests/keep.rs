//! A picture of the page kept as a file of the chat: what of the page it holds, what is painted over in it, what it is called,
//! and what the run is told when it holds less than was asked.

use std::path::PathBuf;

use super::*;
use crate::{
    action::Target,
    conduct::RunBrowser,
    secrets::PageBox,
    work::{Origin, Workspace},
};

/// A folder of its own for a test's files, away with it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("sid-keep-{name}-{}-{}", std::process::id(), time::OffsetDateTime::now_utc().unix_timestamp_nanos()));
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A white picture, `width` by `height`.
fn white(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let white = image::RgbImage::from_pixel(width, height, image::Rgb([255, 255, 255]));
    image::codecs::jpeg::JpegEncoder::new(&mut out).encode_image(&white).unwrap();
    out
}

/// A page 800 wide and 2000 long, scrolled down 100, whose window is 600 high.
fn measured() -> Value {
    json!({"url": URL, "title": "Application received", "revision": 0,
        "viewport": {"width": 800, "height": 600, "scrollX": 0, "scrollY": 100, "pageWidth": 800, "pageHeight": 2000}})
}

/// The run's browser on that page, which draws `picture` when asked, with a folder for the chat's files.
fn on_a_page(folder: &Folder, picture: Vec<u8>, draws: bool) -> (Tab, Workspace, Arc<Mutex<Vec<String>>>) {
    let (mut page, asked) = Scripted::new(true);
    page.picture = picture;
    page.draws = draws;
    page.answers = vec![("measure", measured()), ("box", json!({"x": 40, "y": 700, "w": 300, "h": 120}))];
    let files = Workspace::open(&folder.0);
    let mut tab = tab_on(page);
    tab.work_with(files.clone());
    tab.observe(false).unwrap();
    asked.lock().unwrap().clear();
    (tab, files, asked)
}

fn capture(name: &str, whole: bool) -> Kind {
    Kind::Capture { name: name.into(), whole }
}

/// The colour of a pixel of a kept picture.
fn pixel(files: &Workspace, name: &str, x: u32, y: u32) -> [u8; 3] {
    let bytes = std::fs::read(files.path(name).unwrap()).unwrap();
    image::load_from_memory(&bytes).unwrap().to_rgb8().get_pixel(x, y).0
}

#[test]
fn what_shows_is_kept_under_the_name_asked_and_the_next_of_that_name_beside_it() {
    let folder = Folder::new("shows");
    let (mut tab, files, asked) = on_a_page(&folder, white(800, 600), true);
    let results = act(&mut tab, vec![capture("received.png", false), capture("received.png", false)]);
    assert_eq!(results[0].detail, r#"kept as "received.png": what shows of the page"#, "{}", results[0].error);
    assert_eq!(results[1].detail, r#"kept as "received (2).png": what shows of the page"#, "{}", results[1].error);
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("shot")), "what shows is the look's own picture");
    let kept = files.find("received.png").unwrap();
    assert_eq!((kept.origin, kept.media.as_str()), (Origin::Picture, "image/png"));
    assert!(kept.note.contains(r#"what shows of the page "Application received" at https://example.org/form, 20"#), "{}", kept.note);
    assert!(std::fs::read(files.path("received.png").unwrap()).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn a_whole_page_and_a_part_of_it_are_asked_for_by_their_place_on_the_page() {
    let folder = Folder::new("whole");
    let (mut tab, files, asked) = on_a_page(&folder, white(800, 2000), true);
    let results = act(&mut tab, vec![capture("all.jpg", true)]);
    assert_eq!(results[0].detail, r#"kept as "all.jpg": the whole page"#, "{}", results[0].error);
    let mut part = Action::new("a1", capture("number.jpg", false));
    part.target = Some(Target { id: 7, role: "text".into(), name: "Your number is 1204".into(), ..Default::default() });
    let results = tab.act(&[part]).unwrap();
    assert_eq!(results[0].detail, r#"kept as "number.jpg": that part of the page"#, "{}", results[0].error);
    // The part stands 700 down the screen of a page scrolled 100: 800 down the page, below what shows. A little is kept around it.
    let shots: Vec<_> = asked.lock().unwrap().iter().filter(|ask| ask.starts_with("shot")).cloned().collect();
    assert_eq!(shots, ["shot Part { x: 0.0, y: 0.0, w: 800.0, h: 2000.0 }", "shot Part { x: 32.0, y: 792.0, w: 316.0, h: 136.0 }"]);
    assert_eq!(files.files().len(), 2);
}

#[test]
fn a_part_that_shows_is_cut_from_what_shows_and_the_page_is_asked_for_nothing_more() {
    let folder = Folder::new("cut");
    // Two pixels of the picture for one of the page's, with a red box 300 by 120 at (40, 200) of the screen.
    let mut picture = image::RgbImage::from_pixel(1600, 1200, image::Rgb([255, 255, 255]));
    for (x, y) in (80..680).flat_map(|x| (400..640).map(move |y| (x, y))) {
        picture.put_pixel(x, y, image::Rgb([200, 0, 0]));
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode_image(&picture).unwrap();
    let (mut page, asked) = Scripted::new(true);
    page.picture = out;
    page.answers = vec![("measure", measured()), ("box", json!({"x": 40, "y": 200, "w": 300, "h": 120}))];
    let files = Workspace::open(&folder.0);
    let mut tab = tab_on(page);
    tab.work_with(files.clone());
    tab.observe(false).unwrap();
    let mut part = Action::new("a1", capture("box.png", false));
    part.target = Some(Target { id: 7, role: "text".into(), name: "Paid".into(), ..Default::default() });
    let results = tab.act(&[part]).unwrap();
    assert_eq!(results[0].detail, r#"kept as "box.png": that part of the page"#, "{}", results[0].error);
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("shot")), "nothing is drawn anew");
    let kept = image::load_from_memory(&std::fs::read(files.path("box.png").unwrap()).unwrap()).unwrap().to_rgb8();
    // The box, with eight of the page's pixels around it.
    assert_eq!(kept.dimensions(), (632, 272));
    for (x, y) in [(22, 22), (610, 22), (22, 250), (610, 250)] {
        let [red, green, _] = kept.get_pixel(x, y).0;
        assert!(red > 150 && green < 80, "the box's corner: {x},{y}");
    }
    assert!(kept.get_pixel(4, 4).0.iter().all(|part| *part > 200), "and what is around it");
}

#[test]
fn a_browser_that_draws_only_what_shows_keeps_that_and_says_it_is_not_all_that_was_asked() {
    let folder = Folder::new("less");
    let (mut tab, files, _) = on_a_page(&folder, white(800, 600), false);
    let results = act(&mut tab, vec![capture("all.jpg", true)]);
    assert!(results[0].ok, "{}", results[0].error);
    assert!(results[0].detail.starts_with(r#"kept as "all.jpg": only what shows of the page, and not the whole page"#), "{}", results[0].detail);
    assert!(files.find("all.jpg").unwrap().note.starts_with("only what shows of the page"));
    // A page printed is drawn by the browser or not at all.
    let results = act(&mut tab, vec![capture("all.pdf", false)]);
    assert!(!results[0].ok && results[0].error.contains("keeps only what shows"), "{:?}", results[0]);
    assert!(files.find("all.pdf").is_none());
}

#[test]
fn a_page_too_long_for_one_picture_is_kept_from_its_top_and_says_what_keeps_all_of_it() {
    let folder = Folder::new("long");
    let (mut page, asked) = Scripted::new(true);
    page.picture = white(80, 150);
    page.draws = true;
    let mut long = measured();
    long["viewport"]["pageHeight"] = json!(90_000);
    page.answers = vec![("measure", long)];
    let mut tab = tab_on(page);
    tab.work_with(Workspace::open(&folder.0));
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![capture("all.jpg", true)]);
    assert!(results[0].detail.contains("the first 15000 of the page's 90000 pixels: a name that ends in .pdf keeps all of it"), "{:?}", results[0]);
    assert!(asked.lock().unwrap().contains(&"shot Part { x: 0.0, y: 0.0, w: 800.0, h: 15000.0 }".to_owned()));
}

#[test]
fn a_page_is_printed_as_it_comes_and_named_after_its_title_when_no_name_was_given() {
    let folder = Folder::new("print");
    let (mut tab, files, asked) = on_a_page(&folder, b"%PDF-1.7 a page".to_vec(), true);
    let results = act(&mut tab, vec![capture("receipt.pdf", false)]);
    assert_eq!(results[0].detail, r#"kept as "receipt.pdf": the page as it prints"#, "{}", results[0].error);
    assert_eq!(std::fs::read(files.path("receipt.pdf").unwrap()).unwrap(), b"%PDF-1.7 a page");
    assert!(asked.lock().unwrap().contains(&"shot Print".to_owned()));

    let folder = Folder::new("named");
    let (mut tab, files, _) = on_a_page(&folder, white(800, 600), true);
    // A name whose end says no kind of picture keeps its words.
    act(&mut tab, vec![capture("", false), capture("Order no. 7", false)]);
    let names: Vec<_> = files.files().into_iter().map(|file| file.name).collect();
    assert_eq!(names, ["Application received.jpg", "Order no. 7.jpg"]);
}

#[test]
fn a_private_detail_typed_for_the_person_is_covered_in_a_kept_picture_and_never_printed() {
    let folder = Folder::new("private");
    // A sharp screen: two pixels of the picture for one of the page's.
    let (mut tab, files, asked) = on_a_page(&folder, white(1600, 1200), true);
    tab.secrets.typed_into(URL, PageBox { x: 100., y: 300., w: 200., h: 30. });
    let results = act(&mut tab, vec![capture("sent.png", false), capture("sent.jpg", false)]);
    assert!(results.iter().all(|result| result.ok), "{results:?}");
    for name in ["sent.png", "sent.jpg"] {
        // 300 down a page scrolled 100 is 200 down what shows, and 400 down its picture.
        assert!(pixel(&files, name, 400, 430).iter().all(|part| *part < 90), "{name}: the field is painted over");
        assert!(pixel(&files, name, 400, 700).iter().all(|part| *part > 200), "{name}: the rest is not");
        assert!(pixel(&files, name, 1000, 430).iter().all(|part| *part > 200), "{name}: nor what is beside it");
    }
    let results = act(&mut tab, vec![capture("sent.pdf", false)]);
    assert!(!results[0].ok && results[0].error.contains("cannot be covered in a PDF"), "{:?}", results[0]);
    assert!(!asked.lock().unwrap().contains(&"shot Print".to_owned()) && files.find("sent.pdf").is_none());
}

#[test]
fn a_run_that_only_reads_keeps_a_picture_and_one_with_no_folder_says_it_cannot() {
    let folder = Folder::new("reading");
    let (mut page, _) = Scripted::new(true);
    page.picture = white(800, 600);
    let files = Workspace::open(&folder.0);
    let mut tab = tab_on(page).reading_only(true);
    tab.work_with(files.clone());
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![capture("read.jpg", false)]);
    assert!(results[0].ok && files.find("read.jpg").is_some(), "{:?}", results[0]);

    let (mut page, _) = Scripted::new(true);
    page.picture = white(800, 600);
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![capture("read.jpg", false)]);
    assert!(!results[0].ok && results[0].error.contains("no folder to keep files in"), "{:?}", results[0]);
}
