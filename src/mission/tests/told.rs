//! What a run tells comes to the same change of the mission on every platform.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};

use super::super::{AskId, Change, Crew, DraftNote, MadeFile, Piece, PieceId, PieceState, RunState, Teller, Told};
use super::Script;
use crate::run::Question;

#[test]
fn every_kind_of_told_is_the_change_the_window_made_of_it() {
    let question = Question { id: "q1".into(), text: "Which size?".into(), ..Question::default() };
    let cases = [
        (Told::Progress("Reading the page".into()), Change::Step { text: "Reading the page".into() }),
        (Told::Action("Clicked Search".into()), Change::Step { text: "Clicked Search".into() }),
        (Told::Status(Some("Waiting for the model".into())), Change::Status { status: Some("Waiting for the model".into()) }),
        (Told::Status(None), Change::Status { status: None }),
        (
            Told::Note { text: "Searched the web".into(), detail: "3 pages".into() },
            Change::Note { text: "Searched the web".into(), detail: "3 pages".into() },
        ),
        (Told::Question(question.clone()), Change::Asked { question }),
        (Told::Awaiting("q1".into()), Change::Awaiting { ask: AskId { leg: 2, id: "q1".into() } }),
        (Told::Resumed, Change::Resumed),
        (Told::Paused("Solve the check".into()), Change::Handoff { message: "Solve the check".into() }),
        (Told::Fact("Do you have a car?".into()), Change::Fact { question: "Do you have a car?".into() }),
        (Told::Picture(PathBuf::from("/d/Sid 1.png")), Change::Picture { path: PathBuf::from("/d/Sid 1.png") }),
        (Told::File(MadeFile { name: "menu.pdf".into(), ..MadeFile::default() }), Change::File { file: MadeFile { name: "menu.pdf".into(), ..MadeFile::default() } }),
        (Told::Crew(Crew { number: 1, ..Crew::default() }), Change::Crew { crew: Crew { number: 1, ..Crew::default() } }),
        (
            Told::Piece(PieceId { crew: 1, piece: 2 }, Piece { state: PieceState::Done, ..Piece::default() }),
            Change::Piece { id: PieceId { crew: 1, piece: 2 }, piece: Piece { state: PieceState::Done, ..Piece::default() } },
        ),
        (
            Told::Draft(DraftNote::Writing { answer: "It opens at 9".into() }),
            Change::Draft { note: DraftNote::Writing { answer: "It opens at 9".into() } },
        ),
    ];
    for (told, change) in cases {
        assert_eq!(told.change(2), change, "{}", told.name());
    }
}

#[test]
fn a_question_the_run_awaits_is_the_one_of_its_leg() {
    let mut script = Script::new();
    script.changes(vec![Change::Begun { goal: "Book a table".into() }, Change::Begun { goal: "Book it for four".into() }]);
    let leg = script.mission.leg;
    let question = Question { id: "q1".into(), text: "Which day?".into(), ..Question::default() };
    script.change(Told::Question(question).change(leg));
    script.change(Told::Awaiting("q1".into()).change(leg));
    assert_eq!(script.mission.run, RunState::Awaiting { ask: AskId { leg, id: "q1".into() } });
}

#[test]
fn what_is_told_from_other_threads_arrives_in_order_of_each() {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let teller = {
        let heard = heard.clone();
        Teller::new(move |told| heard.lock().unwrap().push(told))
    };
    let search = teller.clone();
    thread::spawn(move || {
        search.tell(Told::Draft(DraftNote::Writing { answer: "a".into() }));
        search.tell(Told::Draft(DraftNote::Withdrawn));
    })
    .join()
    .unwrap();
    teller.tell(Told::Resumed);
    let heard = heard.lock().unwrap();
    assert_eq!(
        *heard,
        vec![
            Told::Draft(DraftNote::Writing { answer: "a".into() }),
            Told::Draft(DraftNote::Withdrawn),
            Told::Resumed
        ]
    );
}
