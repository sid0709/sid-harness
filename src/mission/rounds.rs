//! The cards of several questions applied to a mission's snapshot (`protocol::Round`): asked, picked from, opened again, and over.

use super::protocol::{Again, AskId, AskState, Change, Line, MissionSnapshot, Pick, Round, RoundState};
use crate::clarify::Unclear;

impl MissionSnapshot {
    /// A run asks the person this. One that waits for the answer may have gone on while it was written: then nobody is asked.
    pub(super) fn ask_round(&mut self, unclear: &Unclear, waits: bool, at_ms: u64) {
        let mut round = Round { waits, line: unclear.line.clone(), ..Round::default() };
        round.id.leg = self.leg;
        if unclear.questions.is_empty() || !self.run.is_running() || (waits && !self.waits_for(&round)) {
            return;
        }
        // The run's own questions are numbered by it, as `q1`; these are asked beside them.
        let before = self.rounds.iter().filter(|round| round.id.leg == self.leg).map(|round| round.asks.len()).sum::<usize>();
        for (at, question) in unclear.questions.iter().enumerate() {
            let mut question = question.clone();
            question.id = format!("u{}", before + at + 1);
            round.asks.push(AskId { leg: self.leg, id: question.id.clone() });
            self.asked(&question, at_ms);
        }
        round.id = round.asks[0].clone();
        self.rounds.push(round);
    }

    /// The person picked answers. A run that waits for them goes by them now; else they begin the next run (`begin_from_round`).
    pub(super) fn picked(&mut self, id: &AskId, picks: &[Pick]) {
        let Some(at) = self.rounds.iter().position(|round| round.id == *id && round.is_open()) else {
            return;
        };
        self.rounds[at].picks = picks.to_vec();
        let states: Vec<AskState> = self.rounds[at].asks.iter().enumerate().map(|(at, _)| picks.get(at).map_or(AskState::Open, AskState::picked)).collect();
        self.set_asks(at, |index| states[index].clone());
        if self.rounds[at].is_picked() && self.waits_for(&self.rounds[at]) {
            self.rounds[at].state = RoundState::Answered { leg: self.leg };
            self.rounds[at].again = None;
        }
    }

    /// The card is open once more, with what was picked.
    pub(super) fn reopen(&mut self, id: &AskId, why: Again) {
        let Some(at) = self.rounds.iter().position(|round| round.id == *id && round.state != RoundState::Closed) else {
            return;
        };
        self.rounds[at].state = RoundState::Open;
        self.rounds[at].again = Some(why);
        self.set_asks(at, |_| AskState::Open);
    }

    /// A run begins: with the answer of the open card, whose line is its first, or with something else, and then no card is open.
    pub(super) fn begin_from_round(&mut self) {
        let leg = self.leg;
        for at in 0..self.rounds.len() {
            if !self.rounds[at].is_open() {
                continue;
            }
            if !self.rounds[at].is_picked() {
                self.close_round(at);
                continue;
            }
            let round = &mut self.rounds[at];
            round.state = RoundState::Answered { leg };
            round.again = None;
            if !round.line.is_empty() {
                let text = round.line.clone();
                self.lines.push(Line::Step { text });
            }
        }
    }

    /// The run that waited goes on, so it waits for no card any more.
    pub(super) fn no_round_waits(&mut self) {
        let leg = self.leg;
        for at in 0..self.rounds.len() {
            if self.rounds[at].is_open() && self.rounds[at].waits && self.rounds[at].id.leg == leg {
                self.close_round(at);
            }
        }
    }

    /// The run ended without its answer before its first step: when a card began it, the card opens again, for the person to try again.
    pub(super) fn not_started(&mut self) {
        if self.reached.is_none()
            && let Some(id) = self.rounds.iter().find(|round| self.began_by(round)).map(|round| round.id.clone())
        {
            self.reopen(&id, Again::NotStarted);
        }
    }

    /// Whether the run going on asked something that stands after it, so that its last words are that card's.
    pub(super) fn ended_asking(&self) -> bool {
        self.rounds.iter().any(|round| round.is_open() && !round.waits && round.id.leg == self.leg)
    }

    /// Whether `ask` is on a card that can still be answered.
    pub(super) fn on_open_round(&self, ask: &AskId) -> bool {
        self.round_of(ask).is_some_and(Round::is_open)
    }

    fn close_round(&mut self, at: usize) {
        self.rounds[at].state = RoundState::Closed;
        self.rounds[at].picks.clear();
        self.rounds[at].again = None;
        self.set_asks(at, |_| AskState::Closed);
    }

    /// Sets how each question of the card at `at` stands, by its place on the card.
    fn set_asks(&mut self, at: usize, state: impl Fn(usize) -> AskState) {
        for (index, id) in self.rounds[at].asks.iter().enumerate() {
            if let Some(ask) = self.asks.iter_mut().find(|ask| ask.id == *id) {
                ask.state = state(index);
            }
        }
    }
}

/// The change that clears what was picked on a card whose run never began, when the person says something else instead.
pub(super) fn unpicked(mission: &MissionSnapshot) -> Option<Change> {
    let round = mission.open_round().filter(|round| !round.picks.is_empty())?;
    Some(Change::Picked { round: round.id.clone(), picks: Vec::new() })
}
