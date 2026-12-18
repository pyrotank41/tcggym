//! Rules families: built-in game mechanics a ruleset can name instead of describing phases and actions.
//!
//! The data-driven ruleset format cannot express every card game (shared zones, scores that grow, melds,
//! multi-hand matches). A ruleset may instead name a *family* and configure it with options:
//!
//! ```json
//! { "id": "gin-rummy", "version": "0.1.0", "players": 2, "family": { "name": "knock-rummy", "knock_limit": 10 } }
//! ```
//!
//! A family is keyed by its mechanic, never by a game id. The rest of the engine keeps using [`crate::Game`],
//! [`crate::State`], [`crate::View`], [`crate::Observation`] and [`crate::Choice`]: when the game has a
//! family, `State` dispatches to the family's own state machine (see [`FamilyState`]).

pub mod knock_rummy;

use crate::error::GameError;
use crate::state::{Choice, GameResult};
use crate::view::View;

/// The options of a family, as configured by a ruleset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FamilyConfig {
    KnockRummy(knock_rummy::Config),
}

/// A pack's family: which one and how it is configured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilySetup {
    pub config: FamilyConfig,
}

/// Does this ruleset text name a rules family (a top-level `family` key)?
pub fn names_family(ruleset_text: &str) -> bool {
    ruleset_text.contains("\"family\"")
        && serde_json::from_str::<serde_json::Value>(ruleset_text).is_ok_and(|v| v.get("family").is_some())
}

impl FamilySetup {
    /// The mechanic name used in ruleset files.
    pub fn name(&self) -> &'static str {
        match self.config {
            FamilyConfig::KnockRummy(_) => "knock-rummy",
        }
    }

    pub fn players(&self) -> usize {
        match self.config {
            FamilyConfig::KnockRummy(_) => 2,
        }
    }

    /// Read the `family` object of a ruleset file: `name` picks the family, the other keys are its options.
    pub fn parse(value: &serde_json::Value) -> Result<FamilySetup, String> {
        let mut obj = value.as_object().ok_or("must be an object with a `name`")?.clone();
        let name = obj.remove("name").and_then(|n| n.as_str().map(str::to_string)).ok_or("`name` must be the name of a rules family (`knock-rummy`)")?;
        match name.as_str() {
            "knock-rummy" => {
                let cfg: knock_rummy::Config = serde_json::from_value(serde_json::Value::Object(obj)).map_err(|e| e.to_string())?;
                cfg.validate()?;
                Ok(FamilySetup { config: FamilyConfig::KnockRummy(cfg) })
            }
            other => Err(format!("unknown rules family `{other}` (known: knock-rummy)")),
        }
    }

    /// Check one card file's structured fields against its id: `(field, message)` on a mismatch.
    pub fn check_card(&self, id: &str, rank: Option<&serde_json::Value>, suit: Option<&serde_json::Value>) -> Result<(), (&'static str, String)> {
        match self.config {
            FamilyConfig::KnockRummy(_) => {
                use knock_rummy::cards;
                let face = cards::parse_id(id).ok_or(("id", format!("`{id}` is not a standard card id (A, 2-10, J, Q, K followed by S, H, D or C)")))?;
                if rank.and_then(|r| r.as_u64()) != Some(u64::from(cards::rank(face))) {
                    return Err(("rank", format!("must be the number {} for card `{id}`", cards::rank(face))));
                }
                if suit.and_then(|s| s.as_str()) != Some(&cards::SUIT_LETTERS[usize::from(cards::suit(face))].to_string()) {
                    return Err(("suit", format!("must be `{}` for card `{id}`", cards::SUIT_LETTERS[usize::from(cards::suit(face))])));
                }
                Ok(())
            }
        }
    }

    /// Check that the pack's cards are exactly the family's deck.
    pub fn check_deck_cards(&self, ids: &[&str]) -> Result<(), String> {
        match self.config {
            FamilyConfig::KnockRummy(_) => {
                use knock_rummy::cards;
                let mut seen = [false; cards::DECK_SIZE];
                for id in ids {
                    if let Some(f) = cards::parse_id(id) {
                        seen[usize::from(f)] = true;
                    }
                }
                if ids.len() != cards::DECK_SIZE || seen.iter().any(|s| !s) {
                    return Err(format!("the pack must hold exactly the {} cards of a standard deck, one file each ({} found)", cards::DECK_SIZE, ids.len()));
                }
                Ok(())
            }
        }
    }
}

/// The running state of a family game, held by `State` while the game plays.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FamilyState {
    KnockRummy(knock_rummy::Match),
}

impl FamilyState {
    pub(crate) fn new(setup: &FamilySetup, seed: u64) -> FamilyState {
        match &setup.config {
            FamilyConfig::KnockRummy(cfg) => FamilyState::KnockRummy(knock_rummy::Match::new(cfg.clone(), seed)),
        }
    }

    pub(crate) fn legal_choices(&self) -> Vec<Choice> {
        match self {
            FamilyState::KnockRummy(m) => m.legal_choices(),
        }
    }

    /// Apply a choice already checked against `legal_choices`.
    pub(crate) fn apply(&mut self, choice: Choice) -> Result<(), GameError> {
        match self {
            FamilyState::KnockRummy(m) => {
                m.apply(choice);
                Ok(())
            }
        }
    }

    pub(crate) fn view(&self, viewer: usize) -> View {
        match self {
            FamilyState::KnockRummy(m) => m.view(viewer),
        }
    }

    pub(crate) fn turn(&self) -> u32 {
        match self {
            FamilyState::KnockRummy(m) => m.turn(),
        }
    }

    pub(crate) fn actor(&self) -> usize {
        match self {
            FamilyState::KnockRummy(m) => m.actor(),
        }
    }

    pub(crate) fn phase_name(&self) -> &'static str {
        match self {
            FamilyState::KnockRummy(m) => m.phase_name(),
        }
    }

    pub(crate) fn result(&self) -> Option<GameResult> {
        match self {
            FamilyState::KnockRummy(m) => m.result().cloned(),
        }
    }

    pub(crate) fn decision_maker(&self) -> Option<usize> {
        match self {
            FamilyState::KnockRummy(m) => m.decision_maker(),
        }
    }

    pub(crate) fn hash(&self, seed: u64) -> String {
        match self {
            FamilyState::KnockRummy(m) => m.hash(seed),
        }
    }
}
