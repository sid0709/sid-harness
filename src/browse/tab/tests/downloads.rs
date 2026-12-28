//! The files a page gives: what comes is kept among the files of the chat and told once, what was there before the run is left,
//! and a file the run asks for is waited for.

use std::path::PathBuf;

use super::*;
use crate::{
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
fn a_file_asked_for_is_waited_for() {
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
}

#[test]
fn a_run_with_no_folder_downloads_nothing() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![Kind::Download { url: "https://files.example/a.pdf".into() }]);
    assert_eq!(results[0].error, "this run has no folder to keep files in");
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("download")));

    // What a click brings is not told of either: it is in the browser's own folder, as before.
    let folder = Folder::new("nowhere");
    let (page, _) = Scripted::new(true);
    *page.downloads.lock().unwrap() = vec![vec![], vec![folder.came("1", "list.txt", "Pier 2")]];
    assert!(told(&mut tab_on(page)).is_empty());
}

/// The file at an address, asked for by the run.
fn fetched(tab: &mut Tab, url: &str) -> ActionResult {
    act(tab, vec![Kind::Download { url: url.into() }]).remove(0)
}

#[test]
fn a_file_asked_for_is_told_from_those_that_are_there() {
    let folder = Folder::new("other");
    let (old, new) = (folder.came("1", "old.txt", "from another day"), folder.came("2", "terms.txt", "the terms"));
    let (mut tab, files, asked) = with_downloads(&folder, vec![old.clone()], vec![vec![old.clone()], vec![old.clone()], vec![old, new]]);
    tab.observe(false).unwrap();
    let result = fetched(&mut tab, "https://files.example/terms.txt");
    assert!(result.ok && result.detail.contains("terms.txt"), "{result:?}");
    assert_eq!(files.files().len(), 1);

    let result = fetched(&mut tab, "about:blank");
    assert_eq!(result.error, "a file is downloaded from an HTTP or HTTPS address");
    assert_eq!(asked.lock().unwrap().iter().filter(|ask| ask.starts_with("download")).count(), 1, "the browser is asked for no such address");
}

#[test]
fn one_that_is_long_in_coming_goes_on_beside_the_run_and_one_that_never_begins_is_said_so() {
    let folder = Folder::new("beside");
    let coming = vec![entry("4", "film.mp4", Fetched::Coming(Some(60)))];
    let mut lists = vec![vec![], vec![]];
    lists.extend(vec![coming; 60]);
    let (mut tab, files, _) = with_downloads(&folder, Vec::new(), lists);
    tab.observe(false).unwrap();
    let began = Instant::now();
    let result = fetched(&mut tab, "https://files.example/film.mp4");
    assert!(result.ok && result.detail.starts_with("\"film.mp4\" is still downloading, 60% of it there"), "{result:?}");
    assert!(began.elapsed() >= WAITED, "it was waited for: {:?}", began.elapsed());
    // The look after it has no need to wait for it once more.
    let again = Instant::now();
    assert_eq!(told(&mut tab).len(), 1);
    assert!(again.elapsed() < WAITED, "{:?}", again.elapsed());
    assert!(files.is_empty());

    let (mut tab, _, _) = with_downloads(&folder, Vec::new(), vec![vec![]]);
    tab.observe(false).unwrap();
    let began = Instant::now();
    let result = fetched(&mut tab, "https://files.example/sign-in");
    assert!(!result.ok && result.error.starts_with("the browser began no download of https://files.example/sign-in: "), "{result:?}");
    assert!(began.elapsed() >= Duration::from_millis(300), "it had time to begin: {:?}", began.elapsed());
}

/// The time a file asked for is given to be whole, in the tests.
const WAITED: Duration = Duration::from_millis(600);

/// A skill hands its site a file of the chat, by the name the run knows it by, and keeps what the site gave among them.
#[test]
fn a_skill_is_lent_a_file_of_the_chat_and_keeps_what_its_site_gave() {
    use crate::{browse::SkillRequest, repl::SessionPort};
    let folder = Folder::new("lent");
    let (tab, files, _) = with_downloads(&folder, vec![], vec![]);
    files.write("sheets/prices.csv", b"item,price\n", Origin::Made, "").unwrap();
    let mut port = super::super::session::Signed(&tab);
    let ask = |name: &str, most: u64| SkillRequest::File { name: name.into(), most };
    let lent = port.native(&ask("chat-file:sheets/prices.csv", 100)).unwrap();
    assert_eq!((lent["name"].as_str(), lent["media"].as_str(), lent["bytes"].as_u64(), lent["data"].as_str()), (Some("prices.csv"), Some("text/csv"), Some(11), Some("aXRlbSxwcmljZQo=")));
    assert!(!lent.to_string().contains("sid-downloads"), "where it is on the disk is not said");
    let gone = port.native(&ask("guests.csv", 100)).unwrap_err();
    assert!(gone.contains("The files: sheets/prices.csv"), "{gone}");
    assert!(port.native(&ask("prices.csv", 5)).unwrap_err().contains("too large"));
    let kept = port.native(&SkillRequest::Keep { name: "answer.txt".into(), bytes: b"yes".to_vec(), note: "from a mail".into() }).unwrap();
    assert_eq!(kept["name"], "answer.txt");
    let kept = files.find("answer.txt").unwrap();
    assert_eq!((kept.origin, kept.note.as_str()), (Origin::Saved, "from a mail"));
}

/// A skill has the browser download a file that its site gives to no page, and the look after it does not tell of it again.
#[test]
fn a_skill_has_a_file_downloaded_into_the_chat() {
    use crate::{browse::SkillRequest, repl::SessionPort};
    let folder = Folder::new("skill");
    let file = folder.came("7", "plan.pdf", "%PDF-1.7 the plan");
    let (mut tab, files, asked) = with_downloads(&folder, Vec::new(), vec![vec![], vec![], vec![file.clone()], vec![file]]);
    tab.observe(false).unwrap();
    let kept = super::super::session::Signed(&tab).native(&SkillRequest::Download { url: "https://files.example/plan.pdf".into() }).unwrap();
    assert_eq!((kept["name"].as_str(), kept["bytes"].as_u64()), (Some("plan.pdf"), Some(17)));
    assert!(files.find("plan.pdf").is_some() && asked.lock().unwrap().iter().any(|call| call.contains("plan.pdf")));
    assert!(told(&mut tab).is_empty(), "it is known already");
}

/// A script makes a file, has it made into another and hands it on, all in one go, with the calls of the files tool written any way.
#[test]
fn a_script_makes_a_file_of_the_chat_and_has_it_made_into_another() {
    use crate::repl::{Script, run_script};
    let folder = Folder::new("made");
    let (tab, files, _) = with_downloads(&folder, vec![], vec![]);
    let run = |source: &str| run_script(&Script { source: source.into(), ..Script::default() }, &mut super::super::session::Signed(&tab));
    let said = run("await files.write({ file: 'costs.csv', text: 'Item,Price\\nTea,4.5\\nTotal,=SUM(B2:B2)', note: 'the costs' }); const made = await files.convert('costs.csv', 'costs.xlsx'); return [made, await files.read('costs.xlsx'), await files.list()];").unwrap();
    assert!(said.contains("with 1 formula") && said.contains("3: Total | 4.5") && said.contains("costs.csv"), "{said}");
    assert_eq!((files.find("costs.csv").unwrap().note.as_str(), files.find("costs.xlsx").is_some()), ("the costs", true));
    let said = run("await files({ do: 'write', file: 'a.md', text: '# Tea\\n\\n## Kinds\\n- green' }); return [await files({ do: 'convert', file: 'a.md', to: 'a.pptx' }), Object.keys(files).length];").unwrap();
    assert!(said.contains("a.pptx — PowerPoint file") && said.contains(",7]"), "{said}");
    assert!(run("return await files({ file: 'a.md' });").unwrap_err().contains("is one of read"));
    let error = run("return await files.convert({ file: 'costs.xlsx', to: 'costs.pdf' });").unwrap_err();
    assert!(error.contains("files.convert: This device cannot do that"), "{error}");
    assert!(run("return await files.read('gone.txt');").unwrap_err().contains("The files: "));
}
