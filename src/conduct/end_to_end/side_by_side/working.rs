//! The parts at work: how many at once, what each knows and keeps, how each ends, and what the run that gave them out hears.

use std::{
    thread,
    time::{Duration, Instant},
};

use super::*;
use crate::work::{End, Offers, Origin, Program, Ran};

#[test]
fn parts_are_worked_on_side_by_side_and_the_run_answers_from_what_came_of_them() {
    let order = json!({"title": "Sunday hours", "together": "Ask whether the shop is open on Sunday.", "parts": parts(&["Baker", "Florist", "Grocer"]), "tell": ["open"], "done_when": "the shop answered"});
    let show = Show::new("side-by-side", carries(3), &[order], |part, turn| {
        thread::sleep(Duration::from_millis(40));
        if turn == 0 { WAITS.into() } else { done(&format!("{part} It says so on its page.\nopen: yes")) }
    });
    let played = show.play();
    assert!(played.answer.as_ref().is_ok_and(|answer| answer.contains("9:00")), "{:?}", played.answer);
    assert_eq!(played.tabs.peak.load(Ordering::SeqCst), 3, "all three were at work at once");
    let table = played.table(0);
    assert!(table.contains("Of 3 parts, 3 are done") && table.contains("| Baker | done, not all of it confirmed | yes | Baker/notes.txt |"), "{table}");
    assert_eq!(played.states(), [PieceState::Done; 3]);

    // Each knows the whole and its own part, and none gives out parts of its own.
    let (part, first) = &played.parts[0];
    assert!(part.starts_with("Ask "), "{part}");
    assert!(first.contains("Ask each shop whether it is open on Sunday") && first.contains("Ask whether the shop is open on Sunday."), "{first}");
    assert!(first.contains("\nopen: ...") && !first.contains("\"workers\""), "{first}");
    assert!(played.shown[0].contains("workers") || played.shown.len() > 1, "the lead has the tool");

    // What each wrote stands in a folder of its own, and the person hears of every file.
    let files = played.chat.workspace().unwrap();
    let mut names: Vec<String> = files.files().iter().map(|file| file.name.clone()).collect();
    names.sort();
    assert_eq!(names, ["Baker/notes.txt", "Florist/notes.txt", "Grocer/notes.txt", "Sunday hours.csv"]);
    let rows = std::fs::read_to_string(files.path("Sunday hours.csv").unwrap()).unwrap();
    assert!(rows.contains("https://baker.example/") && rows.contains("the shop answered"), "the page each ended on, and what is not confirmed: {rows}");
    // The run may tell of a file that was told of while the parts were at work: the mission keeps it once.
    let told: std::collections::BTreeSet<&str> = played.told.iter().filter_map(|told| if let Told::File(file) = told { Some(file.name.as_str()) } else { None }).collect();
    assert_eq!(told.len(), 4, "{told:?}");
    // Their tabs are closed, and which run each was is kept beside the runs.
    let mut over = played.tabs.over.lock().unwrap().clone();
    over.sort_unstable();
    assert_eq!(over, [(1, false), (2, false), (3, false)]);
    let kept: Vec<Value> = serde_json::from_slice(&std::fs::read(played.folder().join("workers.json")).unwrap()).unwrap();
    assert_eq!(kept.len(), 3);
    assert!(kept.iter().all(|run| run["state"] == "done" && played.folder().join(run["run"].as_str().unwrap()).is_dir()), "{kept:?}");
}

/// A program that puts its own words over the letter it finds, and says what the letter was.
struct Writes;

impl Workshop for Writes {
    fn offers(&self) -> Offers {
        Offers { python: Some("Python 3".into()), ..Offers::default() }
    }
    fn run(&self, program: &Program<'_>) -> Result<Ran, String> {
        let letter = program.folder.join("letter.txt");
        let before = std::fs::read_to_string(&letter).expect("the letter for all, or its own");
        std::fs::write(&letter, program.source).unwrap();
        Ok(Ran { said: format!("It was: {before}"), end: End::Done })
    }
}

#[test]
fn the_programs_of_the_parts_do_not_meet() {
    let show = Show::reading("side-programs", carries(2), &[json!({"parts": parts(&["Baker", "Florist"])})], |part, turn, told| {
        let program = json!({"code": format!("{part} {turn}")}).to_string();
        match turn {
            0 | 1 => json!({"status": "working", "message": "Writing it.", "actions": [], "tool": null, "tools": [{"id": "python", "argumentsJson": program}]}).to_string(),
            // The second found what the first had left, and not what the other part's had.
            _ if told.contains("It was: Dear shop") && told.contains(&format!("It was: {part} 0")) => done("Written."),
            _ => done("The letter was not there."),
        }
    });
    let show = show.with_programs(Arc::new(Writes));
    show.chat.workspace().unwrap().write("letter.txt", b"Dear shop", Origin::Made, "").unwrap();
    let played = show.play();
    assert!(played.table(0).matches("Written.").count() == 2, "{}", played.table(0));
    let files = played.chat.workspace().unwrap();
    let kept = |name: &str| std::fs::read_to_string(files.folder().join(name)).unwrap();
    assert_eq!([kept("letter.txt"), kept("Baker/letter.txt"), kept("Florist/letter.txt")], ["Dear shop", "Ask Baker. 1", "Ask Florist. 1"]);
}

#[test]
fn no_more_are_at_work_than_the_device_carries_and_the_rest_follow() {
    let titles = ["A", "B", "C", "D", "E", "F", "G"];
    let show = Show::new("side-many", carries(2), &[json!({"parts": parts(&titles)})], |_, _| {
        thread::sleep(Duration::from_millis(15));
        done("Open.")
    });
    let played = show.play();
    assert_eq!(played.tabs.peak.load(Ordering::SeqCst), 2);
    assert_eq!(played.states(), [PieceState::Done; 7]);
    assert!(played.table(0).contains("Of 7 parts, 7 are done"), "{}", played.table(0));
}

#[test]
fn parts_of_one_site_take_turns_with_those_of_others() {
    let on = |title: &str, site: &str| json!({"title": title, "task": format!("Ask {title}."), "url": format!("https://{site}.example/{title}")});
    let order = json!({"parts": [on("one", "north"), on("two", "north"), on("three", "south"), on("four", "north")]});
    let show = Show::new("side-sites", carries(2), &[order], |_, _| {
        thread::sleep(Duration::from_millis(30));
        done("Open.")
    });
    let played = show.play();
    let begun: Vec<u32> = played.tabs.begun.lock().unwrap().iter().map(|(piece, _)| *piece).collect();
    let mut first = begun[..2].to_vec();
    first.sort_unstable();
    assert_eq!(first, [1, 3], "the second at work is of another site: {begun:?}");
    assert_eq!(played.states(), [PieceState::Done; 4]);
}

#[test]
fn a_part_that_fails_or_breaks_off_stops_no_other() {
    let show = Show::new("side-fails", Set { broken: vec!["https://b.example/"], ..carries(4) }, &[json!({"parts": parts(&["A", "B", "C", "Fault"])})], |part, _| match part {
        "Ask C." => r#"{"status":"stuck","message":"The shop shows no hours.","actions":[]}"#.into(),
        _ => done("Open."),
    });
    let played = show.play();
    assert_eq!(played.states(), [PieceState::Done, PieceState::Failed, PieceState::Failed, PieceState::Failed]);
    let table = played.table(0);
    assert!(table.contains("Of 4 parts, 1 is done"), "{table}");
    assert!(table.contains("the site did not answer") && table.contains("The shop shows no hours.") && table.contains("a fault in Sid itself"), "{table}");
    assert!(played.answer.is_ok(), "{:?}", played.answer);
}

#[test]
fn when_all_fail_no_more_are_begun_and_the_run_hears_why() {
    let titles = ["A", "B", "C", "D", "E", "F"];
    let show = Show::new("side-all-fail", carries(1), &[json!({"parts": parts(&titles)})], |_, _| r#"{"status":"stuck","message":"Nothing here opens.","actions":[]}"#.into());
    let played = show.play();
    use PieceState::{Failed, Left};
    assert_eq!(played.states(), [Failed, Failed, Failed, Left, Left, Left]);
    assert!(played.table(0).contains("No more parts were begun: the last 3 that ended were not done."), "{}", played.table(0));
}

#[test]
fn enough_done_leaves_the_rest() {
    let titles = ["A", "B", "C", "D", "E"];
    let show = Show::new("side-enough", carries(3), &[json!({"parts": parts(&titles), "enough": 2})], |_, _| {
        thread::sleep(Duration::from_millis(10));
        done("Open.")
    });
    let played = show.play();
    use PieceState::{Done, Left};
    assert_eq!(played.states(), [Done, Done, Left, Left, Left], "no more are at work at once than are still wanted");
    assert_eq!(played.tabs.peak.load(Ordering::SeqCst), 2);
}

#[test]
fn with_no_tab_to_open_the_run_is_told_and_goes_on_alone() {
    let show = Show::new("side-no-tabs", Set { most: 0, ..carries(3) }, &[json!({"parts": parts(&["A", "B"])})], |_, _| done("Open."));
    let played = show.play();
    assert_eq!(played.states(), [PieceState::Left; 2]);
    assert!(played.table(0).contains("No more parts were begun: no more tabs can be opened now."), "{}", played.table(0));
    assert!(played.answer.is_ok());
}

#[test]
fn fewer_tabs_than_the_device_carries_are_made_do_with() {
    let show = Show::new("side-few-tabs", Set { most: 1, ..carries(3) }, &[json!({"parts": parts(&["A", "B", "C"])})], |_, _| done("Open."));
    let played = show.play();
    assert_eq!(played.states(), [PieceState::Done; 3]);
    assert_eq!(played.tabs.peak.load(Ordering::SeqCst), 1);
}

#[test]
fn an_order_that_cannot_be_read_does_nothing_and_says_what_is_missing() {
    let show = Show::new("side-unread", carries(3), &[json!({"parts": parts(&["A"])}), json!({"parts": parts(&["A", "B"])})], |_, _| done("Open."));
    let played = show.play();
    assert!(played.table(0).contains("Not done: "), "{}", played.table(0));
    assert!(played.table(1).contains("Of 2 parts, 2 are done"), "{}", played.table(1));
    assert_eq!(played.tabs.over.lock().unwrap().len(), 2);
}

#[test]
fn a_platform_with_no_tabs_to_spare_and_a_run_that_is_followed_have_no_such_tool() {
    let offered = |show: Show| show.play().shown.len();
    // Asked for all the same, the call is turned down, and the run goes on without it.
    let nowhere = Show::new("side-none", carries(0), &[json!({"parts": parts(&["A", "B"])})], |_, _| done("Open."));
    assert!(offered(nowhere) >= 1);
    let mut steps = Show::new("side-steps", carries(3), &[], |_, _| done("Open."));
    let options = &mut steps.job.options;
    assert!(crate::conduct::workers::offered(options, 3));
    options.steps = true;
    assert!(!crate::conduct::workers::offered(options, 3), "one who follows each step is asked before each");
    options.decides = true;
    assert!(crate::conduct::workers::offered(options, 3), "handing the decisions over comes first");
    options.read_only = true;
    assert!(!crate::conduct::workers::offered(options, 3));
    options.read_only = false;
    assert!(!crate::conduct::workers::offered(options, 0));
    options.unattended = Some(crate::conduct::options::Unattended { sites: Vec::new(), limits: Default::default(), start_page: None });
    assert!(!crate::conduct::workers::offered(options, 3), "nobody is there for what the parts of a scheduled run would ask");
}

/// Ten parts take little longer than one of them does: none waits for the model, the page or the record of another. Each needs seven
/// answers here, and each answer takes the same time. `-- --nocapture` prints both times.
#[test]
fn ten_parts_take_little_longer_than_one() {
    const ANSWER: Duration = Duration::from_millis(40);
    let took = |at_once: usize| {
        let titles = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"];
        let show = Show::new(&format!("side-time-{at_once}"), carries(at_once), &[json!({"parts": parts(&titles)})], |_, turn| {
            thread::sleep(ANSWER);
            if turn < 5 { json!({"status": "working", "message": format!("Reading {turn}."), "actions": [{"kind": "wait", "ms": 100 + turn}]}).to_string() } else { done("Open.") }
        });
        let began = Instant::now();
        let played = show.play();
        let took = began.elapsed();
        assert_eq!((played.states(), played.parts.len()), (vec![PieceState::Done; 10], 70));
        took
    };
    let (one, ten) = (took(1), took(10));
    println!("ten parts of seven answers each, {ANSWER:?} an answer: one after the other {one:?}, side by side {ten:?}");
    assert!(one > ten * 4, "one after the other {one:?}, side by side {ten:?}");
}
