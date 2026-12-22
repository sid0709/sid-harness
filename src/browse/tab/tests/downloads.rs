//! The files a page gives: what comes is kept among the files of the chat and told once, what was there before the run is left,
//! and a file the run asks for is waited for.

use std::path::PathBuf;

use super::*;
use crate::{
    action::Target,
    browse::Fetched,
    conduct::RunBrowser,
    work::{Origin, Workspace},
};

/// A folder of its own for a test: the browser's downloads, and the chat's files.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("sid-downloads-{name}-{}-{}", std::process::id(), time::OffsetDateTime::now_utc().unix_timestamp_nanos()));
        std::fs::create_dir_all(path.join("browser")).unwrap();
        Self(path)
    }

    /// A file the browser has downloaded.
    fn came(&self, id: &str, name: &str, words: &str) -> Download {
        let path = self.0.join("browser").join(name);
        std::fs::write(&path, words).unwrap();
        entry(id, name, Fetched::Kept(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn entry(id: &str, name: &str, state: Fetched) -> Download {
    Download { id: id.into(), name: name.into(), url: format!("https://files.example/{name}?token=abc"), state }
}

/// The run's browser, whose page lists these downloads at each ask after the run began; `before` is what it lists then.
fn with_downloads(folder: &Folder, before: Vec<Download>, after: Vec<Vec<Download>>) -> (Tab, Workspace, Arc<Mutex<Vec<String>>>) {
    let (page, asked) = Scripted::new(true);
    *page.downloads.lock().unwrap() = [vec![before], after].concat();
    let files = Workspace::open(folder.0.join("chat"));
    let mut tab = tab_on(page);
    tab.work_with(files.clone());
    (tab, files, asked)
}

/// What a look at the page says of downloads.
fn told(tab: &mut Tab) -> Vec<String> {
    tab.observe(false).unwrap().notes.into_iter().filter(|note| note.contains("ownload")).collect()
}

#[test]
fn what_a_click_downloads_is_among_the_files_at_the_next_look_and_told_once() {
    let folder = Folder::new("click");
    let old = folder.came("1", "old.txt", "from another day");
    let new = folder.came("2", "prices.csv", "item,price\nlamp,12\n");
    let coming = entry("2", "prices.csv", Fetched::Coming(Some(40)));
    let (mut tab, files, _) = with_downloads(&folder, vec![old.clone()], vec![vec![old.clone(), coming], vec![old, new]]);
    let said = told(&mut tab);
    let kept = files.find("prices.csv").expect("kept");
    assert_eq!((files.files().len(), kept.origin, kept.note.as_str()), (1, Origin::Saved, "from https://files.example/prices.csv"), "the old one is not the run's");
    assert_eq!(said, [format!("Downloaded, and among FILES now: {}", kept.line())]);
    assert!(told(&mut tab).is_empty(), "told once");
}

#[test]
fn a_download_that_takes_long_or_fails_is_said_so() {
    let folder = Folder::new("long");
    let coming = |part| vec![entry("2", "film.mp4", Fetched::Coming(Some(part)))];
    let (mut tab, files, _) = with_downloads(&folder, Vec::new(), vec![coming(3)]);
    let began = Instant::now();
    let said = told(&mut tab);
    assert!(said[0].contains("\"film.mp4\" is still downloading, 3% of it there"), "{said:?}");
    // The look after it does not wait for the same file again.
    let waited = began.elapsed();
    let again = Instant::now();
    assert_eq!(told(&mut tab).len(), 1);
    assert!(again.elapsed() < waited / 2, "{waited:?}, then {:?}", again.elapsed());
    assert!(files.is_empty());

    let failed = entry("3", "notes.txt", Fetched::Not("the site stopped sending it".into()));
    let (mut tab, files, _) = with_downloads(&folder, Vec::new(), vec![vec![failed]]);
    assert_eq!(told(&mut tab), ["The download of \"notes.txt\" did not come: the site stopped sending it"]);
    assert!(files.is_empty() && told(&mut tab).is_empty());
}

#[test]
fn a_download_the_browser_holds_is_said_once_and_comes_when_the_person_keeps_it() {
    let folder = Folder::new("held");
    let held = || vec![entry("3", "setup.pkg", Fetched::Held("a program can harm the computer".into()))];
    let kept = folder.came("3", "setup.pkg", "a program");
    let (mut tab, files, _) = with_downloads(&folder, Vec::new(), vec![held(), held(), vec![kept]]);
    assert_eq!(told(&mut tab), ["The browser holds the download of \"setup.pkg\" until the person keeps it (a program can harm the computer): once they do, it comes among FILES"]);
    assert!(told(&mut tab).is_empty() && files.is_empty(), "said once");
    assert!(told(&mut tab)[0].starts_with("Downloaded, and among FILES now: setup.pkg"));

    // Asked for, it is not waited for either.
    let (mut tab, _, _) = with_downloads(&folder, Vec::new(), vec![vec![], vec![], held()]);
    tab.observe(false).unwrap();
    let result = act(&mut tab, vec![Kind::Download { url: "https://files.example/setup.pkg".into() }]).remove(0);
    assert!(!result.ok && result.error.contains("until the person keeps it"), "{} {}", result.detail, result.error);
}

#[test]
fn a_file_asked_for_by_its_address_or_its_link_is_waited_for() {
    let folder = Folder::new("asked");
    let file = folder.came("7", "terms.pdf", "%PDF-1.7 the terms");
    let coming = entry("7", "terms.pdf", Fetched::Coming(None));
    let (mut tab, files, asked) = with_downloads(&folder, Vec::new(), vec![vec![], vec![], vec![coming], vec![file]]);
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![Kind::Download { url: "https://files.example/terms.pdf?v=2".into() }]);
    assert!(results[0].ok, "{}", results[0].error);
    assert_eq!(results[0].detail, format!("kept among FILES: {}", files.find("terms.pdf").unwrap().line()));
    assert!(asked.lock().unwrap().contains(&"download https://files.example/terms.pdf?v=2".to_string()));
    assert!(told(&mut tab).is_empty(), "the look does not tell it again");

    // By the link that leads to it, whose address the page gives; a control that leads nowhere is not one.
    for (href, says) in [(json!("https://files.example/b.csv"), "still downloading"), (json!(null), "that leads to no file")] {
        let (mut page, asked) = Scripted::new(true);
        page.answers = vec![("read", json!({"text": "Prices", "href": href}))];
        *page.downloads.lock().unwrap() = vec![vec![], vec![], vec![], vec![folder.came("9", "b.csv", "a,b")]];
        let mut tab = tab_on(page);
        tab.work_with(Workspace::open(folder.0.join(if href.is_null() { "none" } else { "link" })));
        tab.observe(false).unwrap();
        let mut link = Action::new("a1", Kind::Download { url: String::new() });
        link.target = Some(Target { id: 4, role: "link".into(), name: "Prices".into(), ..Default::default() });
        let result = tab.act(&[link]).unwrap().remove(0);
        if href.is_null() {
            assert!(!result.ok && result.error.contains(says), "{}", result.error);
        } else {
            assert!(result.ok && result.detail.contains("b.csv"), "{} {}", result.detail, result.error);
            assert!(asked.lock().unwrap().contains(&"download https://files.example/b.csv".to_string()));
        }
    }
}

#[test]
fn a_run_with_no_folder_downloads_nothing() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![Kind::Download { url: "https://files.example/a.pdf".into() }]);
    assert_eq!(results[0].error, "this run has no folder to keep files in");
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("download")));
}
