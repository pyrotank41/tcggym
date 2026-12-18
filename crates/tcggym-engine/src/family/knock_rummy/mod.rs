//! The `knock-rummy` rules family: draw-and-discard games with sets and runs where a player ends the hand by
//! knocking with low deadwood (Gin Rummy and its relatives are option settings of this family).

pub mod cards;
pub mod melds;
pub mod program;
pub mod state;
pub mod view;

#[cfg(test)]
mod tests;

pub use program::{MoveNote, describe_move, program_choice};
pub use state::{Config, Match};
