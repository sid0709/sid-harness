//! The form for the run's own questions: a detail no model may read.

use super::*;
use crate::action::Kind;
use crate::run::Question;

const ASKS: &str = r#"{"status":"need_person","message":"The form needs a licence number.","question":{"text":"What is your licence number?","about":"Licence number","options":null,"private":true},"stop":{"reason":"missing_detail","problem":"The form needs a licence number.","action":"Give it in the chat."},"actions":[]}"#;
const ASKS_ON: &str = r#"{"status":"working","message":"Reading on.","question":{"text":"What is your licence number?","about":"Licence number","options":null,"private":true},"actions":[{"kind":"wait","seconds":1}]}"#;
const ASKS_PIN: &str = r#"{"status":"need_person","message":"The form needs a PIN.","question":{"text":"What is your permit's PIN?","about":"PIN","options":null,"private":true},"stop":{"reason":"missing_detail","problem":"The form needs a PIN.","action":"Give it in the chat."},"actions":[]}"#;
const WAITS: &str = r#"{"status":"working","message":"Reading on.","actions":[{"kind":"wait","seconds":1}]}"#;
const HEARD: &str = "the person worked on the page for what you handed them: What is your licence number? Go on from what the page shows now";
const NUMBER: &str = "KT 40-118";

fn renewal(fields: &[(u64, &str)]) -> Shows {
    let fields: Vec<_> = fields.iter().map(|(id, name)| field(*id, FieldKind::Other, name)).collect();
    Shows::new(HOME, "Renew your permit.", &[form(3, HOME, &fields, "Send the renewal")])
}

fn sent() -> Shows {
    Shows::new("https://permits.example/sent", "Sent for KT 40-118, kt40118 and KT-40-118.", &[])
}

const PICKS: (&str, &[&str]) = ("q1", &["Licence number"]);

fn types(told: &Told, _: &mut State) -> Option<RunCommand> {
    open(told).and_then(|form| fills(form, &[("Licence number", NUMBER), ("PIN", "7719")]))
}

fn questions(told: &[Told]) -> Vec<&Question> {
    told.iter().filter_map(|told| if let Told::Question(question) = told { Some(question) } else { None }).collect()
}

#[test]
fn the_answer_goes_into_its_field_and_is_sent_when_nothing_else_is_left() {
    let played = Run::on(renewal(&[(32, "Licence number")]), vec![Then::Gone(sent())], &[ASKS, DONE]).deciding(&[PICKS, ("e1", &["nothing"])]).play(types);
    assert!(played.result.is_ok(), "{:?}", played.result);
    let forms = played.forms();
    let first = forms[0].as_ref().unwrap();
    assert_eq!((first.asks.len(), first.fields[0].private, first.sends, first.button.as_str()), (1, true, true, "Send the renewal"));
    assert_eq!(played.states(), [FormState::Open, FormState::Filling, FormState::Sent, FormState::Done].map(|state| Some((1, state))));
    assert_eq!(played.state.filled, [(vec![("Licence number".to_owned(), NUMBER.to_owned())], true)]);
    assert!(played.calls[1].contains(HEARD), "{}", played.calls[1]);
    assert!(!played.calls[1].contains("will not answer"), "{}", played.calls[1]);
    for written in [NUMBER, "kt40118", "KT-40-118"] {
        assert!(!played.was_told(written), "{written}: {}", played.calls[1]);
    }
}

/// The run asks early and works on: the form fills in and leaves the button to the run.
#[test]
fn a_question_beside_the_work_is_filled_in_between_two_steps() {
    let run = Run::on(renewal(&[(32, "Licence number")]), vec![], &[ASKS_ON, WAITS, DONE]).deciding(&[PICKS]);
    let played = run.play(types);
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert!(!played.forms()[0].as_ref().unwrap().sends);
    assert_eq!(played.state.filled.iter().map(|(_, pressed)| *pressed).collect::<Vec<_>>(), [false]);
    assert_eq!(played.states()[..3], [FormState::Open, FormState::Filling, FormState::Filled].map(|state| Some((1, state))));
    assert_eq!(played.paused(), (0, 0), "the run never waited");
    assert!(played.calls[1].contains(HEARD), "{}", played.calls[1]);
}

#[test]
fn an_answer_with_no_field_of_its_own_is_typed_by_its_key() {
    const BY_KEY: &str = r#"{"status":"working","message":"Typing it.","actions":[{"kind":"fill","entries":[{"target":31,"vault":"detail_1"}],"check":null}]}"#;
    // The model is not sure which field it is.
    let played = Run::on(renewal(&[(31, "Reference")]), vec![], &[ASKS, BY_KEY, DONE]).play(types);
    assert!(played.result.is_ok(), "{:?}", played.result);
    let forms = played.forms();
    let first = forms[0].as_ref().unwrap();
    assert_eq!((first.goes_to.as_str(), first.sends, first.button.as_str(), first.fields[0].name.as_str()), (HOME, false, "", "Licence number"));
    assert_eq!(played.states(), [FormState::Open, FormState::Filled, FormState::Done].map(|state| Some((1, state))), "it is used once the run typed it");
    assert!(played.state.filled.is_empty());
    assert!(played.state.acted.iter().any(|action| matches!(&action.kind, Kind::Type { vault: Some(key), .. } if key == "detail_1")), "{:?}", played.state.acted);
    assert!(played.calls[1].contains("privately, as their detail \"Licence number\": type it with \"vault\": \"detail_1\""), "{}", played.calls[1]);
    assert!(!played.was_told(NUMBER));
}

#[test]
fn a_second_question_joins_the_form_and_a_field_left_empty_is_not_given() {
    const BOTH: &str = r#"{"status":"working","message":"Reading on.","question":{"text":"What is your permit's PIN?","about":"PIN","options":null,"private":true},"actions":[{"kind":"wait","seconds":1}]}"#;
    let run = Run::on(renewal(&[(32, "Licence number"), (33, "PIN")]), vec![], &[ASKS_ON, BOTH, WAITS, DONE]).deciding(&[("q1", &["Licence number", "PIN"])]);
    let played = run.play(|told, _| open(told).filter(|form| form.fields.len() == 2).and_then(|form| fills(form, &[("PIN", "7719")])));
    assert!(played.result.is_ok(), "{:?}", played.result);
    let forms = played.forms();
    let both = forms[1].as_ref().unwrap();
    assert_eq!((both.id.number, both.asks.len(), both.fields.iter().map(|field| field.id.as_str()).collect::<Vec<_>>()), (1, 2, vec!["1", "2"]));
    assert_eq!(forms[3].as_ref().map(|form| (form.state, form.asks.len())), Some((FormState::Filled, 1)));
    let heard = played.calls.join("\n");
    assert!(heard.contains("will not answer your question \"What is your licence number?\"") && heard.contains("handed them: What is your permit's PIN?"), "{heard}");
    assert!(!played.was_told("7719"));
}

#[test]
fn a_question_that_is_left_is_not_asked_again_on_its_site() {
    let run = Run::on(renewal(&[(32, "Licence number"), (33, "PIN")]), vec![], &[ASKS, ASKS_PIN, DONE]).deciding(&[PICKS]);
    let played = run.play(|told, _| open(told).and_then(|form| replies(form, FormReply::Skip)));
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.states(), [Some((1, FormState::Open)), None]);
    assert_eq!(questions(&played.state.told).len(), 1, "the second is not put to them: {:?}", played.state.told);
    assert!(played.calls[1].contains("will not answer your question \"What is your licence number?\""), "{}", played.calls[1]);
    assert!(played.calls[2].contains("will not answer your question \"What is your permit's PIN?\""), "{}", played.calls[2]);
}

#[test]
fn a_site_that_asks_on_and_on_gets_three_forms() {
    let asks: Vec<&'static str> = ["Code word", "Pet", "School", "Street"]
        .into_iter()
        .map(|what| &*Box::leak(ASKS.replace("Licence number", what).replace("licence number", what).into_boxed_str()))
        .chain([DONE])
        .collect();
    let played = Run::on(renewal(&[(31, "Reference")]), vec![], &asks).play(|told, _| {
        let form = open(told)?;
        fills(form, &[(form.fields[0].name.as_str(), NUMBER)])
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(questions(&played.state.told).len(), 3);
    assert_eq!(played.forms().last().unwrap().as_ref().unwrap().id.number, 3);
    assert!(played.calls[4].contains("will not answer your question \"What is your Street?\""), "{}", played.calls[4]);
}

#[test]
fn a_question_is_answered_by_hand_on_the_page_and_nobody_looks_on() {
    let played = Run::on(renewal(&[(32, "Licence number")]), vec![], &[ASKS, DONE]).deciding(&[PICKS]).play(|told, state| {
        if let Told::Paused(message) = told {
            assert_eq!(message, "What is your licence number?");
            state.now = sent();
            return Some(RunCommand::Continue);
        }
        open(told).and_then(|form| replies(form, FormReply::ByHand))
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.states(), [Some((1, FormState::Open)), Some((1, FormState::ByHand)), None]);
    assert!(played.saw_nothing_before(&sent().url), "{:?}", played.calls);
    assert!(played.calls[1].contains(HEARD), "{}", played.calls[1]);
}

/// The run went on to another page: what they began to type still goes to the same site, by its key.
#[test]
fn a_form_whose_page_is_left_stays_up_and_its_answer_is_typed_by_its_key() {
    let mut steps = 0;
    let run = Run::on(renewal(&[(32, "Licence number")]), vec![], &[ASKS_ON, WAITS, WAITS, WAITS, WAITS, WAITS, DONE]).deciding(&[PICKS]);
    let played = run.play(move |told, state| {
        if let Told::Progress(_) = told {
            steps += 1;
            if steps == 2 {
                state.now = Shows::new("https://permits.example/help", "What a licence number is.", &[]);
            }
        }
        open(told).filter(|form| form.button.is_empty()).and_then(|form| fills(form, &[("Licence number", NUMBER)]))
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    let forms = played.forms();
    let moved = forms[1].as_ref().unwrap();
    assert_eq!((moved.id.number, moved.state, moved.fields[0].id.as_str(), moved.after_change), (1, FormState::Open, "1", false));
    assert!(played.state.filled.is_empty() && played.calls.last().unwrap().contains("DONE") == false);
    assert!(played.calls.join("\n").contains("type it with \"vault\": \"detail_1\""));
}

/// What is typed while a model thinks goes in before what it planned: that was planned for the page without it.
#[test]
fn what_is_typed_during_a_call_comes_before_the_planned_step() {
    const RESTS: &str = r#"{"status":"working","message":"Giving it a moment.","actions":[{"kind":"wait","seconds":7}]}"#;
    const CLICKS: &str = r#"{"status":"working","message":"Sending it.","actions":[{"kind":"click","target":93,"label":"Send the renewal","commit":"next"}]}"#;
    let run = Run::on(renewal(&[(32, "Licence number")]), vec![Then::Gone(sent())], &[ASKS_ON, RESTS, CLICKS, DONE]).deciding(&[PICKS]);
    // They fill it in when the run tells what it is about to do, which is after the call and before the step.
    let mut form = None;
    let played = run.play(move |told, state| {
        if let Some(shown) = open(told) {
            form = Some(shown.clone());
        }
        if matches!(told, Told::Progress(said) if said == "Giving it a moment.") && state.filled.is_empty() {
            return fills(form.as_ref()?, &[("Licence number", NUMBER)]);
        }
        None
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    let clicks = played.state.acted.iter().filter(|action| matches!(action.kind, Kind::Click { .. })).count();
    assert!(!played.did(2), "what was planned before does not go out: {:?}", played.state.acted);
    assert_eq!((played.state.filled.len(), clicks), (1, 1), "{:?}", played.state.acted);
    assert_eq!(played.states().last(), Some(&Some((1, FormState::Done))), "its page is gone once the run sent it: {:?}", played.states());
}

#[test]
fn a_page_in_the_open_gets_no_form_and_the_question_keeps_its_card() {
    let mut page = renewal(&[(32, "Licence number")]);
    page.url = "http://permits.example/renew".into();
    page.forms[0].url = page.url.clone();
    let played = Run::on(page, vec![], &[ASKS, DONE]).deciding(&[PICKS]).play(|told, _| {
        let Told::Question(question) = told else { return None };
        Some(RunCommand::Private { id: question.id.clone(), key: "licence_number".into(), label: "Licence number".into(), value: NUMBER.into() })
    });
    assert!(played.result.is_ok() && played.forms().is_empty(), "{:?}", played.state.told);
    assert!(played.calls[1].contains("\"licence_number\""), "{}", played.calls[1]);
}

#[test]
fn a_question_answered_on_its_card_takes_the_form_away() {
    let run = Run::on(renewal(&[(32, "Licence number")]), vec![], &[ASKS, DONE]).deciding(&[PICKS]);
    let mut asked = String::new();
    let played = run.play(move |told, _| {
        if let Told::Question(question) = told {
            asked = question.id.clone();
        }
        open(told).map(|_| RunCommand::Skip { id: asked.clone() })
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.states().last(), Some(&None), "{:?}", played.states());
}

/// The run asked for something it may read, and the person would rather it did not.
#[test]
fn an_ordinary_question_is_answered_in_the_form_when_the_person_says_so() {
    let asks: &'static str = Box::leak(ASKS.replace("\"private\":true", "\"private\":false").into_boxed_str());
    let run = Run::on(renewal(&[(32, "Licence number")]), vec![Then::Gone(sent())], &[asks, DONE]).deciding(&[PICKS, ("e1", &["nothing"])]);
    let mut asked = String::new();
    let played = run.play(move |told, state| match told {
        Told::Question(question) => {
            assert!(!question.private);
            asked = question.id.clone();
            None
        }
        Told::Awaiting(_) => Some(RunCommand::Privately { id: asked.clone() }),
        told => types(told, state),
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    let forms = played.forms();
    let first = forms[0].as_ref().unwrap();
    assert_eq!((first.asks.len(), first.fields[0].private, first.sends), (1, true, true));
    assert_eq!(played.states(), [FormState::Open, FormState::Filling, FormState::Sent, FormState::Done].map(|state| Some((1, state))));
    assert_eq!(questions(&played.state.told).len(), 1, "it is not asked again");
    assert!(played.saw_nothing_before(&sent().url), "no model is called for it: {:?}", played.calls);
    assert!(played.calls[1].contains(HEARD) && !played.was_told(NUMBER), "{}", played.calls[1]);
}

/// They say so while a model thinks: what it planned goes out, and is not thought of anew.
#[test]
fn a_question_put_into_the_form_during_a_call_keeps_the_planned_step() {
    let asks: &'static str = Box::leak(ASKS_ON.replace("\"private\":true", "\"private\":false").into_boxed_str());
    const RESTS: &str = r#"{"status":"working","message":"Giving it a moment.","actions":[{"kind":"wait","seconds":7}]}"#;
    let mut asked = String::new();
    let played = Run::on(renewal(&[(32, "Licence number")]), vec![], &[asks, RESTS, WAITS, DONE]).deciding(&[PICKS]).play(move |told, state| match told {
        Told::Question(question) => {
            asked = question.id.clone();
            None
        }
        Told::Progress(said) if said == "Giving it a moment." => Some(RunCommand::Privately { id: asked.clone() }),
        told => types(told, state),
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert!(played.did(2), "what was planned goes out: {:?}", played.state.acted);
    assert_eq!(played.state.filled.len(), 1);
    assert!(!played.was_told(NUMBER));
}

/// The run stopped for something else, with its question still open: what is given in the form lets it go on.
#[test]
fn a_run_that_stopped_goes_on_with_what_the_form_was_given() {
    const STOPS: &str = r#"{"status":"need_person","message":"There are two permits.","stop":{"reason":"decision","problem":"There are two permits.","action":"Say which one."},"actions":[]}"#;
    let run = Run::on(renewal(&[(32, "Licence number")]), vec![], &[ASKS_ON, STOPS, DONE]).deciding(&[PICKS]);
    let mut form = None;
    let played = run.play(move |told, _| {
        if let Some(shown) = open(told) {
            form = Some(shown.clone());
        }
        if matches!(told, Told::Paused(_)) { fills(form.as_ref()?, &[("Licence number", NUMBER)]) } else { None }
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.state.filled.len(), 1);
    let next = &played.calls[2];
    assert!(next.contains(HEARD) && next.contains("You stopped the run"), "{next}");
}
