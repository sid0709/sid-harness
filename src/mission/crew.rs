//! The independent pieces of a task that are worked on at the same time, each in a tab of its own (`conduct::RunHost::beside`),
//! as every view shows them: one list, whose lines change in place as the pieces go on.

use serde::{Deserialize, Serialize};

/// The pieces a run works on at the same time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crew {
    /// Which of its run's crews it is, counted from 1.
    pub number: u32,
    /// What the pieces are together, in the run's words.
    pub title: String,
    pub pieces: Vec<Piece>,
}

impl Crew {
    /// How many of the pieces stand so.
    pub fn count(&self, state: PieceState) -> usize {
        self.pieces.iter().filter(|piece| piece.state == state).count()
    }

    /// How the piece `id` stands now. False when the crew has another number: the piece is not one of its own.
    pub fn take(&mut self, id: PieceId, piece: &Piece) -> bool {
        let at = usize::try_from(id.piece).ok().and_then(|piece| piece.checked_sub(1));
        let is_its_own = self.number == id.crew;
        if let Some(known) = at.filter(|_| is_its_own).and_then(|at| self.pieces.get_mut(at)) {
            known.clone_from(piece);
        }
        is_its_own
    }

    /// Whether none of the pieces goes on any more, by itself or at the person's word.
    pub fn is_over(&self) -> bool {
        self.pieces.iter().all(Piece::is_over)
    }

    /// The run is over: no piece of it goes on, and none begins.
    pub fn end(&mut self) {
        for piece in self.pieces.iter_mut().filter(|piece| !piece.is_over()) {
            piece.state = PieceState::Left;
            piece.waits = false;
        }
    }

    /// Whether one of them goes on once the person says that they did what it waits for (`Intent::Continue`).
    pub fn waits(&self) -> bool {
        self.pieces.iter().any(|piece| piece.waits)
    }
}

/// One of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    pub title: String,
    pub state: PieceState,
    /// It needs the person to do something on its page, and goes on at their word that they did. One that needs them and does
    /// not wait asked them a question, or has ended.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// What it does now, or how it ended, in a line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub said: String,
    /// The address of the page it is on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
}

impl Piece {
    fn is_over(&self) -> bool {
        self.state.is_over() && !self.waits
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceState {
    /// It waits for a place among the ones at work.
    #[default]
    Waiting,
    Working,
    Done,
    /// Only the person can move it on, now or, when it ended so, after the run. Its tab is left open for them.
    NeedsPerson,
    Failed,
    /// It was not done: enough of the others were, or the run ended first.
    Left,
}

impl PieceState {
    pub fn is_over(self) -> bool {
        !matches!(self, Self::Waiting | Self::Working)
    }
}

/// Which piece of which of the run's crews, both counted from 1: what the platform knows the tab of a piece by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceId {
    pub crew: u32,
    pub piece: u32,
}

impl PieceId {
    /// What the run names the question by that this piece calls `id`.
    pub(crate) fn names(self, id: &str) -> String {
        format!("{}.{}.{id}", self.crew, self.piece)
    }

    /// The piece that asks the question which the run names `id`; none for a question of the run's own.
    pub fn asking(id: &str) -> Option<Self> {
        let mut parts = id.splitn(3, '.');
        let piece = Self { crew: parts.next()?.parse().ok()?, piece: parts.next()?.parse().ok()? };
        parts.next().map(|_| piece)
    }
}
