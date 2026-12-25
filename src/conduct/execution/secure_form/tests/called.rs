//! What the person does with the form while the run reads its connected tools, one after another with no look at the page between.

use super::*;
use crate::resource::ResourceStatus;

const ASKS_ON: &str = r#"{"status":"working","message":"Reading on.","question":{"text":"What is your licence number?","about":"Licence number","options":null,"private":true},"actions":[{"kind":"wait","seconds":1}]}"#;
const READS: &str = r#"{"status":"working","message":"Reading both.","tool":null,"tools":[{"id":"calendar","argumentsJson":"{}"},{"id":"mail","argumentsJson":"{}"}],"actions":[]}"#;
const HEARD: &str = "the person worked on the page for what you handed them: What is your licence number?";
const NUMBER: &str = "KT 40-118";

/// A run that asks for a detail beside its work, and then reads two tools.
fn reads(asks: &'static str) -> Run {
    let page = form(3, HOME, &[field(32, FieldKind::Other, "Licence number")], "Send the renewal");
    let mut run = Run::on(Shows::new(HOME, "Renew your permit.", &[page]), vec![], &[asks, READS, DONE]).deciding(&[("q1", &["Licence number"])]);
    run.tools = vec!["Calendar", "Mail"];
    run
}

/// Whether the run says that it begins to read the first of them.
fn begins(told: &Told) -> bool {
    matches!(told, Told::Resources(events) if events.iter().any(|event| event.title == "Calendar" && event.status == ResourceStatus::Started))
}

/// The form as the person has it, when it can be filled in.
fn up(state: &State) -> Option<&SecureForm> {
    let last = state.told.iter().rev().find_map(|told| if let Told::Form(form) = told { Some(form.as_ref()) } else { None });
    last.flatten().filter(|form| form.state.takes_words())
}

#[test]
fn what_is_typed_while_a_tool_is_read_goes_into_the_page() {
    let played = reads(ASKS_ON).play(|told, state| begins(told).then(|| up(state).and_then(|form| fills(form, &[("Licence number", NUMBER)])))?);
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.state.filled, [(vec![("Licence number".to_owned(), NUMBER.to_owned())], false)]);
    assert_eq!(played.states()[..3], [FormState::Open, FormState::Filling, FormState::Filled].map(|state| Some((1, state))));
    let next = &played.calls[2];
    assert!(next.contains(HEARD) && next.contains("Calendar answered") && next.contains("Mail answered"), "the calls that were left are made: {next}");
    assert!(!played.was_told(NUMBER));
}

/// Were it not heard, the person would type into a page that the run goes on to look at.
#[test]
fn a_page_taken_over_by_hand_while_a_tool_is_read_is_not_looked_at() {
    let after = "https://permits.example/sent";
    let played = reads(ASKS_ON).play(move |told, state| {
        if let Told::Paused(_) = told {
            state.now = Shows::new(after, "Sent.", &[]);
            return Some(RunCommand::Continue);
        }
        if !begins(told) {
            return None;
        }
        let taken = up(state).and_then(|form| replies(form, FormReply::ByHand));
        // They begin to type at once, where the page shows it.
        state.now.says = format!("So far you wrote {NUMBER}.");
        taken
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.states(), [Some((1, FormState::Open)), Some((1, FormState::ByHand)), None]);
    assert!(played.calls[2].contains(HEARD) && played.calls[2].contains(after), "{}", played.calls[2]);
    assert!(!played.was_told(NUMBER), "{:?}", played.calls);
}

/// A call that waits for the person's leave says nothing of the page they have: the form stands by them until they are done.
#[test]
fn a_page_taken_over_by_hand_stays_theirs_while_a_call_waits_for_leave() {
    const POSTS: &str = r#"{"status":"working","message":"Posting it.","tool":{"id":"post","argumentsJson":"{}"},"actions":[]}"#;
    for done_first in [false, true] {
        let mut run = reads(ASKS_ON);
        (run.tools, run.replies) = (vec!["Post"], vec![ASKS_ON, POSTS, DONE]);
        let after = "https://permits.example/sent";
        let (mut leave, mut waits) = (String::new(), 0);
        let played = run.play(move |told, state| {
            if let Told::Question(question) = told
                && question.tool
            {
                leave = question.id.clone();
            }
            if !matches!(told, Told::Paused(_)) {
                return None;
            }
            waits += 1;
            if waits == 1 {
                let taken = up(state).and_then(|form| replies(form, FormReply::ByHand));
                state.now.says = format!("So far you wrote {NUMBER}.");
                taken
            } else if (waits == 2) == done_first {
                state.now = Shows::new(after, "Sent.", &[]);
                Some(RunCommand::Continue)
            } else {
                Some(RunCommand::Answer { id: leave.clone(), text: String::new(), allow: Some(true) })
            }
        });
        assert!(played.result.is_ok(), "{done_first}: {:?}", played.result);
        assert_eq!(played.states(), [Some((1, FormState::Open)), Some((1, FormState::ByHand)), None], "{done_first}");
        assert!(played.calls[2].contains(HEARD) && played.calls[2].contains(after) && played.calls[2].contains("Post answered"), "{done_first}: {}", played.calls[2]);
        assert!(!played.was_told(NUMBER), "{done_first}: {:?}", played.calls);
        let told = &played.state.told;
        let gone = told.iter().position(|told| matches!(told, Told::Form(None))).unwrap();
        let waited = told[..gone].iter().filter(|told| matches!(told, Told::Paused(_))).count();
        assert_eq!(waited, if done_first { 2 } else { 3 }, "{done_first}: {told:#?}");
    }
}

#[test]
fn a_form_that_is_left_while_a_tool_is_read_is_heard_of() {
    let played = reads(ASKS_ON).play(|told, state| begins(told).then(|| up(state).and_then(|form| replies(form, FormReply::Skip)))?);
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.states(), [Some((1, FormState::Open)), None]);
    assert!(played.calls[2].contains("will not answer your question \"What is your licence number?\""), "{}", played.calls[2]);
}

#[test]
fn a_question_put_into_the_form_while_a_tool_is_read_has_it_at_once() {
    let asks: &'static str = Box::leak(ASKS_ON.replace("\"private\":true", "\"private\":false").into_boxed_str());
    let mut asked = String::new();
    let played = reads(asks).play(move |told, state| match told {
        Told::Question(question) if !question.tool => {
            asked = question.id.clone();
            None
        }
        told if begins(told) && up(state).is_none() => Some(RunCommand::Privately { id: asked.clone() }),
        told => open(told).and_then(|form| fills(form, &[("Licence number", NUMBER)])),
    });
    assert!(played.result.is_ok(), "{:?}", played.result);
    assert_eq!(played.state.filled.len(), 1);
    assert!(played.calls[2].contains(HEARD) && !played.was_told(NUMBER), "{}", played.calls[2]);
}
