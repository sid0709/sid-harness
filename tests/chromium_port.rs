//! The test browser answers the harness's page port as Sid's window does, where a benchmark on the open web needs it: the
//! tabs a page opens, and the frames of other sites. Run with `cargo test --test chromium_port`.

use std::path::{Path, PathBuf};

use serde_json::json;
use sid_harness::{
    action::{Action, Kind},
    browse::{Pace, Tab},
    conduct::RunBrowser,
    mission::Teller,
    observe::{Observation, TabState},
    page::PageNode,
    ports::Browser,
    work::Workspace,
};

#[path = "chromium.rs"]
mod chromium;

use chromium::Chromium;

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/browser/browser.mjs")
}

/// The run's browser on a site of the test's own, with these pages.
fn browser(pages: &[(&str, &str)]) -> Tab {
    let chromium = Chromium::launch(&script()).expect("Chromium did not start: run npm install in tests/browser");
    for (url, body) in pages {
        chromium.fixture("GET", url, 200, body, "text/html; charset=utf-8").unwrap();
    }
    let mut tab = Tab::new(Box::new(chromium), Pace::default(), Teller::new(|_| {})).with_tabs(true);
    tab.open(pages[0].0).expect("the page did not open");
    tab
}

fn look(browser: &mut Tab) -> Observation {
    browser.observe(false).expect("the page was not read")
}

fn node<'a>(look: &'a Observation, role: &str, name: &str) -> &'a PageNode {
    let nodes = &look.page.as_ref().expect("a page map").nodes;
    nodes.iter().find(|node| node.role == role && node.name == name).unwrap_or_else(|| panic!("no {role} {name:?} in {nodes:#?}"))
}

fn act(browser: &mut Tab, actions: &[Action]) {
    for result in browser.act(actions).expect("the actions were not run") {
        assert!(result.ok, "{result:?}");
    }
}

/// A click on a node of the last look.
fn click(node: &PageNode) -> Action {
    serde_json::from_value(json!({
        "id": "a1", "kind": "click", "x": node.x + node.w / 2., "y": node.y + node.h / 2.,
        "target": {"id": node.id, "role": node.role, "name": node.name, "frame": node.frame},
    }))
    .unwrap()
}

/// A link to a new tab opens one beside the run, which goes to it, reads it, closes it and is back where it was.
#[test]
fn a_tab_a_page_opens_joins_the_run_and_closing_it_goes_back() {
    let mut browser = browser(&[
        ("https://shop.example/", r#"<title>Shop</title><h1>Shop</h1><p><a href="https://docs.example/" target="_blank" rel="noopener">Manual</a></p>"#),
        ("https://docs.example/", "<title>Manual</title><h1>How to boil water</h1>"),
    ]);
    let first = look(&mut browser);
    assert_eq!(first.tabs.len(), 1);
    act(&mut browser, &[click(node(&first, "link", "Manual"))]);
    let opened = (0..40)
        .find_map(|_| {
            let seen = look(&mut browser);
            seen.tabs.iter().any(|tab| tab.title == "Manual").then_some(seen)
        })
        .expect("the tab the page opened is not listed");
    assert_eq!(opened.url, "https://shop.example/", "the run stays where it is");
    let manual = opened.tabs.iter().find(|tab| tab.title == "Manual").unwrap();
    assert_eq!((manual.number, manual.from, manual.url.as_str()), (2, Some(1), "https://docs.example/"));

    act(&mut browser, &[Action::new("a2", Kind::SwitchTab { tab: 2 })]);
    let there = look(&mut browser);
    node(&there, "heading", "How to boil water");
    let states: Vec<_> = there.tabs.iter().map(|tab| (tab.number, tab.state)).collect();
    assert_eq!(states, [(1, TabState::Waiting), (2, TabState::Here)]);

    act(&mut browser, &[Action::new("a3", Kind::CloseTab { tab: None })]);
    let back = look(&mut browser);
    assert_eq!((back.url.as_str(), back.tabs.len()), ("https://shop.example/", 1));
}

/// A form in a frame of another site is on the page's map, and what is typed there lands in it.
#[test]
fn a_form_in_a_frame_of_another_site_is_read_and_filled() {
    let mut browser = browser(&[
        ("https://shop.example/", r#"<h1>Shop</h1><iframe src="https://forms.example/form" width="400" height="200"></iframe>"#),
        ("https://forms.example/form", r#"<label>Full name <input name="who"></label>"#),
    ]);
    let seen = (0..40)
        .find_map(|_| {
            let seen = look(&mut browser);
            let there = seen.page.as_ref().is_some_and(|page| page.nodes.iter().any(|node| node.role == "textbox"));
            there.then_some(seen)
        })
        .expect("the frame's form is not on the map");
    let field = node(&seen, "textbox", "Full name");
    act(&mut browser, &[click(field)]);
    act(&mut browser, &[serde_json::from_value(json!({"id": "a2", "kind": "type", "text": "Ada Lovelace"})).unwrap()]);
    let filled = look(&mut browser);
    let written = format!("{:?}", node(&filled, "textbox", "Full name"));
    assert!(written.contains("Ada Lovelace"), "{written}");
}

/// A picture of the page is a file of the chat: what shows, the page from top to end, one part of it below what shows, and the
/// page as it prints.
#[test]
fn a_page_is_kept_as_a_picture_or_a_pdf_whole_or_in_part() {
    let mut browser = browser(&[(
        "https://shop.example/",
        r#"<title>Order placed</title><body style="margin:0"><h1>Order placed</h1><div style="height:2400px"></div>
        <p id="n" style="margin:0;width:300px;height:80px;background:#c00000;color:#fff">Your number is 1204</p>"#,
    )]);
    let folder = std::env::temp_dir().join(format!("sid-kept-{}", std::process::id()));
    let files = Workspace::open(&folder);
    browser.work_with(files.clone());
    let seen = look(&mut browser);
    let number = seen.page.as_ref().unwrap().nodes.iter().find(|node| node.name.contains("Your number is 1204")).expect("the number is on the map").clone();
    let keep = |id: &str, name: &str, whole: bool, node: Option<&PageNode>| -> Action {
        let target = node.map(|node| json!({"id": node.id, "role": node.role, "name": node.name, "frame": node.frame}));
        serde_json::from_value(json!({"id": id, "kind": "capture", "name": name, "whole": whole, "target": target})).unwrap()
    };
    act(&mut browser, &[
        keep("a1", "shown.png", false, None),
        keep("a2", "whole.jpg", true, None),
        keep("a3", "number.png", false, Some(&number)),
        keep("a4", "printed.pdf", false, None),
    ]);
    let read = |name: &str| std::fs::read(files.path(name).unwrap()).unwrap();
    let size = |name: &str| {
        let picture = sid_harness::image::load_from_memory(&read(name)).unwrap();
        (picture.width(), picture.height())
    };
    let shown = size("shown.png");
    let whole = size("whole.jpg");
    assert!(whole.0 == shown.0 && whole.1 > 2400 && whole.1 > shown.1, "{shown:?} {whole:?}");
    let part = sid_harness::image::load_from_memory(&read("number.png")).unwrap().to_rgb8();
    assert!(part.width() >= 100 && part.height() < 200, "{:?}", part.dimensions());
    let corner = part.get_pixel(part.width() - 2, part.height() - 2).0;
    assert!(corner[0] > 150 && corner[1] < 60, "the red behind the number, from below what shows: {corner:?}");
    assert!(read("printed.pdf").starts_with(b"%PDF-"));
    let _ = std::fs::remove_dir_all(folder);
}
