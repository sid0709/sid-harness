//! The run's secure form in the mission: how it stands, and that it goes with its run.

use super::Script;
use crate::forms::FieldKind;
use crate::mission::{AskId, Change, FormId, FormState, SecureField, SecureForm, Told};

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

/// A mission kept before there was a form reads as one without, and one without is written as it was then.
#[test]
fn a_mission_with_no_form_is_kept_as_before() {
    let mut script = Script::new();
    script.begun("Look it up");
    let kept = serde_json::to_string(&script.mission).unwrap();
    assert!(!kept.contains("form"), "{kept}");
    assert_eq!(serde_json::from_str::<crate::mission::MissionSnapshot>(&kept).unwrap(), script.mission);
}
