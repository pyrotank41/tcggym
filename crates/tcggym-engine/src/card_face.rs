//! The optional card-face hints of a pack (`ruleset/card_face.json`): which stat is the cost, the power, the
//! counter value and the life, which colour word gets which frame colour, and which kinds of card are resources.
//! Plain data only: stat names, colour words and `#rrggbb` colours. It is display data: the rules never read it and
//! it is not part of the pack hash (changing it cannot break a save or a replay). A pack without it keeps the
//! interface's generic card face.

use crate::error::PackError;
use crate::catalog::Ruleset;
use crate::pack::parse_file;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CARD_FACE_FILE: &str = "ruleset/card_face.json";
pub const CARD_FACE_VERSION: u32 = 1;
/// Largest file read (it is tiny; anything bigger is a mistake or an attack).
pub const MAX_CARD_FACE_BYTES: usize = 4 * 1024;
pub const MAX_COLORS: usize = 16;
pub const MAX_WORD: usize = 32;
pub const MAX_RESOURCE_KINDS: usize = 8;
/// Longest display word in `terms`.
pub const MAX_TERM: usize = 24;

/// Which stat of the ruleset plays which part on the face. Every part is optional.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceStats {
    /// Shown in a round badge at the top left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    /// Shown at the top right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<String>,
    /// Shown on the left edge of the face.
    #[serde(default, alias = "counter", skip_serializing_if = "Option::is_none")]
    pub response_bonus: Option<String>,
    /// Shown in the top left badge in place of the cost, when the card has it.
    #[serde(default, alias = "life", skip_serializing_if = "Option::is_none")]
    pub alternate_badge: Option<String>,
}

/// The game's own words for a few moments of play, so the interface can use the official term. Every word is optional;
/// the interface falls back to the generic words ("trigger", "no trigger").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    /// The name of the effect of a card taken from the damage zone ("Trigger").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    /// The words for a taken card that has no such effect ("no Trigger").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_none: Option<String>,
}

/// What a card's image is. `art-window` (the default): a picture for the art window of the face the interface draws. `whole-card`: a
/// picture of the entire printed card (frame, numbers, name, text already on it): the face shows it as the card and only adds live
/// overlays (a changed power or cost, attached cards, status words).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtCovers {
    #[default]
    ArtWindow,
    WholeCard,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardFace {
    pub card_face_version: u32,
    #[serde(default)]
    pub stats: FaceStats,
    /// Colour word of a card (as written in the card files) -> frame colour `#rrggbb`.
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    /// Kinds of card drawn as resource cards (their own style, no frame colour from the card).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_kinds: Vec<String>,
    /// The game's words for the taken-card moment (see `Terms`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms: Option<Terms>,
    /// What the card images are (see `ArtCovers`); absent means `art-window`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art_covers: Option<ArtCovers>,
}

fn hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parse and check `ruleset/card_face.json` against the ruleset it belongs to.
pub fn parse_card_face(file: &str, text: &str, rs: &Ruleset) -> Result<CardFace, PackError> {
    if text.len() > MAX_CARD_FACE_BYTES {
        return Err(PackError::new(file, "", format!("larger than {} KB", MAX_CARD_FACE_BYTES / 1024)));
    }
    let f: CardFace = parse_file(file, text)?;
    if f.card_face_version != CARD_FACE_VERSION {
        return Err(PackError::new(file, "card_face_version", format!("this app reads card face version {CARD_FACE_VERSION}, the file says {}", f.card_face_version)));
    }
    for (part, name) in [("cost", &f.stats.cost), ("power", &f.stats.power), ("response_bonus", &f.stats.response_bonus), ("alternate_badge", &f.stats.alternate_badge)] {
        if let Some(n) = name {
            if !rs.stats.iter().any(|s| s == n) {
                return Err(PackError::new(file, format!("stats.{part}"), format!("unknown stat `{n}` (the ruleset has no stat of that name)")));
            }
        }
    }
    if f.colors.len() > MAX_COLORS {
        return Err(PackError::new(file, "colors", format!("at most {MAX_COLORS} colours")));
    }
    for (word, color) in &f.colors {
        if word.is_empty() || word.len() > MAX_WORD || word.chars().any(|c| c.is_control()) {
            return Err(PackError::new(file, format!("colors.{word}"), format!("the colour word must be 1 to {MAX_WORD} characters")));
        }
        if !hex_color(color) {
            return Err(PackError::new(file, format!("colors.{word}"), "must be a colour written as #rrggbb"));
        }
    }
    if f.resource_kinds.len() > MAX_RESOURCE_KINDS {
        return Err(PackError::new(file, "resource_kinds", format!("at most {MAX_RESOURCE_KINDS} kinds")));
    }
    for (i, k) in f.resource_kinds.iter().enumerate() {
        if !rs.kinds.iter().any(|x| &x.name == k) {
            return Err(PackError::new(file, format!("resource_kinds[{i}]"), format!("unknown kind `{k}` (the ruleset has no kind of that name)")));
        }
    }
    if let Some(t) = &f.terms {
        for (key, word) in [("trigger", &t.trigger), ("trigger_none", &t.trigger_none)] {
            if let Some(w) = word {
                if w.trim().is_empty() || w.chars().count() > MAX_TERM || w.chars().any(|c| c.is_control()) || w != w.trim() {
                    return Err(PackError::new(file, format!("terms.{key}"), format!("must be 1 to {MAX_TERM} characters, plain text, no spaces at the ends")));
                }
            }
        }
    }
    Ok(f)
}
