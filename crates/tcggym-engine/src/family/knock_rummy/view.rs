//! The view additions of a knock-rummy game. Every field is plain data; the engine fills them so that a
//! seat's view depends only on public information and that seat's own cards.

use super::melds::MeldKind;
use crate::view::CardView;
use serde::{Deserialize, Serialize};

/// One meld of the viewer's own best arrangement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArrangedMeld {
    pub kind: MeldKind,
    pub cards: Vec<CardView>,
}

/// The viewer's own best arrangement right now (only ever about the viewer's own cards).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeldsView {
    pub melds: Vec<ArrangedMeld>,
    pub deadwood: Vec<CardView>,
    pub deadwood_points: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeldView {
    pub kind: MeldKind,
    pub cards: Vec<CardView>,
    pub laid_off: Vec<CardView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RoundStatus {
    LayingOff,
    Scored,
    Void,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundSeatView {
    pub seat: usize,
    pub melds: Vec<MeldView>,
    pub deadwood: Vec<CardView>,
    pub deadwood_points: i64,
    pub revealed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreLine {
    pub seat: usize,
    pub label: String,
    pub points: i64,
}

/// The most recent finished (or finishing) hand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundView {
    /// 1-based number of the hand this describes (a void hand counts).
    pub hand: u32,
    pub dealer: usize,
    pub status: RoundStatus,
    pub knocker: Option<usize>,
    pub gin: bool,
    pub knock_card: Option<CardView>,
    pub seats: Vec<RoundSeatView>,
    pub lines: Vec<ScoreLine>,
    pub winner: Option<usize>,
    pub points: i64,
    pub scores: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TallySeat {
    pub seat: usize,
    pub points: i64,
    pub hands_won: u32,
    pub line_bonus: i64,
    pub game_bonus: i64,
    pub total: i64,
}

/// The final tally of a match played to a target score.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TallyView {
    pub target: i64,
    pub seats: Vec<TallySeat>,
    pub shutout: bool,
}

/// Public facts about the deal in progress (the hand being played, or the last one once the match is over).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DealView {
    /// 1-based number of the hand in progress.
    pub hand: u32,
    pub dealer: usize,
    /// `None` plays a single scored hand.
    pub target_score: Option<i64>,
    pub knock_limit: i64,
}
