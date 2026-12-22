//! tcggym-engine: a game-neutral card-game engine.
//!
//! The core knows nothing about any particular game. Zones, phases, actions and win
//! conditions come from a ruleset data file; cards come from plain-data card files.
//! All randomness comes from one seeded generator inside the state. The core does no
//! file access, no threading and reads no clock, so it builds for WebAssembly.
//!
//! Main entry points: [`Game::load`] (pack files in memory), [`State::new`],
//! [`State::legal_choices`], [`State::apply`], [`State::view`], [`State::replay`].

pub(crate) mod cov;
pub mod audit;
pub mod art_source;
pub mod card_face;
pub mod coverage;
pub mod error;
pub mod family;
pub mod layout;
pub mod catalog;
pub mod observation;
pub mod pack;
pub mod replay;
pub mod rng;
pub mod save;
pub mod state;
pub mod support;
pub mod view;

#[cfg(test)]
mod tests_internal;
#[cfg(test)]
mod tests_m7;
#[cfg(test)]
mod tests_w1a;
#[cfg(test)]
mod tests_w1b;
#[cfg(test)]
mod tests_w1c;
#[cfg(test)]
mod tests_w1d;
#[cfg(test)]
mod tests_w2e;
#[cfg(test)]
mod tests_w2g;
#[cfg(test)]
mod tests_w2f;
#[cfg(test)]
mod tests_w2h;
#[cfg(test)]
mod tests_w2i;
#[cfg(test)]
mod tests_w2j;
#[cfg(test)]
mod tests_k;
#[cfg(test)]
mod tests_w2l;
#[cfg(test)]
mod tests_w3m;
#[cfg(test)]
mod tests_w3n;
#[cfg(test)]
mod tests_negation;
#[cfg(test)]
mod tests_attack_cost;
#[cfg(test)]
mod tests_w1p;
#[cfg(test)]
mod tests_qa2;
#[cfg(test)]
mod tests_w1r;

pub use family::knock_rummy::{self, MoveNote, describe_move as knock_rummy_describe_move, program_choice as knock_rummy_program_choice};
pub use family::{FamilyConfig, FamilySetup};
pub use error::{GameError, PackError, ReplayError, SampleError, SaveError};
pub use catalog::Game;
pub use pack::Loader;
pub use observation::{OBSERVATION_FORMAT, Observation};
pub use replay::Replay;
pub use rng::Rng;
pub use save::{MAX_SAVE_BYTES, SAVE_FORMAT, StateSave};
pub use state::{AttackTarget, Choice, Handle, EndReason, GameResult, State, apply, legal_choices};
pub use support::{SupportEntry, SupportStatus, support_report};
pub use view::{View, view};
#[cfg(test)]
mod tests_f1;
#[cfg(test)]
mod tests_st31;
#[cfg(test)]
mod tests_st31_38;
#[cfg(test)]
mod tests_double_don;
