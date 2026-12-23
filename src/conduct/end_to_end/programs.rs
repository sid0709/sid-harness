//! Programs the run writes, from the request to the answer: offered where the platform runs them, carried out on the chat's
//! files with nobody asked, in a scheduled run too, and ended with the run.

use std::{
    fs,
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};

use serde_json::json;

use super::{Lines, Platform, RunBrowser, RunHost, Scripted, begin, conduct};
use crate::{
    conduct::{
        conduct_unattended,
        options::{Limits, Unattended},
        prepare_folder,
    },
    mission::Told,
    resource::ResourceStatus,
    work::{End, Offers, Origin, Program, Ran, Workshop},
};

/// The scripted platform with something that runs programs: it adds up the numbers in the file a program names.
struct WithPrograms {
    platform: Platform,
    shop: Arc<Adds>,
}

#[derive(Default)]
struct Adds {
    /// The programs it ran, and how long the last of them could take.
    ran: Mutex<Vec<String>>,
    wait: Mutex<Duration>,
    /// Whether a program goes on until it is ended.
    endless: bool,
}

impl Workshop for Adds {
    fn offers(&self) -> Offers {
        Offers { python: Some("Python 3.0 with nothing else".into()), ..Offers::default() }
    }
    fn run(&self, program: &Program<'_>) -> Result<Ran, String> {
        self.ran.lock().unwrap().push(program.source.to_owned());
        *self.wait.lock().unwrap() = program.wait;
        if self.endless {
            while !program.stopped.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
            return Ok(Ran { said: String::new(), end: End::Stopped });
        }
        let Ok(rows) = fs::read_to_string(program.folder.join(program.source)) else {
            return Ok(Ran { said: format!("FileNotFoundError: {}", program.source), end: End::Failed });
        };
        let sum: u32 = rows.lines().filter_map(|row| row.rsplit(',').next()?.parse::<u32>().ok()).sum();
        fs::write(program.folder.join("sum.txt"), sum.to_string()).unwrap();
        Ok(Ran { said: format!("the sum is {sum}\n"), end: End::Done })
    }
}

impl RunHost for WithPrograms {
    fn page_in_view(&self) -> Option<(String, String)> {
        None
    }
    fn browser(&self, tabs: bool, read_only: bool) -> Box<dyn RunBrowser> {
        self.platform.browser(tabs, read_only)
    }
    fn on_sites(&self, _: &[String], _: &str) -> bool {
        true
    }
    fn workshop(&self) -> Option<Arc<dyn Workshop>> {
        Some(self.shop.clone())
    }
}

/// A reply that has these programs run.
fn programs(programs: &[&str]) -> String {
    let tools: Vec<_> = programs.iter().map(|program| json!({"id": "python", "argumentsJson": json!({"code": program}).to_string()})).collect();
    json!({"status": "working", "message": "Adding them up.", "actions": [], "tool": null, "tools": tools}).to_string()
}

fn given(lines: &mut Lines, seen: super::Seen, shop: Adds) -> Arc<Adds> {
    let shop = Arc::new(shop);
    lines.host = Box::new(WithPrograms { platform: Platform(seen), shop: shop.clone() });
    shop
}

#[test]
fn a_program_works_on_the_files_of_the_chat_and_nobody_is_asked() {
    let clients = Scripted::new("work", "{}", &Arc::default());
    let (before, shown) = (clients.before.clone(), clients.shown.clone());
    let (job, mut lines, seen, _commands, runs) = begin("programs", "What do they cost together?", clients);
    let shop = given(&mut lines, seen.clone(), Adds::default());
    let files = runs.with_extension("files");
    let chat = job.chat.clone();
    chat.keep_files_in(&files);
    chat.workspace().unwrap().write("costs.csv", b"tea,3\nbread,4\n", Origin::Given, "").unwrap();
    // The same program twice, and nothing told of that: it changes the files, so it may do another thing the second time.
    before.lock().unwrap().extend([programs(&["costs.csv", "none.csv"]), programs(&["costs.csv"]), programs(&["costs.csv"])]);
    conduct(job, &lines).expect("the answer");

    let shown = shown.lock().unwrap();
    assert!(shown[1].contains("Connected tool \"Python\" returned data.") && shown[1].contains("It printed:\nthe sum is 7"), "{}", shown[1]);
    assert!(shown[1].contains("Your program ended with an error.") && shown[1].contains("FileNotFoundError: none.csv"), "{}", shown[1]);
    assert!(shown[1].contains("- sum.txt — text, 1 bytes, made in this chat\n"), "the file it made is among FILES: {}", shown[1]);
    assert!(!shown[3].contains("with these same arguments"), "{}", shown[3]);
    assert_eq!(*shop.ran.lock().unwrap(), ["costs.csv", "none.csv", "costs.csv", "costs.csv"]);
    let told = seen.told.lock().unwrap();
    assert!(!told.iter().any(|said| matches!(said, Told::Question(_))), "{told:#?}");
    assert!(told.iter().any(|said| matches!(said, Told::Resources(events) if events.iter().any(|event| event.title == "Python" && event.status == ResourceStatus::Succeeded))), "{told:#?}");
    assert!(told.iter().any(|said| matches!(said, Told::File(file) if file.name == "sum.txt")), "the person gets the file: {told:#?}");
    let _ = (fs::remove_dir_all(runs), fs::remove_dir_all(files));
}

#[test]
fn a_platform_that_runs_no_programs_offers_none() {
    let clients = Scripted::new("work", "{}", &Arc::default());
    let (before, shown) = (clients.before.clone(), clients.shown.clone());
    let (job, lines, _seen, _commands, runs) = begin("no-programs", "What do they cost together?", clients);
    before.lock().unwrap().push_back(programs(&["costs.csv"]));
    conduct(job, &lines).expect("the answer");
    assert!(shown.lock().unwrap()[1].contains("Tool request rejected. Pick a catalog ID"));
    let _ = fs::remove_dir_all(runs);
}

#[test]
fn a_scheduled_run_has_them_too() {
    let clients = Scripted::new("work", "{}", &Arc::default());
    let (before, shown) = (clients.before.clone(), clients.shown.clone());
    let (mut job, mut lines, seen, _commands, runs) = begin("scheduled-programs", "Read the opening hours and add up the costs", clients);
    let shop = given(&mut lines, seen, Adds::default());
    job.options.unattended = Some(Unattended { sites: vec!["library.example".into()], limits: Limits { minutes: 1, ..Limits::default() }, start_page: None });
    before.lock().unwrap().push_back(programs(&["costs.csv"]));
    let folder = prepare_folder(&runs, &job.goal).unwrap();
    let kept = folder.0.clone();
    conduct_unattended(job, folder, &lines).expect("the answer");
    assert!(crate::meter::spent(&kept).is_some_and(|spent| spent.cost > 0.), "what it cost is kept in its folder, as of any run");
    assert!(shown.lock().unwrap()[1].contains("Connected tool \"Python\" returned data."), "{}", shown.lock().unwrap()[1]);
    assert_eq!(shop.ran.lock().unwrap().len(), 1);
    assert!(*shop.wait.lock().unwrap() < Duration::from_secs(60), "nobody is there to stop it when the run's time is over");
    let _ = fs::remove_dir_all(runs);
}

#[test]
fn a_program_ends_with_the_run_the_person_stops() {
    let clients = Scripted::new("work", "{}", &Arc::default());
    clients.before.lock().unwrap().push_back(programs(&["endless"]));
    let (job, mut lines, seen, _commands, runs) = begin("stopped-program", "Add them up", clients);
    let shop = given(&mut lines, seen, Adds { endless: true, ..Adds::default() });
    let cancelled = lines.cancelled.clone();
    let stops = std::thread::spawn({
        let shop = shop.clone();
        move || {
            while shop.ran.lock().unwrap().is_empty() {
                std::thread::sleep(Duration::from_millis(5));
            }
            cancelled.store(true, Ordering::Release);
        }
    });
    assert_eq!(conduct(job, &lines), Err("Stopped.".to_owned()));
    stops.join().unwrap();
    let _ = fs::remove_dir_all(runs);
}
