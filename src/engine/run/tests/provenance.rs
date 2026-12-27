use super::*;

#[test]
fn a_note_says_to_look_at_a_control_the_map_cannot_read_when_it_comes_into_view_and_after_the_run_acts_on_one() {
    use crate::page::{PageMap, PageNode};
    struct Seeing(std::sync::Arc<std::sync::Mutex<Vec<(usize, String)>>>);
    impl Model for Seeing {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            let last = request.messages.last().unwrap();
            self.0.lock().unwrap().push((last.images.len(), last.text.clone()));
            Ok(ModelResponse { content: r#"{"status":"working","message":"Filling.","actions":[{"kind":"click","target":2,"label":null}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "seeing"
        }
    }
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let agent = Agent::new(Config { max_stale: 100, repeat_stop: 0, repeat_warn: 0, ..Config::default() }, Box::new(Seeing(calls.clone())));
    let mut task = Task::new("fill the form");
    task.mode = crate::task::Mode::Hybrid;
    let id = agent.start(task, Profile::default());
    let node = |id: u32, role: &str, name: &str, opaque: bool| PageNode { id, role: role.into(), name: name.into(), opaque, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
    let page = |readable_only: bool| {
        let mut nodes = vec![node(1, "heading", "Work Experience", false), node(3, "textbox", "Job Title", false), node(4, "textbox", "Company", false), node(5, "button", "Save", false), node(6, "button", "Back", false), node(7, "checkbox", "Current", false)];
        if !readable_only {
            nodes.insert(1, node(2, "clickable", "", true));
        }
        PageMap { nodes }
    };
    let look_with = |page: PageMap, results: Vec<ActionResult>| {
        let mut obs = look();
        obs.page = Some(page);
        obs.results = results;
        obs
    };
    let says = |at: usize| calls.lock().unwrap()[at].1.contains("since the map cannot read [2]");
    // A page the map reads wholly: the picture comes, with nothing to look at closely.
    agent.step(&id, look_with(page(true), Vec::new())).unwrap();
    assert_eq!(calls.lock().unwrap()[0].0, 1);
    assert!(!says(0));
    // An unreadable control comes into view: the note says which to look at.
    agent.step(&id, look_with(page(false), vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }])).unwrap();
    assert_eq!(calls.lock().unwrap()[1].0, 1);
    assert!(says(1), "{}", calls.lock().unwrap()[1].1);
    // The look after that, with nothing done to it, says nothing of it; one after the run clicked it does.
    agent.step(&id, look_with(page(false), Vec::new())).unwrap();
    assert_eq!(calls.lock().unwrap()[2].0, 1);
    assert!(!says(2));
    agent.step(&id, look_with(page(false), vec![ActionResult { id: "s3a1".into(), ok: true, ..Default::default() }])).unwrap();
    assert_eq!(calls.lock().unwrap()[3].0, 1);
    assert!(says(3));
}

fn hours_page() -> crate::page::PageMap {
    use crate::page::{PageMap, PageNode};
    let node = |id: u32, role: &str, name: &str, y: f64| PageNode { id, role: role.into(), name: name.into(), x: 10.0, y, w: 60.0, h: 10.0, ..Default::default() };
    PageMap {
        nodes: vec![
            node(1, "heading", "Opening hours by branch", 20.0),
            node(2, "rowheader", "Monday to Friday (all branches*)", 900.0),
            node(3, "cell", "9:00 to 20:00", 900.0),
            node(4, "cell", "10:00 to 16:00", 900.0),
        ],
    }
}

fn hours_draft() -> Draft {
    Draft {
        answer: "From Monday to Friday, the main branch opens 9:00 to 20:00 and the others 10:00 to 16:00.".into(),
        url: "https://library.example/visit/hours.html".into(),
        title: "Opening hours".into(),
        source: vec!["Monday to Friday (all branches*)".into(), "9:00 to 20:00".into(), "10:00 to 16:00".into()],
        usage: Usage::default(),
    }
}

#[test]
fn a_draft_the_page_holds_ends_the_run_with_no_model_call() {
    let (model, seen) = crate::testing::Replying::new(r#"{"status":"working","message":"","actions":[]}"#);
    let agent = Agent::new(Config::default(), model).with_decider(crate::testing::Sure::of(&[("s0", 0.95), ("s1", 0.95), ("s2", 0.95), ("covers", 0.95)]));
    let mut task = Task::new("Find the opening hours of the town library");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    obs.url = "https://library.example/visit/hours.html#weekdays".into();
    obs.title = "Opening hours | Town library".into();
    obs.page = Some(hours_page());
    let step = agent.check_draft(&id, &obs, &hours_draft(), true).unwrap().expect("the page holds the draft");
    assert_eq!(step.status, Status::Done);
    assert_eq!(step.answer.as_deref(), Some(hours_draft().answer.as_str()));
    assert_eq!(step.message, "Checked on the page: Opening hours | Town library");
    // The first line is below the 60 px view: it is scrolled to, a third of the way down.
    assert!(matches!(step.actions[0].kind, Kind::Scroll { to: Some(to), .. } if to == 880.0), "{:?}", step.actions);
    let report = step.report.unwrap();
    assert_eq!(report.source, vec!["[2] Monday to Friday (all branches*)", "[3] 9:00 to 20:00", "[4] 10:00 to 16:00"]);
    assert_eq!(report.learned, vec!["The page that answered \"Find the opening hours of the town library\" is https://library.example/visit/hours.html"]);
    assert!(seen.lock().unwrap().is_empty(), "no call to the driving model");
    assert!(matches!(agent.step(&id, look()), Err(StepError::SessionOver)));
}

#[test]
fn a_draft_the_page_does_not_hold_is_a_lead_for_the_model() {
    let (model, seen) = crate::testing::Replying::new(r#"{"status":"working","message":"","actions":[]}"#);
    // The decision model bears the lines out, and says they do not carry all the answer states.
    let agent = Agent::new(Config::default(), model).with_decider(crate::testing::Sure::of(&[("s0", 0.95), ("s1", 0.95), ("s2", 0.95), ("covers", 0.05)]));
    let mut task = Task::new("Find the opening hours of the town library");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    obs.page = Some(hours_page());
    let mut draft = hours_draft();
    draft.answer.push_str(" A visit may last 32 minutes at most.");
    // Not the last try: nothing is told yet.
    assert!(agent.check_draft(&id, &obs, &draft, false).unwrap().is_none());
    assert!(agent.check_draft(&id, &obs, &draft, true).unwrap().is_none());
    let step = agent.step(&id, obs).unwrap();
    assert_eq!(step.status, Status::Working);
    let told = seen.lock().unwrap();
    assert_eq!(told[0].matches("a web search drafted an answer").count(), 1, "{}", told[0]);
    assert!(told[0].contains("the lines found do not carry all that the answer states"), "{}", told[0]);
    drop(told);
    // A run whose model sees only pictures checks the draft in the map the app sends with the look.
    let (model, _) = crate::testing::Replying::new(r#"{"status":"working","message":"","actions":[]}"#);
    let agent = Agent::new(Config::default(), model).with_decider(crate::testing::Sure::of(&[("s0", 0.95), ("s1", 0.95), ("s2", 0.95), ("covers", 0.95)]));
    let pictures = agent.start(Task::new("Find the opening hours"), Profile::default());
    let mut obs = look();
    obs.page = Some(hours_page());
    assert!(agent.check_draft(&pictures, &obs, &hours_draft(), true).unwrap().is_some());
    // A look that came with no map has nothing to check a draft in.
    let blind = agent.start(Task::new("Find the opening hours"), Profile::default());
    assert!(agent.check_draft(&blind, &look(), &hours_draft(), true).unwrap().is_none());
}

#[test]
fn a_yes_picked_on_a_card_is_words_and_no_leave_for_something_else_that_is_asked() {
    let agent = Agent::new(Config::default(), Box::new(Fixed(r#"{"status":"working","message":"","actions":[]}"#))).with_decider(crate::testing::Chooses::of("yes"));
    let id = agent.start(Task::new("send the form"), Profile::default());
    agent.session(&id).unwrap().lock().unwrap().questions.push(Question { id: "q1".into(), text: "May the run send?".into(), allows: Some(Irreversible::Send), ..Default::default() });
    agent.say_beside(&id, " Yes ").unwrap();
    let session = agent.session(&id).unwrap();
    let s = session.lock().unwrap();
    assert_eq!((s.task.allowance(Irreversible::Send), s.questions[0].answer.as_deref()), (Allowance::Ask, None));
    assert_eq!(s.inbox, vec!["Yes"]);
}

#[test]
fn a_plain_yes_or_no_typed_while_leave_is_asked_answers_it_as_the_decision_model_reads_it() {
    let agent = Agent::new(Config::default(), Box::new(Fixed(r#"{"status":"working","message":"","actions":[]}"#))).with_decider(crate::testing::Chooses::of("yes"));
    let id = agent.start(Task::new("send the form"), Profile::default());
    // No question open: a message like any other.
    agent.say(&id, "yes").unwrap();
    {
        let session = agent.session(&id).unwrap();
        let mut s = session.lock().unwrap();
        assert_eq!(s.inbox, vec!["yes"]);
        s.inbox.clear();
        s.questions.push(Question { id: "q1".into(), text: "May the run send?".into(), allows: Some(Irreversible::Send), ..Default::default() });
    }
    // Words in any language: the decision model reads them, and no word is matched here.
    agent.say(&id, "Oui").unwrap();
    {
        let session = agent.session(&id).unwrap();
        let s = session.lock().unwrap();
        assert_eq!(s.task.allowance(Irreversible::Send), Allowance::Auto);
        assert_eq!(s.questions[0].answer.as_deref(), Some("Oui"), "the answer in the person's words");
        assert!(s.inbox[0].starts_with("The person allows you to send"), "{:?}", s.inbox);
    }
    // A no is a no, and what the decision model reads as anything else is a message: the question stays open.
    let agent = Agent::new(Config::default(), Box::new(Fixed(r#"{"status":"working","message":"","actions":[]}"#))).with_decider(crate::testing::Chooses::of("no"));
    let id = agent.start(Task::new("send the form"), Profile::default());
    agent.session(&id).unwrap().lock().unwrap().questions.push(Question { id: "q1".into(), text: "May the run send?".into(), allows: Some(Irreversible::Send), ..Default::default() });
    agent.say(&id, "Non").unwrap();
    assert_eq!(agent.session(&id).unwrap().lock().unwrap().task.allowance(Irreversible::Send), Allowance::Never);
    let agent = Agent::new(Config::default(), Box::new(Fixed(r#"{"status":"working","message":"","actions":[]}"#))).with_decider(crate::testing::Chooses::of("other"));
    let id = agent.start(Task::new("send the form"), Profile::default());
    agent.session(&id).unwrap().lock().unwrap().questions.push(Question { id: "q1".into(), text: "May the run send?".into(), allows: Some(Irreversible::Send), ..Default::default() });
    agent.say(&id, "yes, but use the other address").unwrap();
    let session = agent.session(&id).unwrap();
    let s = session.lock().unwrap();
    assert!(s.questions[0].answer.is_none(), "a reply that is more than a yes or a no does not settle the leave");
    assert_eq!(s.inbox, vec!["yes, but use the other address"]);
    // With no decision model wired in, a reply is a message and leave is never taken for one that was not read.
    drop(s);
    let agent = Agent::new(Config::default(), Box::new(Fixed(r#"{"status":"working","message":"","actions":[]}"#)));
    let id = agent.start(Task::new("send the form"), Profile::default());
    agent.session(&id).unwrap().lock().unwrap().questions.push(Question { id: "q1".into(), text: "May the run send?".into(), allows: Some(Irreversible::Send), ..Default::default() });
    agent.say(&id, "yes").unwrap();
    assert_ne!(agent.session(&id).unwrap().lock().unwrap().task.allowance(Irreversible::Send), Allowance::Auto);
    // The person's decision as the app typed it, with the Allow button, is taken as it is.
    agent.answer_decided(&id, "q1", "yes", Some(true)).unwrap();
    assert_eq!(agent.session(&id).unwrap().lock().unwrap().task.allowance(Irreversible::Send), Allowance::Auto);
}

#[test]
fn an_answer_read_on_a_page_read_out_of_sight_leaves_that_page_open() {
    use crate::observe::ReadPage;
    use crate::page::{PageMap, PageNode};
    let reply = r#"{"status":"done","message":"Found it.","answer":"The new wing opens on 4 May.","source":[{"node":null,"text":"The new wing opens on 4 May."}],"actions":[]}"#;
    let (model, seen) = crate::testing::Replying::new(reply);
    let agent = Agent::new(Config::default(), model);
    let mut task = Task::new("Find when the new wing of the museum opens");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    obs.url = "https://museum.example/news".into();
    obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "Results".into(), w: 10.0, h: 10.0, ..Default::default() }] });
    let article = PageMap { nodes: vec![PageNode { id: 7, role: "text".into(), name: "The new wing opens on 4 May.".into(), w: 10.0, h: 10.0, ..Default::default() }] };
    obs.pages_read = vec![
        ReadPage { extracted: String::new(), asked: "https://museum.example/news/1".into(), url: "https://museum.example/news/1".into(), title: "New wing".into(), page: Some(article), text: String::new(), note: String::new() },
        ReadPage { extracted: String::new(), asked: "https://museum.example/news/2".into(), url: "https://museum.example/news/2".into(), title: String::new(), page: None, text: String::new(), note: "the page did not open in time".into() },
    ];
    let step = agent.step(&id, obs).unwrap();
    assert_eq!(step.status, Status::Done);
    // The page the answer was read on is opened, to be left open for the person.
    assert_eq!(step.actions.len(), 1);
    assert_eq!(step.actions[0].kind, Kind::Navigate { url: "https://museum.example/news/1".into() });
    assert_eq!(step.report.unwrap().source, vec!["The new wing opens on 4 May. (read from https://museum.example/news/1)"]);
    let told = seen.lock().unwrap();
    assert!(told[0].contains("PAGES READ OUT OF SIGHT"), "{}", told[0]);
    assert!(told[0].contains("== New wing (https://museum.example/news/1)\n\"The new wing opens on 4 May.\""), "{}", told[0]);
    assert!(told[0].contains("== https://museum.example/news/2 could not be read: the page did not open in time"), "{}", told[0]);
}

/// A map is sent whole with the step it was made for and never again: the history keeps the
/// results, the notes and the model's reply, and the prompt stops growing by a page a step.
#[test]
fn a_map_is_sent_once_and_the_history_stays_small() {
    use crate::page::{PageMap, PageNode};
    use std::sync::{Arc, Mutex};
    struct Capture(Arc<Mutex<Vec<Vec<String>>>>);
    impl Model for Capture {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            self.0.lock().unwrap().push(request.messages.iter().map(|m| m.text.clone()).collect());
            Ok(ModelResponse { content: r#"{"status":"working","message":"Reading.","actions":[{"kind":"wait","ms":100}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "capture"
        }
    }
    let seen = Arc::new(Mutex::new(Vec::new()));
    let dir = std::env::temp_dir().join(format!("harness-maps-{}", std::process::id()));
    let agent = Agent::new(Config { max_stale: 100, history_tokens: 12_000, ..Config::default() }, Box::new(Capture(seen.clone()))).with_trace_dir(&dir);
    let mut task = Task::new("read the long page");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let page = |step: u32| PageMap {
        nodes: (1..=120).map(|i| PageNode { id: i, role: "text".into(), name: format!("Line {i} of the page at step {step}, with some words to make it long"), x: 10.0, y: 10.0 * i as f64, w: 300.0, h: 8.0, ..Default::default() }).collect(),
    };
    for step in 1..=14 {
        let mut obs = look();
        obs.page = Some(page(step));
        assert_eq!(agent.step(&id, obs).unwrap().status, Status::Working);
    }
    let calls = seen.lock().unwrap();
    let last = calls.last().unwrap();
    for step in 1..=13 {
        assert!(!last.iter().any(|text| text.contains(&format!("at step {step},"))), "the map of step {step} is replayed");
    }
    assert_eq!(last.iter().filter(|text| text.contains("at step 14,")).count(), 1, "the current map, once");
    assert_eq!(last.iter().filter(|text| text.contains("The map of the page (")).count(), 1, "a step that is over is told without the line of its map");
    // What the history cost: far below fourteen maps (about 12 KB of map each).
    let sent: usize = last.iter().map(|text| text.len()).sum();
    assert!(sent < 60_000, "the last request is {sent} characters");
    let timeline = std::fs::read_to_string(dir.join(&id).join("timeline.txt")).unwrap();
    let folds = timeline.lines().filter(|line| line.contains(" folded=")).count();
    assert!(folds <= 1, "{folds} folds in 14 steps:\n{timeline}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A question comes again on page six that was answered on page one, after the history has
/// folded the early steps away: the table of what the run filled in is the model's memory of
/// it, shown at every look and kept out of the history.
#[test]
fn what_was_filled_in_is_told_at_every_look_and_not_kept_in_the_history() {
    let reply = r#"{"status":"working","message":"Filling.","actions":[{"kind":"click","x":10,"y":20,"label":"Expected salary"},{"kind":"type","text":"85000"}]}"#;
    let (model, calls) = crate::testing::Recording::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("apply"), Profile::default());
    let mut obs = look();
    obs.title = "Application, page 1".into();
    agent.step(&id, obs).unwrap();
    let mut obs = look();
    obs.title = "Application, page 1".into();
    obs.results = vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }, ActionResult { id: "s1a2".into(), ok: true, ..Default::default() }];
    agent.step(&id, obs).unwrap();
    let mut obs = look();
    obs.title = "Application, page 1".into();
    obs.results = vec![ActionResult { id: "s2a1".into(), ok: true, ..Default::default() }, ActionResult { id: "s2a2".into(), ok: false, error: "no focus".into(), unreached: true, ..Default::default() }];
    agent.step(&id, obs).unwrap();
    let calls = calls.lock().unwrap();
    let told = |call: usize| calls[call].last().unwrap().text.clone();
    assert!(!told(0).contains("What you have filled in so far"), "nothing is filled in at the first look");
    assert!(told(1).contains("What you have filled in so far") && told(1).contains("On \"Application, page 1\":\n- Expected salary: 85000\n"), "{}", told(1));
    // The same field filled again is one entry; a fill that reached no control adds nothing.
    assert_eq!(told(2).matches("- Expected salary: 85000").count(), 1, "{}", told(2));
    // What the history holds of the earlier looks has no table.
    let history: Vec<&String> = calls[2][1..calls[2].len() - 1].iter().map(|message| &message.text).collect();
    assert!(history.iter().all(|text| !text.contains("What you have filled in so far")), "{history:?}");
    let session = agent.session(&id).unwrap();
    let s = session.lock().unwrap();
    assert_eq!(s.ledger.len(), 1);
    assert_eq!(s.fill_pending.len(), 1, "only the third plan's fill waits for its action to be reported");
}
