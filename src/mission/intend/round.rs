//! What the person does with a card of several questions (`protocol::Round`), turned into the message they could have typed.

use super::{Effects, Refusal, refuse, told_answer};
use crate::{
    mission::protocol::{Again, Ask, AskId, AskKind, Change, MissionSnapshot, Pick, Round, RoundAct, RunCommand, RunState},
    run::Question,
};

pub(super) fn act(mission: &MissionSnapshot, id: &AskId, act: RoundAct) -> Effects {
    match act {
        RoundAct::Answer { picks } => match open(mission, id) {
            Some(round) => answer(mission, round, &picks),
            None => refuse(Refusal::NotOpen),
        },
        RoundAct::LetSidChoose => let_sid_choose(mission, id),
        RoundAct::Change => change(mission, id),
    }
}

/// An answer given to one question of a card, as a view that draws them one by one gives it: the card is answered with the last of them.
pub(super) fn answer_one(mission: &MissionSnapshot, round: &Round, ask: &Ask, text: &str) -> Effects {
    let mut picks = round.picks.clone();
    picks.resize(round.asks.len(), Pick::default());
    if let Some(at) = round.asks.iter().position(|id| *id == ask.id) {
        let text = text.trim();
        let offered = ask.question.options.iter().any(|choice| choice.label == text);
        picks[at] = if offered { Pick::label(text) } else { Pick::words_of_their_own(text) };
        if picks[at].is_empty() {
            return Effects::default();
        }
    }
    if picks.iter().any(Pick::is_empty) {
        return Effects { changes: vec![Change::Picked { round: round.id.clone(), picks }], ..Effects::default() };
    }
    answer(mission, round, &picks)
}

fn open<'a>(mission: &'a MissionSnapshot, id: &AskId) -> Option<&'a Round> {
    mission.rounds.iter().find(|round| round.id == *id && round.is_open())
}

/// The card answered in full. The answer goes out as the person's next message, and allows nothing.
fn answer(mission: &MissionSnapshot, round: &Round, picks: &[Pick]) -> Effects {
    let questions: Vec<&Question> = mission.questions_of(round).map(|ask| &ask.question).collect();
    let picks: Vec<Pick> = questions.iter().zip(picks).map(|(question, pick)| pick.fit(question)).collect();
    if picks.len() < questions.len() || picks.iter().any(Pick::is_empty) {
        return refuse(Refusal::NotOpen);
    }
    let waits = mission.waits_for(round);
    if mission.run.is_running() && !waits {
        // The run that asked has not quite ended, or the one whose answer they change: two would be on at once.
        return refuse(Refusal::Busy);
    }
    // The turn that asked is not always the one before this message: the person changed their answer, or the run it was to begin or that
    // waited for it is over. Then the answer says what it answers.
    let far = round.again.is_some() || (round.waits && !waits);
    let text = message(&questions, &picks, far);
    let mut effects = Effects { changes: vec![Change::Picked { round: round.id.clone(), picks }], ..Effects::default() };
    if waits {
        effects.changes.push(Change::Said { text: text.clone() });
        // By the card's name, so that a "yes" picked on it is never taken for leave to something else the run asked (`on_a_card`).
        effects.commands.push(RunCommand::Answer { id: round.id.id.clone(), text, allow: None });
    } else {
        effects.begin = Some(text);
        effects.answers = true;
    }
    effects
}

/// The answers in words the person could have typed: the answer alone to the only question, each question with its answer to several.
fn message(questions: &[&Question], picks: &[Pick], named: bool) -> String {
    if let ([_], [pick], false) = (questions, picks, named) {
        return pick.words();
    }
    questions.iter().zip(picks).map(|(question, pick)| format!("{} {}", question.text, pick.words())).collect::<Vec<_>>().join("\n")
}

/// Sid takes the answers it recommends. A run that asked in passing goes on with its own already: it is told nothing, unless there is
/// nothing left it can do without the answer.
fn let_sid_choose(mission: &MissionSnapshot, id: &AskId) -> Effects {
    let recommended = |ask: &Ask| ask.question.recommended().map(|choice| choice.label.clone());
    if let Some(round) = open(mission, id) {
        let picks: Option<Vec<Pick>> = mission.questions_of(round).map(|ask| recommended(ask).map(Pick::label)).collect();
        return picks.map_or_else(|| refuse(Refusal::NotOpen), |picks| answer(mission, round, &picks));
    }
    let asked = mission.open_ask(id).filter(|ask| ask.kind == AskKind::Reply);
    match asked.and_then(|ask| Some((ask, recommended(ask)?))) {
        Some((ask, label)) if mission.run == (RunState::Awaiting { ask: id.clone() }) => told_answer(ask, label, None),
        Some((ask, _)) => Effects { changes: vec![Change::Skipped { ask: ask.id.clone() }], ..Effects::default() },
        None => refuse(Refusal::NotOpen),
    }
}

/// The run the answer began stops, having done nothing, and the card opens again.
fn change(mission: &MissionSnapshot, id: &AskId) -> Effects {
    if !mission.rounds.iter().any(|round| round.id == *id && mission.can_change(round)) {
        return refuse(Refusal::NotOpen);
    }
    Effects { changes: vec![Change::Reopened { round: id.clone(), why: Again::Changed }], stop: true, ..Effects::default() }
}
