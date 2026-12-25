//! The changes of a mission applied to its snapshot, as the app's agent panel showed a run.

use super::{Script, choice, decision, detail, plain};
use crate::learn::Proposal;
use crate::milestones::Milestones;
use crate::run::Choice;
use crate::task::{By, Milestone};
use crate::work::{Handed, Unfit, WorkFile, Workspace, named};
use crate::mission::{
    AskId, AskKind, AskState, Change, Crew, DraftNote, DraftState, Ending, How, Line, MadeFile, MissionEvent, MissionSnapshot,
    OfferId, OfferState, Piece, PieceId, PieceState, RunState, Source,
};

fn ask(leg: u32, id: &str) -> AskId {
    AskId { leg, id: id.into() }
}

#[test]
fn a_request_begins_a_run_and_its_answer_ends_it_with_how_long_it_took() {
    let mut script = Script::new();
    script.begun("Find the opening hours").change(Change::Step { text: "Opening the library's site".into() });
    script.change(Change::Finished {
        answered: true,
        text: "It opens at 9.".into(),
        sources: vec![Source { label: "Library".into(), url: "https://library.example/hours".into() }],
    });
    let mission = &script.mission;
    assert_eq!(mission.title, "Find the opening hours");
    assert_eq!(mission.leg, 1);
    assert_eq!(mission.run, RunState::Idle);
    assert_eq!(mission.ended, Some(Ending { how: How::Done, text: "It opens at 9.".into() }));
    assert_eq!(mission.lines.len(), 5);
    assert_eq!(mission.lines[0], Line::Person { text: "Find the opening hours".into() });
    assert_eq!(mission.lines[2], Line::Sid { text: "It opens at 9.".into() });
    assert!(matches!(mission.lines[3], Line::Sources { .. }));
    assert_eq!(mission.lines[4], Line::Took { millis: 2_000, how: How::Done });
}

#[test]
fn a_run_with_no_plan_does_not_show_the_plan_of_the_run_before() {
    let plan = Milestones::of(&[Milestone { title: "Find the form".into(), done_when: "The form is open".into(), by: By::Browser }]);
    let mut script = Script::new();
    script.begun("Renew the card").change(Change::Plan { plan: plan.clone() });
    script.change(Change::Finished { answered: true, text: "It is renewed.".into(), sources: Vec::new() });
    assert_eq!(script.mission.plan, Some(plan), "the plan stands after its run");
    script.begun("Thanks, until when?");
    assert_eq!(script.mission.plan, None);
}

#[test]
fn a_change_numbered_at_or_below_the_last_one_changes_nothing() {
    let mut mission = MissionSnapshot::default();
    let event = |seq| MissionEvent { seq, at_ms: 0, change: Change::Step { text: format!("step {seq}") } };
    assert!(mission.apply(&event(2)));
    let after = mission.clone();
    assert!(!mission.apply(&event(2)));
    assert!(!mission.apply(&event(1)));
    assert_eq!(mission, after);
}

#[test]
fn the_same_line_of_work_twice_in_a_row_shows_once() {
    let mut script = Script::new();
    script.begun("Read the page");
    for _ in 0..2 {
        script.change(Change::Step { text: "Reading".into() });
    }
    script.change(Change::Step { text: "Scrolling".into() }).change(Change::Step { text: "Reading".into() });
    let steps = script.mission.lines.iter().filter(|line| matches!(line, Line::Step { .. })).count();
    assert_eq!(steps, 3);
}

#[test]
fn a_plain_question_closes_with_its_run_and_a_question_for_a_detail_stays_open() {
    let mut script = Script::new();
    script.begun("Book a table").asked(plain("q1", "Which day?")).asked(detail("q2", "Mobile phone number", false));
    script.asked(plain("q1", "Which day?"));
    assert_eq!(script.mission.asks.len(), 2, "a question asked again by its run is not asked twice");
    assert_eq!(script.mission.asks[1].kind, AskKind::Detail { about: "Mobile phone number".into(), private: false });
    script.change(Change::Finished { answered: false, text: "The page did not load.".into(), sources: Vec::new() });
    assert_eq!(script.mission.asks[0].state, AskState::Closed);
    assert_eq!(script.mission.asks[1].state, AskState::Open);
    assert_eq!(script.mission.ended.as_ref().map(|ended| ended.how), Some(How::Failed));
    // The next run numbers its questions anew.
    script.begun("Try again").asked(plain("q1", "Which day?"));
    assert_eq!(script.mission.asks[2].id, ask(2, "q1"));
}

#[test]
fn a_wait_for_an_answer_or_for_the_person_s_hand_ends_when_the_person_says_something() {
    let mut script = Script::new();
    script.begun("Pay the bill").asked(detail("q1", "Customer number", false));
    script.change(Change::Awaiting { ask: ask(1, "q1") });
    assert_eq!(script.mission.run, RunState::Awaiting { ask: ask(1, "q1") });
    assert!(script.mission.asks[0].waited);
    script.change(Change::Answered { ask: ask(1, "q1"), said: "Customer number: 42".into(), card: "Kept".into() });
    assert_eq!(script.mission.run, RunState::Working);
    assert_eq!(script.mission.asks[0].state, AskState::Answered { card: "Kept".into() });
    script.change(Change::Handoff { message: "Please solve the check on the page.".into() });
    assert_eq!(script.mission.run, RunState::Handoff { message: "Please solve the check on the page.".into() });
    assert_eq!(script.mission.lines.last(), Some(&Line::Sid { text: "Please solve the check on the page.".into() }));
    script.change(Change::Said { text: "Done".into() });
    assert_eq!(script.mission.run, RunState::Working);
    script.change(Change::Handoff { message: String::new() }).change(Change::Resumed);
    assert_eq!(script.mission.run, RunState::Working);
}

#[test]
fn an_answer_to_a_question_no_longer_open_changes_nothing() {
    let mut script = Script::new();
    script.begun("Book a table").asked(plain("q1", "Which day?"));
    script.change(Change::Answered { ask: ask(1, "q1"), said: "Friday".into(), card: "Friday".into() });
    let lines = script.mission.lines.len();
    script.change(Change::Answered { ask: ask(1, "q1"), said: "Saturday".into(), card: "Saturday".into() });
    script.change(Change::Answered { ask: ask(1, "q9"), said: "Sunday".into(), card: "Sunday".into() });
    assert_eq!(script.mission.lines.len(), lines);
    assert_eq!(script.mission.asks[0].state, AskState::Answered { card: "Friday".into() });
}

#[test]
fn a_finish_while_waiting_ends_the_wait() {
    let mut script = Script::new();
    script.begun("Renew the book").asked(decision("q1")).change(Change::Awaiting { ask: ask(1, "q1") });
    script.change(Change::Finished { answered: false, text: "No answer came in time.".into(), sources: Vec::new() });
    assert_eq!(script.mission.run, RunState::Idle);
    assert_eq!(script.mission.asks[0].state, AskState::Closed);
}

#[test]
fn a_yes_or_no_card_takes_the_place_of_its_plain_question() {
    let mut script = Script::new();
    script.begun("Order the gift").asked(plain("q1", "Is it for you?")).asked(plain("q2", "Which colour?"));
    script.change(Change::Fact { question: "Is it for you?".into() });
    assert_eq!(script.mission.asks[0].state, AskState::Closed);
    assert_eq!(script.mission.asks[1].state, AskState::Open);
    assert_eq!(script.mission.facts.len(), 1);
    script.change(Change::FactAnswered { question: "Is it for you?".into(), yes: false, saved: "Kept".into() });
    assert_eq!(script.mission.facts[0].answered, Some(false));
    assert_eq!(script.mission.facts[0].saved, "Kept");
}

#[test]
fn a_draft_the_page_confirmed_takes_the_run_s_answer() {
    let mut script = Script::new();
    script.begun("When does the museum close?");
    script.change(Change::Draft { note: DraftNote::Writing { answer: "At 6".into() } });
    script.change(Change::Draft {
        note: DraftNote::Checking { answer: "At 6 pm".into(), url: "https://museum.example".into(), title: "Museum".into() },
    });
    let drafts = |script: &Script| script.mission.lines.iter().filter(|line| matches!(line, Line::Draft { .. })).count();
    assert_eq!(drafts(&script), 1, "the draft is written over as it comes");
    script.change(Change::Draft { note: DraftNote::Settled { checked: true } });
    script.change(Change::Finished { answered: true, text: "It closes at 6 pm.".into(), sources: Vec::new() });
    let Line::Draft { draft } = &script.mission.lines[1] else { panic!("the draft keeps its place") };
    assert_eq!(draft.answer, "It closes at 6 pm.");
    assert_eq!(draft.state, DraftState::Confirmed);
    assert!(!script.mission.lines.iter().any(|line| matches!(line, Line::Sid { .. })), "the answer is not told twice");
}

#[test]
fn a_withdrawn_draft_goes_and_one_still_being_checked_stops_with_the_run() {
    let mut script = Script::new();
    script.begun("Who wrote it?");
    script.change(Change::Draft { note: DraftNote::Writing { answer: "Maybe".into() } });
    script.change(Change::Draft { note: DraftNote::Withdrawn });
    assert_eq!(script.mission.lines.len(), 1);
    script.change(Change::Draft { note: DraftNote::Writing { answer: "Someone".into() } });
    script.change(Change::Stopped { message: "Stopped.".into() });
    let Line::Draft { draft } = &script.mission.lines[1] else { panic!("the draft stays") };
    assert_eq!(draft.state, DraftState::Stopped);
    assert_eq!(script.mission.ended.as_ref().map(|ended| ended.how), Some(How::Stopped));
}

#[test]
fn a_stop_or_a_finish_with_no_run_going_on_changes_nothing() {
    let mut script = Script::new();
    script.change(Change::Stopped { message: "Stopped.".into() });
    script.change(Change::Finished { answered: true, text: "Late".into(), sources: Vec::new() });
    assert!(script.mission.lines.is_empty());
    assert_eq!(script.mission.ended, None);
}

#[test]
fn offers_are_numbered_by_their_run_and_kept_once() {
    let mut script = Script::new();
    let offer = |id: &str| Proposal { id: id.into(), kind: "answer".into(), title: "Shoe size".into(), text: "42".into() };
    script.begun("Buy shoes").change(Change::Offered { proposals: vec![offer("p1")] });
    script.begun("Buy socks").change(Change::Offered { proposals: vec![offer("p1")] });
    assert_eq!(script.mission.offers.len(), 2);
    let first = OfferId { leg: 1, id: "p1".into() };
    script.change(Change::Kept { offer: first.clone(), kept: true });
    script.change(Change::Kept { offer: first, kept: false });
    assert_eq!(script.mission.offers[0].state, OfferState::Kept);
    assert_eq!(script.mission.offers[1].state, OfferState::Open);
}

#[test]
fn the_title_is_the_first_request_in_one_line() {
    let mut script = Script::new();
    script.begun(&format!("Plan\n a trip   to {}", "x".repeat(200)));
    assert!(script.mission.title.starts_with("Plan a trip to x"));
    assert_eq!(script.mission.title.chars().count(), 101);
    assert!(script.mission.title.ends_with('…'));
    script.begun("Something else");
    assert!(script.mission.title.starts_with("Plan"), "the title stays the first request's");
}

#[test]
fn a_snapshot_and_its_changes_come_back_the_same_from_json() {
    let mut script = Script::new();
    script.begun("Book a table").asked(detail("q1", "Mobile phone number", true));
    script.change(Change::Draft { note: DraftNote::Writing { answer: "Soon".into() } });
    let json = serde_json::to_string(&script.mission).expect("the snapshot is written");
    let back: MissionSnapshot = serde_json::from_str(&json).expect("and read back");
    assert_eq!(back, script.mission);
    let event = MissionEvent { seq: 7, at_ms: 9, change: Change::Awaiting { ask: ask(1, "q1") } };
    let json = serde_json::to_string(&event).expect("a change is written");
    assert!(json.contains("\"kind\":\"awaiting\""));
    assert_eq!(serde_json::from_str::<MissionEvent>(&json).expect("and read back"), event);
}

/// A question's answers, the one recommended and why are kept with the mission; one kept before 2026-12-15, with its
/// answers as plain strings, still reads.
#[test]
fn a_question_s_answers_are_kept_and_an_older_mission_s_plain_answers_still_read() {
    let mut script = Script::new();
    script.begun("Book the dentist").asked(choice("q1"));
    let json = serde_json::to_string(&script.mission).unwrap();
    let kept: MissionSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(kept, script.mission);
    let question = &kept.asks[0].question;
    assert_eq!(question.recommended().map(|choice| choice.label.as_str()), Some("Tue 9:30"));
    assert_eq!(question.options[0].detail, "The first morning slot");
    assert_eq!(question.why, "Tuesday is the earliest morning slot.");
    assert_eq!(kept.asks[0].kind, AskKind::Reply);
    let older = r#"{"seq":2,"atMs":5,"change":{"kind":"asked","question":{"id":"q1","text":"Which colour?","options":["Blue","Red"]}}}"#;
    let event: MissionEvent = serde_json::from_str(older).unwrap();
    let Change::Asked { question } = event.change else { panic!("an ask") };
    assert_eq!(question.options, vec![Choice::new("Blue"), Choice::new("Red")]);
    assert!(question.recommended().is_none() && question.why.is_empty());
}

#[test]
fn a_file_made_anew_in_the_same_run_stands_where_it_stood() {
    let file = |bytes: u64| MadeFile { name: "plan.pdf".into(), path: "/c/plan.pdf".into(), bytes, ..MadeFile::default() };
    let shown = |script: &Script| -> Vec<u64> {
        script.mission.lines.iter().filter_map(|line| if let Line::File { file } = line { Some(file.bytes) } else { None }).collect()
    };
    let mut script = Script::new();
    script.begun("Write the plan").change(Change::File { file: file(1) });
    script.change(Change::Step { text: "Reading it back".into() });
    script.change(Change::File { file: file(2) });
    assert_eq!(shown(&script), [2], "one line for one file, as it is now");
    script.change(Change::Finished { answered: true, text: "Written.".into(), sources: Vec::new() });
    script.begun("Make it shorter").change(Change::File { file: file(3) });
    assert_eq!(shown(&script), [2, 3], "a later run shows the file it made in its own place");
}

#[test]
fn the_files_an_answer_names_stand_right_under_it() {
    let file = |name: &str| Change::File { file: MadeFile { name: name.into(), path: format!("/c/{name}").into(), ..MadeFile::default() } };
    let mut script = Script::new();
    script.begun("Write the plan").change(file("notes/draft.md")).change(file("plan.pdf"));
    script.change(Change::Step { text: "Reading it back".into() }).change(file("photo.png"));
    script.change(Change::Finished { answered: true, text: "The plan is in **plan.pdf**, from draft.md.".into(), sources: vec![Source { label: "Site".into(), url: "https://a.example/".into() }] });
    let kinds = |script: &Script| -> Vec<String> {
        script.mission.lines.iter().map(|line| match line {
            Line::File { file } => file.name.clone(),
            Line::Sid { .. } => "answer".into(),
            Line::Sources { .. } => "sources".into(),
            Line::Took { .. } => "took".into(),
            _ => "-".into(),
        }).filter(|kind| kind != "-").collect()
    };
    let first = ["photo.png", "answer", "sources", "notes/draft.md", "plan.pdf", "took"];
    assert_eq!(kinds(&script), first);
    // What a run before it made stays where it is.
    script.begun("And now?").change(Change::Finished { answered: true, text: "plan.pdf is as it was.".into(), sources: Vec::new() });
    assert_eq!(kinds(&script), [&first[..], &["answer", "took"]].concat());
}

#[test]
fn what_the_person_handed_over_stands_before_their_words_wherever_they_say_them() {
    let folder = tempfile::tempdir().unwrap();
    let chat = Workspace::open(folder.path().join("chat"));
    let given = |name: &str| -> Vec<WorkFile> {
        let what = Handed::Bytes { name: name.into(), bytes: b"%PDF-1.7".as_slice().into() };
        chat.take(&[what]).unwrap().into_iter().map(|one| one.file).collect()
    };
    let (cv, letter, id) = (given("cv.pdf"), given("letter.pdf"), given("id.pdf"));
    assert_eq!(Change::given(&[], &chat, "Apply"), None, "nothing is told of a message without files");
    let mut script = Script::new();
    script.change(Change::given(&cv, &chat, "Apply for the post").unwrap()).begun("Apply for the post");
    script.change(Change::given(&letter, &chat, &named(&letter)).unwrap()).change(Change::Said { text: named(&letter) });
    script.asked(plain("q1", "Which one is yours?"));
    script.change(Change::given(&id, &chat, "This").unwrap()).change(Change::Answered { ask: ask(1, "q1"), said: "This".into(), card: "This".into() });
    let lines: Vec<String> = script.mission.lines.iter().map(|line| match line {
        Line::Given { files, alone } => {
            assert!(files.iter().all(|file| file.path == chat.folder().join(&file.name) && file.called == "PDF" && file.bytes == 8));
            format!("{}{}", files[0].name, if *alone { " alone" } else { "" })
        }
        Line::Person { text } => format!("person: {text}"),
        Line::Ask { .. } => "ask".into(),
        other => panic!("{other:?}"),
    }).collect();
    assert_eq!(lines, ["cv.pdf", "person: Apply for the post", "letter.pdf alone", "person: letter.pdf", "ask", "id.pdf", "person: This"]);
    assert_eq!(script.mission.title, "Apply for the post");
    let json = serde_json::to_string(&script.mission).unwrap();
    assert_eq!(serde_json::from_str::<MissionSnapshot>(&json).unwrap(), script.mission);
}

#[test]
fn a_file_is_seen_as_it_is_before_it_is_the_chats() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Costs.csv");
    std::fs::write(&path, "item,price\nLamp,64\n").unwrap();
    let seen = MadeFile::seen(&Handed::File(path.clone())).unwrap();
    assert_eq!((seen.name.as_str(), seen.called.as_str(), seen.bytes, &seen.path), ("Costs.csv", "CSV table", 19, &path));
    let picture = MadeFile::seen(&Handed::Bytes { name: "Picture.png".into(), bytes: b"\x89PNG\r\n\x1a\n".as_slice().into() }).unwrap();
    assert_eq!((picture.media.as_str(), picture.path.as_os_str().len()), ("image/png", 0));
    assert_eq!(MadeFile::seen(&Handed::File(folder.path().join("none"))), Err(Unfit::Gone));
}

#[test]
fn the_pieces_of_a_task_change_in_place_and_none_goes_on_after_the_run() {
    let piece = |state: PieceState, said: &str| Piece { title: "One".into(), state, said: said.into(), ..Piece::default() };
    let crew = |script: &Script, at: usize| -> Vec<PieceState> {
        let crews: Vec<&Crew> = script.mission.lines.iter().filter_map(|line| if let Line::Crew { crew } = line { Some(crew) } else { None }).collect();
        crews[at].pieces.iter().map(|piece| piece.state).collect()
    };
    let begun = || Crew { number: 1, title: "Read the pages".into(), pieces: vec![Piece::default(), Piece::default(), Piece::default()] };
    let at = |piece: u32| PieceId { crew: 1, piece };
    let mut script = Script::new();
    script.begun("Compare them").change(Change::Crew { crew: begun() });
    script.change(Change::Piece { id: at(1), piece: piece(PieceState::Done, "Read.") });
    script.change(Change::Piece { id: at(3), piece: piece(PieceState::Working, "Opening the page") });
    script.change(Change::Piece { id: at(0), piece: piece(PieceState::Failed, "") });
    script.change(Change::Piece { id: at(9), piece: piece(PieceState::Failed, "") });
    script.change(Change::Piece { id: PieceId { crew: 2, piece: 1 }, piece: piece(PieceState::Failed, "") });
    assert_eq!(crew(&script, 0), [PieceState::Done, PieceState::Waiting, PieceState::Working], "a piece it does not have changes nothing");
    script.change(Change::Stopped { message: "Stopped.".into() });
    assert_eq!(crew(&script, 0), [PieceState::Done, PieceState::Left, PieceState::Left]);
    script.begun("Again").change(Change::Crew { crew: begun() });
    let waits = |script: &Script| matches!(script.mission.lines.last(), Some(Line::Crew { crew }) if crew.waits());
    script.change(Change::Piece { id: at(2), piece: Piece { waits: true, ..piece(PieceState::NeedsPerson, "Sign in") } });
    assert!(waits(&script));
    // It is over with the run, and no word of the person's moves it on any more.
    let mut stopped = script.mission.clone();
    let Some(Line::Crew { crew: last }) = stopped.lines.last_mut() else { panic!("the crew") };
    last.end();
    assert!(!last.waits() && last.pieces[1].state == PieceState::Left);
    script.change(Change::Piece { id: at(2), piece: Piece::default() });
    script.change(Change::Piece { id: at(1), piece: piece(PieceState::NeedsPerson, "Sign in") });
    assert!(!waits(&script), "it ended so");
    assert_eq!(crew(&script, 0)[0], PieceState::Done, "the crews of a later run are counted anew");
    assert_eq!(crew(&script, 1)[0], PieceState::NeedsPerson);
    let json = serde_json::to_string(&script.mission).unwrap();
    assert_eq!(serde_json::from_str::<MissionSnapshot>(&json).unwrap(), script.mission);
}
