//! A run that stops for a choice only the person can make, with answers to pick from.

use super::*;

pub(super) const WHICH: &str = r#"{"status":"need_person","message":"There are two timetables.","stop":{"reason":"decision","problem":"The page lists one for summer and one for winter.","action":"Say which one to read."},"actions":[]}"#;
const SIGN_IN: &str = r#"{"status":"need_person","message":"The page wants a sign-in.","stop":{"reason":"credentials","problem":"The page asks for a sign-in.","action":"Sign in on the page."},"actions":[]}"#;
const ANSWERS: &str = r#"{"line":"Asked which timetable","questions":[{"text":"Which timetable?","why":"","several":false,"options":[{"label":"Summer","detail":"","recommended":true},{"label":"Winter","detail":"","recommended":false}]}]}"#;

/// The person answers the run's stop with `words` when `when` says so of what they are told, as a card's answer or as a message.
fn answered(run: Run, words: &'static str, when: impl Fn(&Told) -> bool + Send + 'static) -> Played {
    let person = run.person.clone();
    // The answers are told by the thread that wrote them, past the browser, so what the person was told is looked through.
    let told = run.seen.told.clone();
    let done = Arc::new(AtomicBool::new(false));
    let over = done.clone();
    let watching = std::thread::spawn(move || {
        while !over.load(Ordering::Acquire) {
            let (now, card) = {
                let told = told.lock().unwrap();
                (told.iter().any(&when), told.iter().any(|told| matches!(told, Told::Unclear { .. })))
            };
            if now {
                let text = words.to_owned();
                let _ = person.send(if card { RunCommand::Answer { id: "u1".into(), text, allow: None } } else { RunCommand::Message { text } });
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let played = run.play();
    done.store(true, Ordering::Release);
    watching.join().unwrap();
    played
}

/// A run that is told `WHICH` twice, since the first stop of a kind is sent back once.
fn stopping(name: &str, judge: Judge) -> Run {
    // The request itself is judged by the same script: it is a second run of the chat, about which nobody is asked.
    let chat = a_chat_that_asked(&format!("{name}-first"), "https://town.example/news");
    Run::new(name, "The town library", "act", &[WHICH, WHICH], judge, Waits::Nothing).answering(&chat)
}

#[test]
fn a_stop_for_a_choice_gets_answers_to_pick_from_while_the_run_waits() {
    let run = stopping("stop-answers", Judge::says(ANSWERS));
    let chat = run.job.chat.clone();
    let played = answered(run, "Winter", |told| matches!(told, Told::Unclear { .. }));
    assert!(chat.snapshot().iter().any(|line| matches!(&line.item, Item::User { via: Via::Say, text, .. } if text == "Winter")), "the chat keeps it as their words");
    assert!(played.result.as_ref().is_ok_and(|answer| answer.contains("9:00")), "{:?}", played.result);
    let Some(Told::Unclear { unclear, waits: true }) = played.asked() else { panic!("{:#?}", played.told) };
    assert_eq!(unclear.questions[0].options.iter().map(|choice| choice.label.as_str()).collect::<Vec<_>>(), ["Summer", "Winter"]);
    let shown = played.judge.shown();
    assert!(shown.len() == 1 && shown[0].contains("one for summer and one for winter") && shown[0].contains("Say which one to read."), "{shown:?}");
    let at = |wanted: fn(&Told) -> bool| played.told.iter().position(wanted).expect("told");
    assert!(at(|told| matches!(told, Told::Paused(_))) < at(|told| matches!(told, Told::Unclear { .. })));
    assert!(at(|told| matches!(told, Told::Unclear { .. })) < at(|told| matches!(told, Told::Resumed)));
}

#[test]
fn a_stop_whose_answers_cannot_be_written_asks_for_the_persons_own_words() {
    let played = answered(stopping("stop-fails", Judge::fails()), "The winter one", |told| matches!(told, Told::Unclear { .. }));
    assert!(played.result.is_ok());
    let Some(Told::Unclear { unclear, .. }) = played.told.iter().find(|told| matches!(told, Told::Unclear { .. })) else { panic!() };
    assert_eq!((unclear.questions[0].text.as_str(), unclear.questions[0].options.len()), ("Say which one to read.", 0));
}

#[test]
fn answers_that_come_after_the_person_went_on_are_not_shown() {
    let played = answered(stopping("stop-late", Judge::never()), "Winter", |told| matches!(told, Told::Paused(_)));
    assert!(played.result.is_ok());
    played.judge.wait_until_over();
    std::thread::sleep(Duration::from_millis(20));
    assert!(played.asked().is_none());
}

#[test]
fn no_other_stop_gets_answers_and_none_does_with_the_card_off() {
    let mut sign_in = stopping("stop-sign-in", Judge::says(ANSWERS));
    sign_in.job.options.clients = {
        let mut clients = Scripted::new("act", "{}", &Arc::default());
        clients.sure = MATTERS;
        clients.before.lock().unwrap().extend([SIGN_IN.to_owned(), SIGN_IN.to_owned()]);
        Arc::new(Judging { inner: Arc::new(clients), judge: sign_in.judge.clone(), waits: Waits::Nothing })
    };
    let mut off = stopping("stop-off", Judge::says(ANSWERS));
    off.lines.host = Box::new(Window { seen: off.seen.clone(), front: None, cards: Cards::default() });
    for run in [sign_in, off] {
        let played = answered(run, "Go on", |told| matches!(told, Told::Paused(_)));
        assert!(played.result.is_ok() && played.told.iter().any(|told| matches!(told, Told::Paused(_))), "{:?}", played.told);
        assert!(played.judge.shown().is_empty() && played.asked().is_none());
    }
}
