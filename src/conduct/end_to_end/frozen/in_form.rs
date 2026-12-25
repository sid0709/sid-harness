//! Runs whose person has the secure form, and the runs that have no need of it: beside the small question of which form is meant, no model is
//! sent anything else than without it.

use std::sync::{Arc, Mutex};

use super::{
    super::in_private::{ASKS, Does, IN_ITS_FIELD, SENT, SHEET, SIGN_IN, counter::Counter, counter::Office, counter::Stage, fills, open},
    *,
};
use crate::mission::{FormReply, FormState};

/// A run at the office behind a sign-in, whose person does `person` when they are told something.
fn at_the_counter(name: &str, office: Office, replies: &[&str], kept: &Kept, mut person: impl FnMut(&Told, &mut Office) -> Option<Does> + Send + 'static) -> Scene {
    let mut clients = Scripted::new("act", "{}", &Arc::default());
    (clients.sheet, clients.step, clients.reads) = (SHEET, SENT, IN_ITS_FIELD);
    clients.before.lock().unwrap().extend(replies.iter().map(|reply| (*reply).to_owned()));
    let mut scene = Scene::new(name, "Renew my parking permit", clients, kept);
    let office = Arc::new(Mutex::new(office));
    scene.lines.host = Box::new(Counter { seen: scene.seen.clone(), office: office.clone() });
    let says = scene.person.clone();
    *scene.seen.hears.lock().unwrap() = Some(Box::new(move |told| {
        let command = match person(told, &mut office.lock().unwrap()) {
            Some(Does::Form(id, reply)) => RunCommand::Form { id, reply },
            Some(Does::Says(command)) => command,
            Some(Does::Stops) | None => return,
        };
        says.send(command).expect("the run hears the person");
    }));
    scene
}

/// Plays the run, and gives back how its forms stood, one after another.
fn states(scene: Scene) -> Vec<FormState> {
    let told = scene.seen.told.clone();
    scene.play();
    let told = told.lock().unwrap();
    told.iter().filter_map(|told| if let Told::Form(Some(form)) = told { Some(form.state) } else { None }).collect()
}

/// The person chooses the page over the form, signs in there and says nothing: in Auto the page tells.
pub(super) fn a_sign_in_by_hand_in_auto(kept: &Kept) {
    let by_hand = |told: &Told, office: &mut Office| match told {
        Told::Form(Some(form)) if form.state == FormState::ByHand => {
            office.sent_by_hand();
            None
        }
        told => open(told).map(|form| Does::Form(form.id, FormReply::ByHand)),
    };
    let mut scene = at_the_counter("form-hand", Office::default(), &[SIGN_IN, SIGN_IN, SENDS], kept, by_hand);
    scene.job.options.decides = true;
    assert_eq!(states(scene), [FormState::Open, FormState::ByHand]);
}

pub(super) fn a_sign_in_in_the_form(kept: &Kept) {
    let scene = at_the_counter("form-sign-in", Office { codes: true, ..Office::default() }, &[SIGN_IN, SIGN_IN, SENDS], kept, |told, _| open(told).and_then(fills));
    use FormState::{Done, Filling, Open, Sent};
    assert_eq!(states(scene), [Open, Filling, Sent, Open, Filling, Sent, Done]);
}

pub(super) fn a_private_detail_in_the_form(kept: &Kept) {
    let scene = at_the_counter("form-detail", Office { stage: Stage::Renewal, ..Office::default() }, &[ASKS, SENDS], kept, |told, _| open(told).and_then(fills));
    assert_eq!(states(scene), [FormState::Open, FormState::Filling, FormState::Filled, FormState::Done]);
}

/// A run that is not asked for anything private sends what it sends for a person who has no such form.
#[test]
fn a_run_with_no_need_of_the_form_sends_what_it_always_did() {
    const NO_NEED: &[&str] = &[
        "a detail asked for",
        "a human check passed in Auto",
        "a question that Auto does not ask",
        "a permission given",
        "a step the person follows",
        "a task on its schedule",
        "a choice left to the person, and made",
        "words said while the run works",
    ];
    for (name, play) in SCENES.iter().filter(|(name, _)| NO_NEED.contains(name)) {
        let (without, with) = (Kept::default(), Kept::for_a_person_with_the_form());
        play(&without);
        play(&with);
        let written = |kept: &Kept| {
            let mut book = Book::new();
            book.scene(name, kept);
            book.text().to_owned()
        };
        let (without, with) = (written(&without), written(&with));
        assert!(without == with, "{}", first_change(&without, &with));
    }
    assert_eq!(SCENES.iter().filter(|(name, _)| NO_NEED.contains(name)).count(), NO_NEED.len());
}
