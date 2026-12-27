//! The run's secure form in the mission: how it stands, and that it goes with its run.

use super::{Script, choice, private};
use crate::forms::{CardPart, FieldKind};
use crate::mission::{
    AskId, AskState, Change, Effects, FormId, FormReply, FormState, Intent, MissionHost, PieceId, Refusal, RunCommand, SecureField, SecureForm, Told,
    agenda::{Feed, Kind, Section, today},
    board::{Need, Standing, card, needs},
    fill_in, intend,
};
use crate::run::Question;

fn form() -> SecureForm {
    SecureForm {
        id: FormId { leg: 0, number: 1 },
        asks: vec![AskId { leg: 0, id: "q1".into() }],
        goes_to: "https://permits.example/renew".into(),
        fields: vec![SecureField { id: "7".into(), kind: FieldKind::Other, name: "Licence number".into(), private: true, boxes: 1, ..SecureField::default() }],
        sends: true,
        button: "Continue".into(),
        ..SecureForm::default()
    }
}

#[test]
fn a_run_s_form_stands_as_it_was_last_told_and_goes_with_its_run() {
    let mut script = Script::new();
    script.begun("Look it up").change(Change::Stopped { message: "Stopped.".into() }).begun("Renew the permit");
    script.change(Told::Form(Some(form())).change(2));
    let shown = script.mission.form.clone().expect("the form");
    assert_eq!((shown.id, shown.asks[0].leg), (FormId { leg: 2, number: 1 }, 2), "it carries the run it is of");
    assert!(shown.state.takes_words());
    script.change(Told::Form(Some(SecureForm { state: FormState::Filling, ..form() })).change(2));
    assert_eq!(script.mission.form.as_ref().map(|form| form.state), Some(FormState::Filling));
    script.change(Change::Stopped { message: "Stopped.".into() });
    assert_eq!(script.mission.form, None);
}

/// The mission of a run with `form` open for its questions `q1` and `q2`.
fn asked(form: SecureForm) -> Script {
    let mut script = Script::new();
    script.begun("Renew the permit");
    for id in ["q1", "q2"] {
        script.change(Change::Asked { question: Question { id: id.into(), text: "Your licence number?".into(), about: "Licence number".into(), private: true, ..Question::default() } });
    }
    script.change(Told::Form(Some(form)).change(1));
    script
}

fn both() -> SecureForm {
    SecureForm { asks: ["q1", "q2"].map(|id| AskId { leg: 0, id: id.into() }).to_vec(), ..form() }
}

fn states(script: &Script) -> Vec<AskState> {
    script.mission.asks.iter().map(|ask| ask.state.clone()).collect()
}

const ID: FormId = FormId { leg: 1, number: 1 };

#[test]
fn what_is_typed_goes_to_the_run_and_nowhere_else() {
    let mut script = asked(both());
    let words = || FormReply::Fill { values: vec![("7".into(), "ZX-4471".into())] };
    let effects = fill_in(&script.mission, ID, words());
    assert_eq!(effects.commands, [RunCommand::Form { id: ID, reply: words() }]);
    assert!(!format!("{effects:?}").contains("4471"), "{effects:?}");
    for change in effects.changes {
        script.change(change);
    }
    assert_eq!(script.mission.form.as_ref().unwrap().state, FormState::Filling);
    let twice = fill_in(&script.mission, ID, words());
    assert_eq!((twice.refused, twice.commands), (Some(Refusal::NotOpen), vec![]), "it is sent once");
    assert_eq!(states(&script), [AskState::Open, AskState::Open], "the page may ask for it again");
    // One was left empty: it is told without it, and then as given.
    script.change(Told::Form(Some(SecureForm { state: FormState::Done, ..form() })).change(1));
    assert_eq!(states(&script), [AskState::Answered { card: "Filled in by you.".into() }, AskState::Skipped]);
    let kept = serde_json::to_string(&script.mission).unwrap();
    assert!(!kept.contains("4471") && script.mission.lines.iter().all(|line| !format!("{line:?}").contains("Filled in")), "no word of it stands in the chat: {kept}");
}

#[test]
fn a_form_is_left_or_done_by_hand_and_only_the_one_shown() {
    let script = asked(both());
    let skipped = fill_in(&script.mission, ID, FormReply::Skip);
    let asks = ["q1", "q2"].map(|id| Change::Skipped { ask: AskId { leg: 1, id: id.into() } });
    assert_eq!(skipped.changes, [asks.to_vec(), vec![Change::Form { form: None }]].concat());
    assert_eq!(skipped.commands, [RunCommand::Form { id: ID, reply: FormReply::Skip }]);
    let mut by_hand = asked(both());
    for change in fill_in(&by_hand.mission, ID, FormReply::ByHand).changes {
        by_hand.change(change);
    }
    assert_eq!(by_hand.mission.form.as_ref().unwrap().state, FormState::ByHand);
    assert!(states(&by_hand).iter().all(|state| matches!(state, AskState::Answered { .. })));
    let refused = |script: &Script, id, reply| fill_in(&script.mission, id, reply) == Effects { refused: Some(Refusal::NotOpen), ..Effects::default() };
    assert!(refused(&by_hand, ID, FormReply::ByHand) && !refused(&by_hand, ID, FormReply::Skip), "they may still leave it");
    let fill = || FormReply::Fill { values: vec![("7".into(), "x".into())] };
    assert!(refused(&script, FormId { leg: 1, number: 2 }, fill()) && refused(&script, FormId { leg: 2, number: 1 }, FormReply::Skip));
    assert_eq!(fill_in(&script.mission, ID, FormReply::Fill { values: vec![("7".into(), "".into())] }), Effects::default(), "nothing was typed");
    for state in [FormState::Filling, FormState::Sent, FormState::Filled, FormState::Done] {
        let script = asked(SecureForm { state, ..both() });
        for reply in [fill(), FormReply::Skip, FormReply::ByHand] {
            assert!(refused(&script, ID, reply), "{state:?}");
        }
    }
}

#[test]
fn a_host_records_what_became_of_the_form() {
    let mut host = MissionHost::new(None);
    let id = host.open();
    host.record(&id, Change::Begun { goal: "Renew the permit".into() });
    host.record(&id, Told::Form(Some(form())).change(1));
    let effects = host.fill_in(&id, ID, FormReply::Fill { values: vec![("7".into(), "ZX-4471".into())] }).unwrap();
    assert_eq!(effects.commands.len(), 1);
    assert_eq!(host.snapshot(&id).unwrap().form.as_ref().unwrap().state, FormState::Filling);
    assert_eq!(host.fill_in("m-0", ID, FormReply::Skip), None);
}

/// A mission kept before there was a form reads as one without, and one without is written as it was then.
/// Only a field of a card says which part of it it takes: what a view knew of every other field is as it was.
#[test]
fn a_field_names_the_part_of_a_card_only_when_it_takes_one() {
    let field = |card: Option<CardPart>| SecureField { id: "1".into(), kind: FieldKind::Card, card, ..SecureField::default() };
    let kept = |card| serde_json::to_string(&field(card)).unwrap();
    assert!(!kept(None).contains("\"card\":") && kept(Some(CardPart::ShortYear)).contains("\"card\":\"shortYear\""), "{}", kept(Some(CardPart::ShortYear)));
    for card in [None, Some(CardPart::Number)] {
        assert_eq!(serde_json::from_str::<SecureField>(&kept(card)).unwrap(), field(card));
    }
}

#[test]
fn a_mission_with_no_form_is_kept_as_before() {
    let mut script = Script::new();
    script.begun("Look it up");
    let kept = serde_json::to_string(&script.mission).unwrap();
    assert!(!kept.contains("form"), "{kept}");
    assert_eq!(serde_json::from_str::<crate::mission::MissionSnapshot>(&kept).unwrap(), script.mission);
}

/// A form that is up is one thing the mission needs, with the questions it answers; while the browser types, it needs nothing.
#[test]
fn a_mission_needs_the_person_while_its_form_does() {
    let mut script = Script::new();
    script.begun("Renew the permit").asked(private("q1")).asked(choice("q2"));
    let mut told = |state| {
        script.change(Told::Form(Some(SecureForm { state, ..form() })).change(1));
        let form = script.mission.form.clone().expect("the form");
        let own = script.mission.asks[1].clone();
        let needs = needs(&script.mission);
        assert!(needs.contains(&Need::Ask(&own)), "one that it does not answer");
        (needs.contains(&Need::Form(&form)), needs.len())
    };
    for state in [FormState::Open, FormState::NotTaken, FormState::Changed, FormState::ByHand] {
        assert_eq!(told(state), (true, 2), "{state:?}");
    }
    for state in [FormState::Filling, FormState::Sent] {
        assert_eq!(told(state), (false, 1), "{state:?}");
    }

    let mut script = Script::new();
    script.begun("Renew the permit").asked(private("q1"));
    let line = |script: &Script| {
        let line = today([("permit", &script.mission)], &Feed::default(), script.at_ms).remove(0);
        (line.section, line.kind, line.detail, line.more)
    };
    script.change(Told::Form(Some(form())).change(1));
    assert_eq!(card(&script.mission).standing, Standing::NeedsYou);
    assert_eq!(line(&script), (Section::NeedsYou, Kind::Detail, "Licence number".into(), 0));
    script.change(Told::Form(Some(SecureForm { state: FormState::Filling, ..form() })).change(1));
    assert_eq!(card(&script.mission).standing, Standing::Working);
    script.change(Told::Form(Some(SecureForm { state: FormState::ByHand, ..form() })).change(1));
    assert_eq!(line(&script), (Section::NeedsYou, Kind::Handoff, "Licence number".into(), 0));
}

/// The form has a field for its questions: words in the composer are none of them, and go to the run as they are.
#[test]
fn typed_words_leave_a_question_in_the_form_to_its_field() {
    let mut script = Script::new();
    script.begun("Renew the permit").asked(private("q1"));
    let typed = |script: &Script| intend(&script.mission, Intent::Type { text: "Send it again".into() }, &mut super::FakeVault::default());
    assert_eq!(typed(&script).refused, Some(Refusal::EnterOnPage));
    script.change(Told::Form(Some(form())).change(1));
    let effects = typed(&script);
    assert_eq!((effects.refused, effects.commands), (None, vec![RunCommand::Message { text: "Send it again".into() }]));
    script.change(Told::Form(None).change(1));
    assert_eq!(typed(&script).refused, Some(Refusal::EnterOnPage));
}

#[test]
fn the_piece_that_asks_is_read_from_the_id_of_its_question() {
    for piece in [PieceId { crew: 1, piece: 2 }, PieceId { crew: 10, piece: 4 }] {
        // The id a piece gives its question can have any form of its own.
        for own in ["q3", "permission.7", "2.1.q1"] {
            assert_eq!(PieceId::asking(&piece.names(own)), Some(piece), "{own:?}");
        }
    }
    for own in ["q3", "1.2", "permission.1.2", "1.q.2", ""] {
        assert_eq!(PieceId::asking(own), None, "{own:?}");
    }
}
