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

    /// The run is over: no piece of it goes on, and none begins.
    pub(super) fn end(&mut self) {
        for piece in self.pieces.iter_mut().filter(|piece| !piece.state.is_over()) {
            piece.state = PieceState::Left;
        }
    }
}

/// One of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    pub title: String,
    pub state: PieceState,
    /// What it does now, or how it ended, in a line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub said: String,
    /// The address of the page it is on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceState {
    /// It waits for a place among the ones at work.
    #[default]
    Waiting,
    Working,
    Done,
    /// It ended where only the person can go on. Its tab is left open for them.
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
