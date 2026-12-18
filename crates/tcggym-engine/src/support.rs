//! The support list: per card, `verified`, `needs-block` or `not-started` (shown as "unverified" by the command line: it only means no
//! `verified` mark yet, not that anything is broken), with the
//! ruleset version it refers to. Generated from the loaded pack; nothing is stored.

use crate::catalog::Game;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SupportStatus {
    Verified,
    NeedsBlock,
    NotStarted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SupportEntry {
    pub id: String,
    pub status: SupportStatus,
    pub ruleset_version: String,
    /// Building blocks or conditions the engine lacks (for `needs-block`).
    pub missing: Vec<String>,
    /// True if the card was verified under an older ruleset version (so it is re-opened).
    pub reopened: bool,
}

pub fn support_report(game: &Game) -> Vec<SupportEntry> {
    let current = &game.ruleset.version;
    game.cards
        .iter()
        .map(|c| {
            let (status, reopened) = if !c.needs.is_empty() {
                (SupportStatus::NeedsBlock, false)
            } else {
                match &c.verified {
                    Some(v) if &v.ruleset_version == current => (SupportStatus::Verified, false),
                    Some(_) => (SupportStatus::NotStarted, true),
                    None => (SupportStatus::NotStarted, false),
                }
            };
            SupportEntry {
                id: c.id.clone(),
                status,
                ruleset_version: current.clone(),
                missing: c.needs.clone(),
                reopened,
            }
        })
        .collect()
}
