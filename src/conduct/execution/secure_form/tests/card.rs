//! The form for a payment card: the run asks for one part of it at a time, and the person gives the whole of it once.

use super::*;
use crate::run::Question;

const NUMBER: &str = r#"{"status":"need_person","message":"The permit is paid by card.","question":{"text":"What is your card number?","about":"Card number","options":null,"private":true},"stop":{"reason":"missing_detail","problem":"The permit is paid by card.","action":"Give it in the chat."},"actions":[]}"#;
const NUMBER_ON: &str = r#"{"status":"working","message":"Reading on.","question":{"text":"What is your card number?","about":"Card number","options":null,"private":true},"actions":[{"kind":"wait","seconds":1}]}"#;
const CODE_ON: &str = r#"{"status":"working","message":"Reading on.","question":{"text":"What is its security code?","about":"Security code","options":null,"private":true},"actions":[{"kind":"wait","seconds":1}]}"#;
const WAITS: &str = r#"{"status":"working","message":"Reading on.","actions":[{"kind":"wait","seconds":1}]}"#;
const HOLDER: &str = "Robin Reed";
const CARD: [(&str, &str); 4] = [("Name on card", HOLDER), ("Card number", "4000 0566 5566 5556"), ("Expires", "11/31"), ("CVC", "9047")];

fn till() -> Shows {
    let card = |id: u64, part: CardPart, name: &str| FormField { card: Some(part), ..field(id, FieldKind::Card, name) };
    let fields = [card(52, CardPart::Holder, "Name on card"), card(53, CardPart::Number, "Card number"), card(54, CardPart::Expiry, "Expires"), card(55, CardPart::Code, "CVC")];
    Shows::new(HOME, "Pay for your permit.", &[form(5, HOME, &fields, "Pay 90 €")])
}

fn asked(told: &Told) -> Option<&Question> {
    if let Told::Question(question) = told { Some(question) } else { None }
}

#[test]
fn a_card_is_given_once_and_paying_is_left_to_the_run() {
    let run = Run::on(till(), vec![], &[NUMBER, DONE]).deciding(&[("q1", &["Card number"]), ("e1", &["pay"])]);
    let played = run.play(|told, _| open(told).and_then(|form| fills(form, &CARD)));
    assert!(played.result.is_ok(), "{:?}", played.result);
    let forms = played.forms();
    let first = forms[0].as_ref().unwrap();
    assert_eq!(first.fields.iter().map(|field| field.card).collect::<Vec<_>>(), [Some(CardPart::Holder), Some(CardPart::Number), Some(CardPart::Expiry), Some(CardPart::Code)]);
    assert_eq!((first.asks.len(), first.sends), (1, false), "the form never pays");
    assert_eq!(played.states()[..3], [FormState::Open, FormState::Filling, FormState::Filled].map(|state| Some((1, state))));
    let typed = [("Name on card", HOLDER), ("Card number", "4000056655665556"), ("Expires", "11/31"), ("CVC", "9047")];
    assert_eq!(played.state.filled, [(typed.map(|(name, words)| (name.to_owned(), words.to_owned())).to_vec(), false)], "a number goes in as its digits");
    let heard = &played.calls[1];
    assert!(heard.contains("the person worked on the page for what you handed them: What is your card number? Go on from what the page shows now"), "{heard}");
    assert!(!heard.contains("will not answer"), "{heard}");
    for words in ["4000 0566 5566 5556", "4000056655665556", "11/31", "9047"] {
        assert!(!played.was_told(words), "{words}: {heard}");
    }
}

/// The run asks for the code while the form for the number is open: it is the same form, with the same fields, and both questions are answered
/// with it.
#[test]
fn a_question_for_another_part_of_the_card_changes_nothing_for_the_person() {
    let run = Run::on(till(), vec![], &[NUMBER_ON, CODE_ON, WAITS, DONE]).deciding(&[("q1", &["Card number", "CVC"])]);
    let played = run.play(|told, _| open(told).filter(|form| form.asks.len() == 2).and_then(|form| fills(form, &CARD)));
    assert!(played.result.is_ok(), "{:?}", played.result);
    let forms = played.forms();
    let (one, both) = (forms[0].as_ref().unwrap(), forms[1].as_ref().unwrap());
    assert_eq!((one.id, &one.fields), (both.id, &both.fields));
    assert_eq!(played.state.filled.len(), 1);
    let heard = played.calls.join("\n");
    assert!(heard.contains("handed them: What is your card number?") && heard.contains("handed them: What is its security code?"), "{heard}");
    assert!(!heard.contains("will not answer"), "{heard}");
}

#[test]
fn the_rest_of_the_card_is_not_asked_for_without_its_question() {
    let mut question = String::new();
    let played = Run::on(till(), vec![], &[NUMBER, DONE]).deciding(&[("q1", &["Card number"])]).play(move |told, _| {
        question = asked(told).map_or_else(|| question.clone(), |asked| asked.id.clone());
        open(told).map(|_| RunCommand::Skip { id: question.clone() })
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.states(), [Some((1, FormState::Open)), None]);
    assert!(played.state.filled.is_empty());
}

/// The page is gone, and with it the fields that nobody asked for: the run types the number by its key where a page asks for it.
#[test]
fn a_card_whose_page_is_left_is_asked_for_what_the_run_asked() {
    let mut steps = 0;
    let run = Run::on(till(), vec![], &[NUMBER_ON, WAITS, WAITS, WAITS, WAITS, WAITS, DONE]).deciding(&[("q1", &["Card number"])]);
    let played = run.play(move |told, state| {
        if let Told::Progress(_) = told {
            steps += 1;
            if steps == 2 {
                state.now = Shows::new("https://permits.example/help", "Which cards are taken.", &[]);
            }
        }
        open(told).filter(|form| form.button.is_empty()).and_then(|form| fills(form, &CARD))
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    let forms = played.forms();
    let (before, moved) = (forms[0].as_ref().unwrap(), forms[1].as_ref().unwrap());
    let ids = |form: &crate::mission::SecureForm| form.fields.iter().map(|field| (field.id.clone(), field.name.clone())).collect::<Vec<_>>();
    assert_eq!((ids(before)[1].clone(), before.fields.len()), (("1".into(), "Card number".into()), 4));
    assert_eq!(ids(moved), [("1".to_owned(), "Card number".to_owned())]);
    assert!(played.state.filled.is_empty());
    assert!(played.calls.join("\n").contains("privately, as their detail \"Card number\": type it with \"vault\": \"detail_1\""));
}
