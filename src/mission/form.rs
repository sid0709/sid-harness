//! The run's secure form in a mission: what comes of what the person does with it, and what its questions come to. What they type is no
//! `Intent`: an intent can be saved and sent on, and their words cannot (`Sealed`).

use super::protocol::{AskId, AskState, Change, FormId, FormReply, FormState, MissionSnapshot, RunCommand, SecureForm};
use super::{Effects, PieceId, Refusal};

/// What a question's card says once the person gave its answer through the form or on the page.
const FILLED_IN: &str = "Filled in by you.";

/// What the person did with the form `id` comes to for `mission` as it is now. The run is told it in the command, which holds
/// the only copy of their words here. Refused (`NotOpen`) for a form that is not the one shown, or does not take this now.
pub fn fill_in(mission: &MissionSnapshot, id: FormId, reply: FormReply) -> Effects {
    let Some(form) = mission.form.as_ref().filter(|form| form.id == id && mission.run.is_running() && fits(form.state, &reply)) else {
        return Effects { refused: Some(Refusal::NotOpen), ..Effects::default() };
    };
    let turned = |state| Change::Form { form: Some(SecureForm { state, ..form.clone() }) };
    let changes = match &reply {
        FormReply::Fill { values } if values.iter().all(|(_, words)| words.is_empty()) => return Effects::default(),
        FormReply::Fill { .. } => vec![turned(FormState::Filling)],
        FormReply::ByHand => vec![turned(FormState::ByHand)],
        FormReply::Skip => form.asks.iter().map(|ask| Change::Skipped { ask: ask.clone() }).chain([Change::Form { form: None }]).collect(),
    };
    Effects { changes, commands: vec![RunCommand::Form { id, reply }], ..Effects::default() }
}

fn fits(state: FormState, reply: &FormReply) -> bool {
    match reply {
        FormReply::Fill { .. } => state.takes_words(),
        FormReply::Skip => state.is_open(),
        FormReply::ByHand => state.is_open() && state != FormState::ByHand,
    }
}

impl MissionSnapshot {
    /// Whether the person answers this question in the run's form, and not where it is asked.
    pub fn is_in_form(&self, ask: &AskId) -> bool {
        self.form.as_ref().is_some_and(|form| form.asks.contains(ask))
    }

    /// Whether the run that is on can take this question into its form: one for a detail, still open, that the run itself asks. A piece of the
    /// task that is worked on beside others has no form, and its question is answered on its card.
    pub fn can_go_into_form(&self, ask: &AskId) -> bool {
        let is_its_own = self.run.is_running() && ask.leg == self.leg && PieceId::asking(&ask.id).is_none();
        is_its_own && self.open_ask(ask).is_some_and(|ask| ask.kind.is_detail())
    }

    /// The form as the run told it. A question it answers is closed when its answer is given, with no word of it in the chat; one that is no
    /// longer in the same form was left empty.
    pub(super) fn form_told(&mut self, form: &Option<SecureForm>) {
        if let Some(form) = form {
            let left = self.form.iter().filter(|old| old.id == form.id).flat_map(|old| &old.asks).filter(|ask| !form.asks.contains(ask));
            let left: Vec<_> = left.cloned().collect();
            for ask in self.asks.iter_mut().filter(|ask| ask.state == AskState::Open) {
                if left.contains(&ask.id) {
                    ask.state = AskState::Skipped;
                } else if form.state.is_given() && form.asks.contains(&ask.id) {
                    ask.state = AskState::Answered { card: FILLED_IN.to_owned() };
                }
            }
        }
        self.form.clone_from(form);
    }
}
