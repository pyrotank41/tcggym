//! Generic translator from the One Piece Card Game's templated effect wording to tcggym effect blocks.
//!
//! The code holds only the game's generic vocabulary: bracketed keywords and timing tags, and the grammar of the effect
//! templates. It contains no card names, card text or card numbers; the card data is read at run time from private files.
//! Whatever cannot be expressed exactly becomes a block named `needs-block:<feature>`, never an approximation.

pub mod ability;
pub mod clause;
pub mod clause_f;
pub mod clause_h;
pub mod clause_i;
pub mod clause_j;
pub mod clause_l;
pub mod cond;
pub mod cost;
pub mod obj;
pub mod pack;
pub mod replace;
pub mod report;
pub mod text;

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
mod tests_st31;
#[cfg(test)]
mod tests_st31_38;

use serde_json::Value;
use std::collections::BTreeSet;

/// Why a piece of text did not become blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// Understood, but the engine lacks the named feature (a stable kebab-case name).
    Needs(String),
    /// Not understood by the grammar (carries the normalised pattern).
    Unparsed(String),
    /// Internal: this recogniser does not apply (never leaves the crate's parsers).
    NoMatch,
}

pub type R<T> = Result<T, Fail>;

pub fn needs<T>(feature: &str) -> R<T> {
    Err(Fail::Needs(feature.to_string()))
}

pub fn unparsed<T>(clause: &str) -> R<T> {
    Err(Fail::Unparsed(text::pattern(clause)))
}

/// The private facts of one card (the format of `cards/<SET>.json`).
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct CardFacts {
    pub card_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<String>,
    pub name: String,
    pub card_type: String,
    #[serde(default)]
    pub colors: Vec<String>,
    #[serde(default)]
    pub traits: Vec<String>,
    pub cost: Option<i64>,
    pub life: Option<i64>,
    pub power: Option<i64>,
    pub counter: Option<i64>,
    #[serde(default)]
    pub effect_text: String,
    #[serde(default)]
    pub trigger_text: String,
    pub attribute: Option<String>,
    #[serde(default)]
    pub private_look_take: bool,
    #[serde(default)]
    pub random_opposing_hand_discard: bool,
    #[serde(default)]
    pub allow_free_effect_plays: bool,
    #[serde(default)]
    pub resources_returned_either_side: bool,
    #[serde(default)]
    pub attack_alternative: Option<(String, u8)>,
    #[serde(default)]
    pub text_version_sha256: Option<String>,
    #[serde(default)]
    pub version_pick: Option<String>,
    #[serde(default)]
    pub other_versions: Option<u32>,
    #[serde(default)]
    pub mirror_uses_turn_order: bool,
}

/// The result of translating one card's text.
#[derive(Clone, Debug, Default)]
pub struct Translated {
    pub effects: Vec<Value>,
    pub continuous: Vec<Value>,
    pub flags: Vec<String>,
    /// Extra names the card is treated as having ("also treat this card's name as ...").
    pub also_names: Vec<String>,
    /// The card's text lets a deck hold any number of it.
    pub any_copies: bool,
    /// The card's own changes to the rules of the game as a deck's leader (deck rules, deck-out), merged from its sentences.
    pub rules: Option<Value>,
    /// Features the engine lacks, with the pattern of the sentence that needed them.
    pub needs: Vec<(String, String)>,
    /// Sentences the grammar did not recognise (normalised patterns).
    pub unparsed: Vec<String>,
    /// Abilities expressed exactly / abilities blocked (for "partly playable").
    pub abilities_ok: usize,
    pub abilities_blocked: usize,
    /// Readings used that rest on an assumption (listed in the report as unverified).
    pub assumptions: BTreeSet<String>,
}

impl Translated {
    pub fn playable(&self) -> bool {
        self.needs.is_empty() && self.unparsed.is_empty()
    }
    pub fn features(&self) -> BTreeSet<&str> {
        self.needs.iter().map(|(f, _)| f.as_str()).collect()
    }
}
