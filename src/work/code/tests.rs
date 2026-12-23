use std::{fs, sync::atomic::Ordering};

use serde_json::json;

use super::*;
use crate::work::Offers;

/// A platform whose programs are what a test says they do.
struct Shop<F>(F);

impl<F: Fn(&Program<'_>) -> Result<Ran, String> + Send + Sync> Workshop for Shop<F> {
    fn offers(&self) -> Offers {
        Offers { python: Some("Python 3.0".into()), ..Offers::default() }
    }
    fn run(&self, program: &Program<'_>) -> Result<Ran, String> {
        (self.0)(program)
    }
}

struct Chat {
    _folder: tempfile::TempDir,
    files: Workspace,
    stopped: Arc<AtomicBool>,
    last: Mutex<String>,
}

impl Chat {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        Self { files: Workspace::open(folder.path().join("files")), _folder: folder, stopped: Arc::default(), last: Mutex::default() }
    }

    fn call(&self, arguments: Value, does: impl Fn(&Program<'_>) -> Result<Ran, String> + Send + Sync) -> String {
        Code { workspace: &self.files, shop: &Shop(does), stopped: &self.stopped, until: None, last: &self.last }.call(&arguments)
    }

    /// The program that is run for a call; none when the call is not carried out.
    fn runs(&self, arguments: Value) -> Result<String, String> {
        let ran = Mutex::new(None);
        let answer = self.call(arguments, |program| {
            *ran.lock().unwrap() = Some(program.source.to_owned());
            Ok(said("", End::Done))
        });
        ran.into_inner().unwrap().ok_or(answer)
    }
}

fn said(said: &str, end: End) -> Ran {
    Ran { said: said.into(), end }
}

#[test]
fn the_answer_says_how_it_ended_what_became_of_the_files_and_what_it_printed() {
    let chat = Chat::new();
    chat.files.write("sales.csv", b"a,1\nb,2\n", Origin::Given, "").unwrap();
    chat.files.write("old.txt", b"old", Origin::Made, "").unwrap();
    let answer = chat.call(json!({"code": "…"}), |program| {
        assert_eq!(fs::read_to_string(program.folder.join("sales.csv")).unwrap(), "a,1\nb,2\n");
        fs::write(program.folder.join("total.txt"), "3").unwrap();
        fs::write(program.folder.join("sales.csv"), "a,1\n").unwrap();
        fs::remove_file(program.folder.join("old.txt")).unwrap();
        Ok(said("3\n", End::Done))
    });
    assert_eq!(
        answer,
        "Your program ran to its end.\n\
         It made or changed:\n\
         - sales (2).csv — CSV table, 4 bytes, made in this chat: from sales.csv (in place of sales.csv, which stays as it came)\n\
         - total.txt — text, 1 bytes, made in this chat\n\
         It took away: old.txt.\n\
         It printed:\n3"
    );
    assert_eq!(fs::read_to_string(chat.files.path("sales.csv").unwrap()).unwrap(), "a,1\nb,2\n");
    assert_eq!(chat.call(json!({"code": "pass"}), |_| Ok(said("\n", End::Done))), "Your program ran to its end.\nIt printed nothing.");
    assert_eq!(
        chat.call(json!({"code": "1/0"}), |_| Ok(said("Traceback\nZeroDivisionError: division by zero\n", End::Failed))),
        "Your program ended with an error. To mend it, send only \"old\" and \"new\".\nIt printed:\nTraceback\nZeroDivisionError: division by zero"
    );
    assert_eq!(chat.call(json!({"code": "1"}), |_| Err("Python is gone.".into())), "Not done: Python is gone.");
    // What it did not have, and what came out otherwise than it did it.
    fs::remove_file(chat.files.path("total.txt").unwrap()).unwrap();
    let answer = chat.call(json!({"code": "…"}), |program| {
        fs::remove_file(program.folder.join("sales.csv")).unwrap();
        Ok(said("", End::Done))
    });
    assert!(answer.starts_with("Your program ran to its end.\nIt did not have these files, which could not be copied for it: total.txt (") && answer.ends_with("\nStill there, for what was not made in this chat stays as it came: sales.csv.\nIt printed nothing."), "{answer}");
    // One of several parts knows its files by its folder's name, which its program does not find.
    let [part]: [Workspace; 1] = chat.files.parts(&["North"]).try_into().unwrap();
    let shop = Shop(|_: &Program<'_>| Ok(said("No such file", End::Failed)));
    let answer = Code { workspace: &part, shop: &shop, stopped: &chat.stopped, until: None, last: &chat.last }.call(&json!({"code": "1/0"}));
    assert!(answer.contains("and \"new\". It finds your own files without \"North/\" before their names.\n"), "{answer}");
}

#[test]
fn a_program_that_was_ended_says_so_and_what_it_had_made_is_kept() {
    let chat = Chat::new();
    let answer = chat.call(json!({"code": "…", "seconds": 2.5}), |program| {
        assert_eq!(program.wait, Duration::from_millis(2_500));
        fs::write(program.folder.join("half.txt"), "half").unwrap();
        Ok(said("row 1", End::TimedOut))
    });
    assert!(answer.starts_with("Your program was ended after 2.5 seconds, its time: give it more \"seconds\", or less to do, and what it was making may be unfinished."), "{answer}");
    assert!(answer.contains("- half.txt — ") && answer.ends_with("It printed:\nrow 1"), "{answer}");
    // What stops the run is what the program is given to stop it by.
    let answer = chat.call(json!({"code": "…"}), |program| {
        chat.stopped.store(true, Ordering::Release);
        assert!(program.stopped.load(Ordering::Acquire));
        Ok(said("", End::Stopped))
    });
    assert_eq!(answer, "The person stopped the run, and your program with it.\nIt printed nothing.");
}

#[test]
fn a_program_takes_no_longer_than_the_run_has() {
    let chat = Chat::new();
    let called = |until: Duration, seconds: f64| {
        let given = Mutex::new(Duration::ZERO);
        let shop = Shop(|program: &Program<'_>| {
            *given.lock().unwrap() = program.wait;
            std::thread::sleep(program.wait.min(Duration::from_millis(40)));
            Ok(said("", End::TimedOut))
        });
        let answer = Code { workspace: &chat.files, shop: &shop, stopped: &chat.stopped, until: Some(Instant::now() + until), last: &chat.last }.call(&json!({"code": "…", "seconds": seconds}));
        (given.into_inner().unwrap(), answer)
    };
    let (given, answer) = called(Duration::from_millis(30), 3_600.);
    assert!(given <= Duration::from_millis(30), "{given:?}");
    assert!(answer.contains("all that this run had left"), "{answer}");
    let (given, answer) = called(Duration::from_secs(600), 0.01);
    assert_eq!(given, Duration::from_millis(10), "what the call says, when the run has that long");
    assert!(answer.contains("give it more \"seconds\""), "{answer}");
}

#[test]
fn a_long_output_is_given_by_its_beginning_and_its_end_and_kept_whole() {
    let chat = Chat::new();
    let long: String = (0..4_000).map(|number| format!("줄 {number}\n")).collect();
    let answer = chat.call(json!({"code": "…"}), |_| Ok(said(&long, End::Done)));
    let whole = long.trim_end().chars().count();
    assert!(answer.contains(&format!("It printed {whole} characters. These are the first 8000 and the last 8000; the whole is printed.txt, which the files tool reads on, from: 8000.\n줄 0\n줄 1\n")), "{}", &answer[..400]);
    assert!(answer.contains(&format!("\n[… {} characters left out here …]\n", whole - 16_000)) && answer.ends_with("\n줄 3999"));
    assert!(answer.chars().count() < 16_500);
    assert_eq!(fs::read_to_string(chat.files.path("printed.txt").unwrap()).unwrap(), long.trim_end());
    // The next one is kept beside it.
    let answer = chat.call(json!({"code": "…"}), |_| Ok(said(&long, End::Done)));
    assert!(answer.contains("the whole is printed (2).txt"));
    let short = "x".repeat(PART);
    assert!(chat.call(json!({"code": "…"}), |_| Ok(said(&short, End::Done))).ends_with(&short), "what is not long is given whole");
}

#[test]
fn many_files_are_told_by_the_first_of_them() {
    let chat = Chat::new();
    let answer = chat.call(json!({"code": "…"}), |program| {
        (0..45).for_each(|number| fs::write(program.folder.join(format!("{number:02}.txt")), "x").unwrap());
        Ok(said("", End::Done))
    });
    assert!(answer.contains("- 39.txt") && !answer.contains("- 40.txt") && answer.contains("\n- and 5 more, which the files tool lists\n"), "{answer}");
    assert_eq!(chat.files.files().len(), 45);
}

#[test]
fn a_program_is_one_of_the_chats_files_when_the_call_names_it() {
    let chat = Chat::new();
    chat.files.write("tools/clean.py", b"\xEF\xBB\xBFprint('clean')\n", Origin::Made, "").unwrap();
    for call in [json!({"file": "clean.py"}), json!({"file": "tools/clean.py", "code": ""}), json!({"code": "clean.py"}), json!({"name": "clean"})] {
        assert_eq!(chat.runs(call.clone()).as_deref(), Ok("print('clean')\n"), "{call}");
    }
    assert_eq!(chat.runs(json!({"file": "other.py"})).unwrap_err(), "Not done: there is no one file \"other.py\" among the files of this chat; give the program itself as \"code\".");
    assert_eq!(chat.runs(json!({"code": "other.py"})).as_deref(), Ok("other.py"), "no file, and so a program");
    assert!(chat.runs(json!({"seconds": 5})).unwrap_err().starts_with("Not done: give the program as \"code\""));
}

#[test]
fn the_last_program_runs_again_with_a_part_of_it_changed() {
    let chat = Chat::new();
    let mend = |old: &str, new: &str| chat.runs(json!({"old": old, "new": new}));
    assert!(mend("a", "b").unwrap_err().contains("no program has run yet"));
    chat.runs(json!({"code": "total = 0\ntotal += 1\nprint(totl)"})).unwrap();
    assert_eq!(mend("print(totl)", "print(total)").as_deref(), Ok("total = 0\ntotal += 1\nprint(total)"));
    assert!(mend("print(totl)", "x").unwrap_err().contains("does not stand in the last program"), "the changed one is the last one now");
    assert!(mend("total", "x").unwrap_err().contains("3 times"));
    assert!(mend("", "x").unwrap_err().starts_with("Not done: \"\" does not stand"));
    assert_eq!(chat.runs(json!({"old": "total += 1\n"})).as_deref(), Ok("total = 0\nprint(total)"), "nothing in its place takes it out");
}

#[test]
fn how_long_it_may_take_is_for_the_call_to_say() {
    for (call, seconds) in [
        (json!({}), 120.),
        (json!({"seconds": 1800}), 1800.),
        (json!({"seconds": "45"}), 45.),
        (json!({"timeout": 0.5}), 0.5),
        (json!({"seconds": 0}), 120.),
        (json!({"seconds": -3}), 120.),
        (json!({"seconds": "soon"}), 120.),
    ] {
        assert_eq!(wait(&call), Duration::from_secs_f64(seconds), "{call}");
    }
    assert_eq!(wait(&json!({"seconds": 1e300})), Duration::MAX, "there is no most");
}

#[test]
fn what_was_printed_is_read_as_a_screen_shows_it() {
    assert_eq!(on_screen("a\r\nb\r\n"), "a\nb");
    assert_eq!(on_screen(" 1%\r 50%\r100%\ndone\n\n"), "100%\ndone");
    assert_eq!(on_screen("\u{1b}[1mbold\u{0}\tend"), "[1mbold\tend");
    assert_eq!(on_screen(" \n"), "");
    assert_eq!(on_screen("  indented"), "  indented");
}

#[test]
fn the_tool_says_what_runs_its_programs() {
    let tool = tool("Python 3.9.6 with numpy 2.0.2");
    assert_eq!((tool.id.as_str(), tool.title.as_str()), (TOOL_ID, "Python"));
    assert!(tool.description.ends_with("It is Python 3.9.6 with numpy 2.0.2."));
    assert!(tool.description.contains("(120 when left out)"));
    assert!(tool.description.chars().count() < 1_500, "it is read at every step: {}", tool.description.chars().count());
    assert!(super::super::own(&tool) && super::super::abilities(std::slice::from_ref(&tool)).starts_with("- It writes programs"));
}
