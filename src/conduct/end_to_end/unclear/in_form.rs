//! A run whose person has both cards: what they give in the secure form is a word of theirs, and it does something on the page.

use super::{
    super::in_private::{
        Does, SENT, SHEET,
        counter::{Counter, Office, Stage},
        fills, open,
    },
    *,
};
use crate::mission::{FormReply, FormState, SecureForm};

const ASKS_ON: &str = r#"{"status":"working","message":"Reading on.","question":{"text":"What is your licence number?","about":"Licence number","options":null,"private":true},"actions":[{"kind":"scroll","dy":300}]}"#;
const SENDS: &str = r#"{"status":"working","message":"Sending it.","actions":[{"kind":"click","target":4,"label":"Send the renewal","commit":"send","check":"the page confirms the renewal"}]}"#;
const MET: &[&str] = &["0.97"];
const MATTERS: &[(&str, &[&str])] =
    &[("r1", MET), ("s0", MET), ("s1", MET), ("supported", MET), ("matches", MET), ("matters", MET), ("e1", &["nothing"]), ("reply", &["other"]), ("q1", &["Licence number"])];

/// A run that asks for a number while it reads on, and is found to be unclear only once `does` was done with the form.
fn found_late(name: &str, does: fn(&SecureForm) -> Option<Does>) -> Played {
    let mut clients = Scripted::new("act", "{}", &Arc::default());
    (clients.sheet, clients.step, clients.reads) = (SHEET, SENT, MATTERS);
    clients.before.lock().unwrap().extend([ASKS_ON, SENDS].map(str::to_owned));
    let mut run = Run::with(name, "Renew my parking permit", clients, Judge::says(UNCLEAR).after_looks(2), Waits::Step(1));
    let office = Arc::new(Mutex::new(Office { stage: Stage::Renewal, ..Office::default() }));
    run.lines.host = Box::new(Counter { cards: Cards { secure_form: true, unclear: true }, seen: run.seen.clone(), office });
    let person = run.person.clone();
    run.hearing(move |told| {
        if let Some(Does::Form(id, reply)) = open(told).and_then(does) {
            person.send(RunCommand::Form { id, reply }).expect("the run hears the person");
        }
    })
    .play()
}

#[test]
fn who_gave_a_detail_is_not_asked_what_they_meant() {
    let played = found_late("form-given", fills);
    assert_eq!(played.judge.shown().len(), 1);
    assert!(played.asked().is_none(), "{:#?}", played.told);
    assert!(played.result.is_ok(), "{:?}", played.result);
    let at = |is: &dyn Fn(&Told) -> bool| played.told.iter().position(is).unwrap_or_else(|| panic!("{:#?}", played.told));
    // Typing it did something: the answer that a run was begun by cannot be changed from here on.
    let typed = at(&|told| matches!(told, Told::Form(Some(form)) if form.state == FormState::Filled));
    let acted = at(&|told| matches!(told, Told::Reached(Reached::Acted)));
    let sends = at(&|told| matches!(told, Told::Progress(line) if line == "Sending it."));
    assert!(typed < acted && acted < sends, "{typed}, {acted}, {sends}");
}

#[test]
fn who_leaves_the_form_is_not_asked_either() {
    let played = found_late("form-left", |form| Some(Does::Form(form.id, FormReply::Skip)));
    assert!(played.judge.shown().len() == 1 && played.asked().is_none(), "{:#?}", played.told);
}
