//! The person while parts are worked on side by side: what they are asked, what they say, and what happens when they do not
//! come, or stop it all.

use std::{thread, time::Duration};

use super::*;

fn answer(id: &str, text: &str) -> Option<RunCommand> {
    Some(RunCommand::Answer { id: id.into(), text: text.into(), allow: None })
}

#[test]
fn what_two_parts_ask_is_asked_once_and_answers_both_and_the_run_knows() {
    let show = Show::reading("side-ask", carries(3), &[json!({"parts": parts(&["A", "B", "C"])})], |part, _, told| match part {
        "Ask C." => done("Open."),
        _ if told.lines().any(|line| line.contains("shoe size") && line.contains("42")) => done("Fits."),
        _ => ASKS.into(),
    })
    .with_person(|told| match told {
        Told::Question(question) => {
            // The other part has asked by now, too.
            thread::sleep(Duration::from_millis(60));
            answer(&question.id, "42")
        }
        _ => None,
    });
    let played = show.play();
    let asked: Vec<&str> = played.told.iter().filter_map(|told| if let Told::Question(question) = told { Some(question.text.as_str()) } else { None }).collect();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("What is your shoe size? Your answer counts for the other parts too."), "{asked:?}");
    assert_eq!(played.states(), [PieceState::Done; 3]);
    for part in ["Ask A.", "Ask B."] {
        let heard: Vec<&str> = played.parts.iter().filter(|(own, _)| own == part).flat_map(|(_, told)| told.lines()).filter(|line| line.contains("shoe size") && line.contains("42")).collect();
        assert!(!heard.is_empty(), "{part} has the answer: {:#?}", played.told);
    }
    assert!(played.table(0).contains("What the person answered to the helpers meanwhile:\n- ") && played.table(0).contains(": 42"), "{}", played.table(0));
}

#[test]
fn a_part_that_waits_gives_its_place_away_and_goes_on_at_the_person_s_word() {
    let show = Show::new("side-hand", carries(1), &[json!({"parts": parts(&["A", "B"])})], |part, turn| if part == "Ask A." && turn < 2 { STOPS.into() } else { done("Open.") })
        // The person comes once nothing else is left to do.
        .with_person(|told| matches!(told, Told::Paused(why) if why.contains("A: ") && why.contains("Sign in on the page.")).then_some(RunCommand::Continue));
    let played = show.play();
    assert_eq!(played.states(), [PieceState::Done; 2], "{:#?}", played.told);
    assert_eq!(played.tabs.peak.load(Ordering::SeqCst), 2, "the one that waits keeps its tab");
    let at = |wanted: &dyn Fn(&Told) -> bool| played.told.iter().position(wanted).expect("told");
    let waits = at(&|told| matches!(told, Told::Piece(PieceId { piece: 1, .. }, piece) if piece.state == PieceState::NeedsPerson));
    let other = at(&|told| matches!(told, Told::Piece(PieceId { piece: 2, .. }, piece) if piece.state == PieceState::Done));
    let paused = at(&|told| matches!(told, Told::Paused(_)));
    assert!(waits < other && other < paused, "{waits} {other} {paused}");
    // The list shows that a word of the person's is waited for, as long as it is.
    let word: Vec<bool> = played.told.iter().filter_map(|told| if let Told::Piece(PieceId { piece: 1, .. }, piece) = told { Some(piece.waits) } else { None }).collect();
    assert!(word.contains(&true) && !word[0] && !word.last().unwrap(), "{word:?}");
    assert!(played.told.iter().all(|told| !matches!(told, Told::Piece(_, piece) if piece.waits && piece.state != PieceState::NeedsPerson)));
    assert!(played.told[paused..].iter().any(|told| matches!(told, Told::Resumed)));
}

#[test]
fn nobody_who_comes_leaves_the_part_to_the_person_with_its_tab() {
    let show = Show::new("side-alone", carries(2), &[json!({"parts": parts(&["A", "B"])})], |part, _| if part == "Ask A." { STOPS.into() } else { done("Open.") });
    let played = show.play();
    assert_eq!(played.states(), [PieceState::NeedsPerson, PieceState::Done], "{}", played.table(0));
    let last = played.told.iter().rev().find_map(|told| if let Told::Piece(PieceId { piece: 1, .. }, piece) = told { Some(piece.waits) } else { None });
    assert_eq!(last, Some(false), "it is over, and no word of theirs moves it on");
    assert!(played.tabs.over.lock().unwrap().contains(&(1, true)), "its tab stays open");
    let table = played.table(0);
    assert!(table.contains("1 needs the person") && table.contains("Sign in on the page."), "{table}");
    assert!(played.answer.is_ok(), "{:?}", played.answer);
}

#[test]
fn a_part_whose_tab_the_person_closes_ends_alone_and_says_so() {
    let show = Show::new("side-closed", carries(2), &[json!({"parts": parts(&["A", "B"])})], |part, turn| {
        thread::sleep(Duration::from_millis(20));
        if part == "Ask A." || turn < 3 { WAITS.into() } else { done("Open.") }
    });
    let tabs = show.tabs.clone();
    let show = show.with_person(move |told| {
        if matches!(told, Told::Piece(PieceId { piece: 1, .. }, piece) if piece.state == PieceState::Working) {
            tabs.closed.lock().unwrap().push(1);
        }
        None
    });
    let played = show.play();
    assert_eq!(played.states(), [PieceState::Failed, PieceState::Done], "{}", played.table(0));
    assert!(played.table(0).contains("Its tab was closed."), "{}", played.table(0));
    assert!(played.answer.is_ok(), "{:?}", played.answer);
}

#[test]
fn a_question_left_open_is_answered_to_the_run_later() {
    let show = Show::new("side-later", carries(2), &[json!({"parts": parts(&["A", "B"])}), json!({"parts": parts(&["A", "C"])})], |part, turn| match (part, turn) {
        ("Ask A.", 0) => ASKS.into(),
        ("Ask C.", _) => {
            thread::sleep(Duration::from_millis(30));
            done("Open.")
        }
        _ => done("Open."),
    });
    let line = show.line.clone().unwrap();
    let asked = Arc::new(Mutex::new(None));
    let kept = asked.clone();
    let show = show.with_person(move |told| {
        match told {
            Told::Question(question) => *kept.lock().unwrap() = Some(question.id.clone()),
            // They answer once the parts are over, while the run is at work on the next.
            Told::Crew(crew) if crew.number == 2 => {
                let id = kept.lock().unwrap().clone().expect("the question");
                line.send(RunCommand::Answer { id, text: "42".into(), allow: None }).unwrap();
            }
            _ => {}
        }
        None
    });
    let played = show.play();
    assert!(asked.lock().unwrap().is_some());
    assert!(played.shown.iter().any(|shown| shown.contains("What is your shoe size?") && shown.contains("42")), "{:#?}", played.shown);
}

#[test]
fn words_of_the_person_s_reach_all_at_work_and_the_run_and_no_more_are_begun() {
    let show = Show::new("side-words", carries(2), &[json!({"parts": parts(&["A", "B", "C", "D"])})], |_, turn| {
        thread::sleep(Duration::from_millis(30));
        if turn < 3 { WAITS.into() } else { done("Open.") }
    });
    let once = AtomicBool::new(false);
    let show = show.with_person(move |told| {
        let working = matches!(told, Told::Piece(PieceId { piece: 2, .. }, piece) if piece.state == PieceState::Working);
        (working && !once.swap(true, Ordering::SeqCst)).then(|| RunCommand::Message { text: "Only shops near the station.".into() })
    });
    let played = show.play();
    use PieceState::{Done, Left};
    assert_eq!(played.states(), [Done, Done, Left, Left]);
    for part in ["Ask A.", "Ask B."] {
        assert!(played.parts.iter().any(|(own, told)| own == part && told.contains("to all the helpers at once") && told.contains("Only shops near the station.")), "{part}");
    }
    let table = played.table(0);
    assert!(table.contains("No more parts were begun: the person wrote something meanwhile"), "{table}");
    assert!(played.shown[1].contains("Only shops near the station."), "the run reads it next: {}", played.shown[1]);
}

#[test]
fn a_stop_ends_every_part_and_the_run() {
    let show = Show::new("side-stop", carries(2), &[json!({"parts": parts(&["A", "B", "C"])})], |part, _| {
        thread::sleep(Duration::from_millis(20));
        if part == "Ask A." { STOPS.into() } else { WAITS.into() }
    });
    let stop = show.stop();
    let show = show.with_person(move |told| {
        if matches!(told, Told::Piece(PieceId { piece: 3, .. }, piece) if piece.state == PieceState::Working) {
            stop.store(true, Ordering::Release);
        }
        None
    });
    let played = show.play();
    assert_eq!(played.answer, Err("Stopped.".to_owned()));
    assert_eq!(played.tabs.open.load(Ordering::SeqCst), 0, "no part is left at work");
    assert!(played.pieces().iter().all(|piece| !piece.said.contains("tab was closed")), "nobody closed a tab: {:#?}", played.pieces());
}

#[test]
fn what_the_person_gave_in_private_is_typed_by_the_browser_of_every_part() {
    let given = || RunCommand::Private { id: "none".into(), key: "member_number".into(), label: "Member number".into(), value: "4711".into() };
    let show = Show::new("side-private", carries(2), &[json!({"parts": parts(&["A", "B"])})], |_, _| done("Open."))
        // They give it as the run begins, before there are parts.
        .with_person(move |told| matches!(told, Told::Note { .. }).then(given));
    let played = show.play();
    let mut secrets = played.tabs.secrets.lock().unwrap().clone();
    secrets.sort_unstable();
    assert_eq!(secrets, [1, 2].map(|piece| (piece, "member_number".to_owned(), "4711".to_owned())));
    assert!(played.parts.iter().all(|(_, told)| !told.contains("4711") && told.contains("Member number")), "and no model reads it");
}

#[test]
fn a_key_a_part_types_counts_as_used() {
    use crate::keys::{KeyAsk, KeyEntry, KeyKind, Keys};
    let play = |part: &str, turn| match (part, turn) {
        ("Ask Form.", 0) => json!({"status": "working", "message": "Typing the number.", "actions": [], "tool": null,
            "tools": [{"id": "key-shop_card", "argumentsJson": "{\"part\":\"number\",\"element\":2}"}]})
        .to_string(),
        _ => done("Open."),
    };
    let mut show = Show::new("side-key", carries(2), &[json!({"parts": parts(&["Form", "B"])})], play);
    let folder = show.runs.with_extension("vault");
    std::fs::create_dir_all(&folder).unwrap();
    let parts = KeyKind::Card.parts().iter().map(|part| part.to_string()).collect();
    let card = KeyEntry { name: "shop_card".into(), label: "Shop card".into(), kind: KeyKind::Card, parts, sites: vec!["form.example".into()], ask: KeyAsk::Never, ..KeyEntry::default() };
    std::fs::write(crate::keys::path(&folder), serde_json::to_string(&Keys { entries: vec![card] }).unwrap()).unwrap();
    show.job.options.keeping = Some(folder.clone());
    let played = show.play();
    assert_eq!(played.states(), [PieceState::Done; 2], "{}", played.table(0));
    assert_eq!(crate::keys::load(&folder).entries[0].uses, 1);
    let _ = std::fs::remove_dir_all(folder);
}
