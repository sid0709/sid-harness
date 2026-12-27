//! The form of a run, on a site made up for it: what the person sees of it, what becomes of what they type, and what the run hears.

use super::*;
use crate::forms::{CardPart, FieldKind, Filling, FormField, PageForm};
use crate::task::Autonomy;

mod asked;
mod called;
mod card;
mod site;
use site::{HOME, Run, Shows, State, Then, field, fills, form, open, replies};

const SIGN_IN: &str = r#"{"status":"need_person","message":"The site asks for your sign-in.","stop":{"reason":"credentials","problem":"The site asks for your sign-in.","action":"Sign in on the page."},"actions":[]}"#;
const DONE: &str = r#"{"status":"done","answer":"Visible result.","message":"Done.","actions":[]}"#;
const HEARD: &str = "While the run waited, the person worked on the page for what you handed them: The site asks for your sign-in.";
const INSIDE: &str = "https://permits.example/orders";
const NAME: &str = "robin.reed";
const WORD: &str = "Quiet-Harbour-7";
const TYPED: [(&str, &str); 2] = [("E-mail", NAME), ("Password", WORD)];

fn sign_in() -> PageForm {
    form(1, HOME, &[field(11, FieldKind::Username, "E-mail"), field(12, FieldKind::Password, "Password")], "Sign in")
}

fn at_the_door() -> Shows {
    Shows::new(HOME, "Sign in to go on.", &[sign_in()])
}

fn inside() -> Shows {
    Shows::new(INSIDE, "Hello robin.reed. Your word is Quiet-Harbour-7.", &[])
}

/// A run that hands the sign-in over and is done after it.
fn signs_in(then: Vec<Then>) -> Run {
    Run::on(at_the_door(), then, &[SIGN_IN, DONE])
}

/// The person who fills in every form they are shown.
fn types(told: &Told, _: &mut State) -> Option<RunCommand> {
    open(told).and_then(|form| fills(form, &TYPED))
}

#[test]
fn what_is_typed_goes_into_the_page_and_the_run_goes_on() {
    let played = signs_in(vec![Then::Gone(inside())]).play(types);
    assert_eq!(played.result.as_deref(), Ok("Visible result."));
    let forms = played.forms();
    let first = forms[0].as_ref().unwrap();
    assert_eq!((first.goes_to.as_str(), first.sends, first.button.as_str(), first.fields.len(), first.asks.len()), (HOME, true, "Sign in", 2, 0));
    assert_eq!(played.states(), [FormState::Open, FormState::Filling, FormState::Sent, FormState::Done].map(|state| Some((1, state))));
    let typed = TYPED.map(|(name, words)| (name.to_owned(), words.to_owned())).to_vec();
    assert_eq!(played.state.filled, [(typed, true)], "typed and sent in one step");
    assert_eq!(played.paused(), (1, 1));
    assert!(played.saw_nothing_before(INSIDE), "{:?}", played.calls);
    assert!(played.calls[1].contains(HEARD), "{}", played.calls[1]);
    assert!(!played.was_told(WORD) && played.calls[1].contains("[private]"), "{}", played.calls[1]);
    // The site shows the name on every page, and the run needs it there.
    assert!(played.calls[1].contains("Hello robin.reed"), "{}", played.calls[1]);
}

/// A view that has no card for it changes nothing at all: not even the page is asked for its forms.
#[test]
fn with_no_card_for_it_the_page_is_handed_over_as_ever() {
    let mut run = signs_in(vec![]);
    run.form_wait = None;
    let played = run.play(|told, state| {
        matches!(told, Told::Paused(_)).then(|| {
            state.now = inside();
            RunCommand::Continue
        })
    });
    assert!(played.result.is_ok() && played.forms().is_empty() && played.state.asked_forms == 0);
    assert!(played.calls[1].contains(HEARD), "{}", played.calls[1]);
}

#[test]
fn a_wrong_word_is_asked_for_again_and_the_next_page_goes_on_with_the_form() {
    let code = form(2, "https://permits.example/code", &[field(21, FieldKind::Code, "Code")], "Verify");
    let next = Shows::new("https://permits.example/code", "We sent a code.", &[code]);
    let played = signs_in(vec![Then::Again, Then::Next(next), Then::Gone(inside())]).play(|told, _| open(told).and_then(|form| fills(form, &[("E-mail", NAME), ("Password", WORD), ("Code", "482913")])));
    assert!(played.result.is_ok());
    use FormState::{Done, Filling, Open, Sent};
    let states = [(1, Open), (1, Filling), (1, Sent), (1, Open), (1, Filling), (1, Sent), (2, Open), (2, Filling), (2, Sent), (2, Done)];
    assert_eq!(played.states(), states.map(Some));
    let forms = played.forms();
    let of = |at: usize| forms[at].as_ref().unwrap();
    assert_eq!((of(3).again, of(6).follows, of(6).again, of(6).goes_to.as_str()), (1, 1, 0, "https://permits.example/code"));
    assert_eq!((played.saw_nothing_before(INSIDE), played.paused()), (true, (1, 1)), "the run looks at none of the pages between");
    assert!(!played.was_told("482913") && !played.was_told(WORD));
    assert!(played.calls[1].contains("Hello robin.reed"), "the name of the first page is let go of too: {}", played.calls[1]);
}

#[test]
fn a_page_that_does_not_take_it_and_one_that_is_lost() {
    let mut run = signs_in(vec![Then::Lost(inside())]);
    run.state.fills.push_back(Filling::NotTaken { field: 12 });
    let played = run.play(types);
    use FormState::{Filling as Fills, NotTaken, Open, Sent};
    assert_eq!(played.states(), [Some((1, Open)), Some((1, Fills)), Some((1, NotTaken)), Some((1, Fills)), Some((1, Sent)), None], "nothing is kept of what nobody saw taken");
    assert!(played.result.is_ok() && played.calls[1].contains(HEARD) && !played.was_told(WORD));
    assert!(!played.was_told(NAME), "whether the form is gone is not known: {}", played.calls[1]);
}

#[test]
fn a_page_that_changed_gets_nothing_typed() {
    // At the moment it is filled in, another site's page stands there with a form of its own.
    let other = Shows::new("https://other.example/in", "Sign in.", &[form(1, "https://other.example/in", &[field(11, FieldKind::Username, "E-mail"), field(12, FieldKind::Password, "Password")], "Sign in")]);
    let moved = other.clone();
    let played = signs_in(vec![Then::Gone(inside())]).play(move |told, state| {
        let form = open(told)?;
        if form.id.number == 1 {
            state.now = moved.clone();
        }
        fills(form, &TYPED)
    });
    let forms = played.forms();
    let anew = forms[2].as_ref().unwrap();
    assert_eq!((anew.id.number, anew.after_change, anew.goes_to.as_str(), anew.state), (2, true, "https://other.example/in", FormState::Open));
    assert_eq!(played.state.filled.len(), 1, "the first was typed nowhere");
    // The page has no form any more: it is the person's.
    let played = signs_in(vec![]).play(|told, state| match told {
        Told::Form(Some(form)) if form.state == FormState::Changed => {
            state.now = inside();
            Some(RunCommand::Continue)
        }
        told => {
            let form = open(told)?;
            state.now = Shows::new(HOME, "One moment.", &[]);
            fills(form, &TYPED)
        }
    });
    assert!(played.result.is_ok() && played.state.filled.is_empty());
    use FormState::{Changed, Filling as Fills, Open};
    assert_eq!(played.states(), [Some((1, Open)), Some((1, Fills)), Some((1, Changed)), None]);
    assert_eq!(played.paused(), (1, 1), "it is one wait");
    assert!(played.calls[1].contains(HEARD) && played.calls[1].contains(WORD), "what was never typed is not held: {}", played.calls[1]);
}

/// The person who does it on the page says so when they are done; in auto mode the page tells.
#[test]
fn by_hand_nobody_looks_on() {
    for (autonomy, unasked) in [(Autonomy::Ask, false), (Autonomy::Auto, false), (Autonomy::Ask, true), (Autonomy::Auto, true)] {
        let mut run = signs_in(vec![]);
        run.autonomy = autonomy;
        let played = run.play(move |told, state| {
            if let Told::Form(Some(form)) = told
                && form.state == FormState::ByHand
            {
                state.now = inside();
                return (autonomy == Autonomy::Ask).then_some(RunCommand::Continue);
            }
            let form = open(told)?;
            if unasked {
                // They type into the page's own field and say nothing.
                state.now.forms[0].fields[1].holds = 3;
                return None;
            }
            replies(form, FormReply::ByHand)
        });
        assert!(played.result.is_ok(), "{autonomy:?}");
        assert_eq!(played.states(), [Some((1, FormState::Open)), Some((1, FormState::ByHand)), None], "{autonomy:?} {unasked}");
        assert_eq!((played.saw_nothing_before(INSIDE), played.paused()), (true, (1, 1)), "{autonomy:?} {unasked}: {:?}", played.state.told);
        assert!(played.calls[1].contains(HEARD), "{}", played.calls[1]);
    }
}

/// In auto mode a sign-in that the person did on the page, whatever they typed there, is seen by code though the form is still up.
#[test]
fn in_auto_mode_a_page_that_is_past_the_form_takes_it_away() {
    let mut run = signs_in(vec![]);
    run.autonomy = Autonomy::Auto;
    let played = run.play(|told, state| {
        if open(told).is_some() {
            state.now = inside();
        }
        None
    });
    assert!(played.result.is_ok() && played.calls[1].contains(HEARD));
    assert_eq!(played.states().last(), Some(&None));
    assert_eq!(played.paused(), (1, 1));
}

#[test]
fn a_form_that_is_left_ends_the_run_for_it_and_does_not_come_again() {
    let mut paused = 0;
    let run = Run::on(at_the_door(), vec![], &[SIGN_IN, SIGN_IN, DONE]);
    let played = run.play(move |told, state| {
        if let Some(form) = open(told) {
            return replies(form, FormReply::Skip);
        }
        let Told::Paused(_) = told else { return None };
        paused += 1;
        // The first is the form's, the second the run's end for it, the third the page handed over once more, with no form.
        if paused == 3 {
            state.now = inside();
        }
        (paused > 1).then_some(RunCommand::Continue)
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.states(), [Some((1, FormState::Open)), None]);
    assert_eq!(played.paused(), (3, 3), "{:#?}", played.state.told);
    assert!(played.calls[1].contains("You stopped the run"), "{}", played.calls[1]);
}

#[test]
fn a_word_in_the_chat_takes_the_form_away_and_the_run_reads_it() {
    let played = signs_in(vec![]).play(|told, _| open(told).map(|_| RunCommand::Message { text: "Use the page without an account".into() }));
    assert_eq!((played.states(), played.paused()), (vec![Some((1, FormState::Open)), None], (1, 1)));
    assert!(played.calls[1].contains("Use the page without an account"), "{}", played.calls[1]);
}

/// Making an account needs leave, and it is asked for before anything private is.
#[test]
fn leave_is_asked_before_the_form_comes() {
    for (yes, asks) in [(true, "nothing"), (false, "nothing")] {
        let join = form(1, HOME, &[field(11, FieldKind::Username, "E-mail"), field(12, FieldKind::NewPassword, "Password")], "Join");
        let run = Run::on(Shows::new(HOME, "Make an account.", &[join]), vec![Then::Gone(inside())], &[SIGN_IN, DONE]).deciding(&[("e1", &["create_account", "nothing"])]);
        let played = run.play(move |told, state| match told {
            Told::Question(question) => {
                assert!(question.allows.is_some() && state.told.iter().all(|told| !matches!(told, Told::Form(_))), "{asks}");
                Some(RunCommand::Answer { id: question.id.clone(), text: if yes { "Yes" } else { "No" }.into(), allow: Some(yes) })
            }
            told => {
                let form = open(told)?;
                assert_eq!(form.sends, yes);
                fills(form, &TYPED)
            }
        });
        assert!(played.result.is_ok());
        assert_eq!(played.state.filled[0].1, yes, "pressed only with their leave");
        assert_eq!(played.paused(), (1, 1));
        let heard = &played.calls[1];
        assert!(heard.contains(HEARD) && !heard.contains("plan that click again"), "a second press would make a second account: {heard}");
        assert_eq!(heard.contains("does not allow the run to create an account"), !yes, "{heard}");
    }
}

/// Filled in and not sent, it stands in the page until the run has sent it.
#[test]
fn what_is_only_filled_in_is_done_once_its_form_is_gone() {
    let mut door = sign_in();
    door.button = None;
    let run = Run::on(Shows::new(HOME, "Sign in to go on.", &[door]), vec![], &[SIGN_IN, r#"{"status":"working","message":"On.","actions":[{"kind":"wait","seconds":1}]}"#, DONE]);
    let played = run.play(|told, state| {
        if matches!(told, Told::Progress(said) if said == "On.") {
            state.now = inside();
        }
        open(told).and_then(|form| fills(form, &TYPED))
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.states()[..3], [FormState::Open, FormState::Filling, FormState::Filled].map(|state| Some((1, state))));
    assert!(!played.forms()[0].as_ref().unwrap().sends && !played.state.filled[0].1);
    assert!(!played.was_told(WORD) && played.calls[1].contains(HEARD));
}

/// Nobody comes: the run ends for it as it always did.
#[test]
fn nobody_is_waited_for_forever() {
    let mut run = signs_in(vec![]);
    run.form_wait = Some(Duration::from_millis(80));
    let mut paused = 0;
    let played = run.play(move |told, _| {
        paused += u32::from(matches!(told, Told::Paused(_)));
        // The run's end for it is the second pause.
        (paused == 2 && matches!(told, Told::Paused(_))).then_some(RunCommand::Message { text: "never mind".into() })
    });
    assert_eq!(played.states(), [Some((1, FormState::Open)), None]);
    assert!(played.calls[1].contains("You stopped the run") && played.calls[1].contains("never mind"), "{}", played.calls[1]);
}
