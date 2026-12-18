//! Melds and deadwood: the exact optimiser and the lay-off rule.
//!
//! A set is 3 or 4 cards of one rank; a run is 3 or more consecutive cards of one suit (aces low). A card
//! belongs to at most one meld. [`best_arrangement`] finds the arrangement with the least deadwood by an
//! exhaustive search (hands are at most a dozen cards), with a fixed order of options so that ties always
//! resolve the same way using only the cards given.

use super::cards::{rank, suit, value};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MeldKind {
    Set,
    Run,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meld {
    pub kind: MeldKind,
    /// Runs ascend by rank; sets ascend by suit.
    pub cards: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrangement {
    /// Ordered by the lowest card of each meld.
    pub melds: Vec<Meld>,
    pub deadwood: Vec<u8>,
    pub points: u32,
}

struct Candidate {
    mask: u32,
    kind: MeldKind,
    cards: Vec<u8>,
}

/// Most cards the optimiser accepts (masks are 32 bits wide; a hand never exceeds 12).
pub const MAX_CARDS: usize = 20;

fn candidates(sorted: &[u8]) -> Vec<Candidate> {
    let mut out = Vec::new();
    // Sets: every group of 3 or 4 cards of one rank.
    for r in 1..=13u8 {
        let pos: Vec<usize> = (0..sorted.len()).filter(|&i| rank(sorted[i]) == r).collect();
        if pos.len() < 3 {
            continue;
        }
        let n = pos.len();
        for skip in 0..=n {
            // skip == n: all of them (a 4-set); otherwise leave one out (3-sets).
            if n == 3 && skip < n {
                continue;
            }
            let chosen: Vec<usize> = pos.iter().enumerate().filter(|(k, _)| *k != skip).map(|(_, &p)| p).collect();
            let mask = chosen.iter().fold(0u32, |m, &p| m | 1 << p);
            out.push(Candidate { mask, kind: MeldKind::Set, cards: chosen.iter().map(|&p| sorted[p]).collect() });
        }
    }
    // Runs: every stretch of 3 or more consecutive ranks of one suit.
    for s in 0..4u8 {
        let mut by_rank: [Option<usize>; 14] = [None; 14];
        for (i, &c) in sorted.iter().enumerate() {
            if suit(c) == s {
                by_rank[usize::from(rank(c))] = Some(i);
            }
        }
        for lo in 1..=13usize {
            if by_rank[lo].is_none() {
                continue;
            }
            let mut hi = lo;
            while hi < 13 && by_rank[hi + 1].is_some() {
                hi += 1;
                if hi - lo >= 2 {
                    let chosen: Vec<usize> = (lo..=hi).map(|r| by_rank[r].unwrap()).collect();
                    let mask = chosen.iter().fold(0u32, |m, &p| m | 1 << p);
                    out.push(Candidate { mask, kind: MeldKind::Run, cards: chosen.iter().map(|&p| sorted[p]).collect() });
                }
            }
        }
    }
    // Larger melds first, sets before runs, then by position: a fixed order.
    out.sort_by(|a, b| b.cards.len().cmp(&a.cards.len()).then((a.kind as u8).cmp(&(b.kind as u8))).then(a.mask.cmp(&b.mask)));
    out
}

struct Search<'a> {
    sorted: &'a [u8],
    cands: &'a [Candidate],
    best: u32,
    best_pick: Vec<usize>,
    pick: Vec<usize>,
}

impl Search<'_> {
    fn go(&mut self, decided: u32, dead: u32) {
        if dead >= self.best {
            return;
        }
        let n = self.sorted.len();
        let Some(p) = (0..n).find(|&i| decided & (1 << i) == 0) else {
            self.best = dead;
            self.best_pick = self.pick.clone();
            return;
        };
        for (ci, c) in self.cands.iter().enumerate() {
            if c.mask & (1 << p) != 0 && c.mask & decided == 0 {
                self.pick.push(ci);
                self.go(decided | c.mask, dead);
                self.pick.pop();
            }
        }
        self.go(decided | (1 << p), dead + value(self.sorted[p]));
    }
}

/// The arrangement of `cards` with the least deadwood. Duplicate cards are not expected (they are
/// treated as the same card twice only by accident); the input order does not matter.
pub fn best_arrangement(cards: &[u8]) -> Arrangement {
    assert!(cards.len() <= MAX_CARDS, "too many cards for the optimiser");
    let mut sorted = cards.to_vec();
    sorted.sort_unstable();
    let cands = candidates(&sorted);
    let all: u32 = sorted.iter().map(|&c| value(c)).sum();
    let mut s = Search { sorted: &sorted, cands: &cands, best: all + 1, best_pick: Vec::new(), pick: Vec::new() };
    s.go(0, 0);
    let mut covered = 0u32;
    let mut melds: Vec<Meld> = Vec::new();
    for &ci in &s.best_pick {
        covered |= cands[ci].mask;
        melds.push(Meld { kind: cands[ci].kind, cards: cands[ci].cards.clone() });
    }
    melds.sort_by_key(|m| m.cards[0]);
    let deadwood: Vec<u8> = (0..sorted.len()).filter(|&i| covered & (1 << i) == 0).map(|i| sorted[i]).collect();
    Arrangement { melds, deadwood, points: s.best }
}

/// Least possible deadwood of `cards`.
pub fn min_deadwood(cards: &[u8]) -> u32 {
    best_arrangement(cards).points
}

/// A meld on the table that other cards may be laid off onto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaidMeld {
    pub kind: MeldKind,
    pub cards: Vec<u8>,
    pub laid_off: Vec<u8>,
}

impl From<&Meld> for LaidMeld {
    fn from(m: &Meld) -> LaidMeld {
        LaidMeld { kind: m.kind, cards: m.cards.clone(), laid_off: Vec::new() }
    }
}

impl LaidMeld {
    /// Can `card` be added to this meld now (a set of three takes its fourth rank-mate; a run grows at either end)?
    pub fn accepts(&self, card: u8) -> bool {
        let all = self.cards.iter().chain(&self.laid_off).copied();
        match self.kind {
            MeldKind::Set => {
                let n = self.cards.len() + self.laid_off.len();
                n < 4 && rank(card) == rank(self.cards[0]) && !all.clone().any(|c| c == card)
            }
            MeldKind::Run => {
                if suit(card) != suit(self.cards[0]) {
                    return false;
                }
                let lo = all.clone().map(rank).min().unwrap_or(0);
                let hi = all.map(rank).max().unwrap_or(0);
                (lo > 1 && rank(card) == lo - 1) || (hi < 13 && rank(card) == hi + 1)
            }
        }
    }
}

/// Which meld `card` would be laid off onto: a run if one fits (the first, in meld order), else a set.
pub fn lay_off_target(melds: &[LaidMeld], card: u8) -> Option<usize> {
    let find = |kind: MeldKind| melds.iter().position(|m| m.kind == kind && m.accepts(card));
    find(MeldKind::Run).or_else(|| find(MeldKind::Set))
}
