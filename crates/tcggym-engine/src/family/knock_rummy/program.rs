//! The built-in program for knock-rummy games, and move descriptions for a log.
//!
//! Both read only a [`View`], so neither can look at hidden cards: the program sees what its seat sees, and a
//! description is built from the views the seat had before and after a move.

use super::cards::{self, value};
use super::melds::{best_arrangement, min_deadwood};
use crate::state::{Choice, Handle};
use crate::view::{CardView, View};

fn hand_of(view: &View) -> Vec<(Handle, u8)> {
    view.players
        .get(view.viewer)
        .and_then(|p| p.zones.iter().find(|z| z.name == "hand"))
        .and_then(|z| z.cards.as_ref())
        .map(|cs| cs.iter().filter_map(|c| cards::parse_id(&c.id).map(|f| (c.handle, f))).collect())
        .unwrap_or_default()
}

fn table_zone<'a>(view: &'a View, name: &str) -> Option<&'a crate::view::ZoneView> {
    view.table.iter().find(|z| z.name == name)
}

fn discard_top(view: &View) -> Option<u8> {
    table_zone(view, "discard")?.cards.as_ref()?.last().and_then(|c| cards::parse_id(&c.id))
}

fn without(hand: &[u8], card: u8) -> Vec<u8> {
    hand.iter().copied().filter(|&c| c != card).collect()
}

/// Should the program take the discard-pile top card: it ends up in a meld in the best arrangement after the
/// best discard, and that leaves less deadwood than the hand has now.
fn takes_top(hand: &[u8], top: u8) -> bool {
    let current = min_deadwood(hand);
    let mut with = hand.to_vec();
    with.push(top);
    let best = hand
        .iter()
        .map(|&d| (min_deadwood(&without(&with, d)), std::cmp::Reverse(value(d)), d))
        .min();
    let Some((dw, _, d)) = best else { return false };
    dw < current && best_arrangement(&without(&with, d)).melds.iter().any(|m| m.cards.contains(&top))
}

/// The legal discard that leaves the least deadwood (ties: the highest value, then a card outside every meld).
fn best_discard(hand: &[u8], options: &[(Handle, u8)]) -> Option<(Handle, u32)> {
    let arr = best_arrangement(hand);
    options
        .iter()
        .map(|&(h, c)| {
            let in_meld = arr.melds.iter().any(|m| m.cards.contains(&c));
            ((min_deadwood(&without(hand, c)), std::cmp::Reverse(value(c)), in_meld, c), h)
        })
        .min()
        .map(|(k, h)| (h, k.0))
}

/// The choice the built-in program makes for the seat that owns `view`. `view.legal_choices` must be
/// non-empty (the seat is the decision maker); the result is always one of them.
pub fn program_choice(view: &View) -> Choice {
    let legal = &view.legal_choices;
    let fallback = legal.first().copied().unwrap_or(Choice::Pass);
    let hand_pairs = hand_of(view);
    let hand: Vec<u8> = hand_pairs.iter().map(|&(_, c)| c).collect();
    let selects: Vec<(Handle, u8)> = legal
        .iter()
        .filter_map(|c| match c {
            Choice::Select { card } => hand_pairs.iter().find(|(h, _)| h == card).copied(),
            _ => None,
        })
        .collect();
    let has = |c: Choice| legal.contains(&c);
    match view.phase.as_str() {
        "offer-upcard" => {
            let take = discard_top(view).is_some_and(|top| takes_top(&hand, top));
            if take && has(Choice::Mode { index: 1 }) { Choice::Mode { index: 1 } } else if has(Choice::Pass) { Choice::Pass } else { fallback }
        }
        "draw" => {
            let take = discard_top(view).is_some_and(|top| takes_top(&hand, top));
            if take && has(Choice::Mode { index: 1 }) { Choice::Mode { index: 1 } } else { Choice::Mode { index: 0 } }
        }
        "discard" => {
            let best = best_discard(&hand, &selects);
            let stock = table_zone(view, "stock").map_or(0, |z| z.count);
            if has(Choice::Answer { yes: true }) {
                let dw = best.map_or(u32::MAX, |b| b.1);
                let hold_for_gin = (1..=3).contains(&dw) && stock >= 20;
                if !hold_for_gin {
                    return Choice::Answer { yes: true };
                }
            }
            best.map_or(fallback, |b| Choice::Select { card: b.0 })
        }
        "knock-discard" => best_discard(&hand, &selects).map_or(fallback, |b| Choice::Select { card: b.0 }),
        "lay-off" => {
            let current = min_deadwood(&hand);
            let pick = selects
                .iter()
                .filter(|&&(_, c)| min_deadwood(&without(&hand, c)) < current)
                .max_by_key(|&&(_, c)| (value(c), std::cmp::Reverse(c)));
            match pick {
                Some(&(h, _)) => Choice::Select { card: h },
                None if has(Choice::EndPhase) => Choice::EndPhase,
                None => fallback,
            }
        }
        _ => fallback,
    }
}

/// One public move, described for a log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveNote {
    /// The seat that moved.
    pub seat: usize,
    /// What it did, without naming the seat: "drew from the stock", "discarded 7H", ...
    pub text: String,
    /// The card the line is about, when the viewer may know which it is.
    pub card: Option<String>,
}

fn id_of(handle: Handle, views: &[&View]) -> Option<String> {
    let find = |cards: &[CardView]| cards.iter().find(|c| c.handle == handle).map(|c| c.id.clone());
    for v in views {
        for p in &v.players {
            for z in &p.zones {
                if let Some(id) = z.cards.as_deref().and_then(find) {
                    return Some(id);
                }
            }
        }
        for z in &v.table {
            if let Some(id) = z.cards.as_deref().and_then(find) {
                return Some(id);
            }
        }
        if let Some(r) = &v.round {
            if let Some(id) = r.knock_card.as_ref().filter(|c| c.handle == handle).map(|c| c.id.clone()) {
                return Some(id);
            }
        }
    }
    None
}

/// A card id as players write it: `7H` becomes `7♥`.
fn show(id: &str) -> String {
    let (rank, suit) = id.split_at(id.len().saturating_sub(1));
    let symbol = match suit {
        "S" => "♠",
        "H" => "♥",
        "D" => "♦",
        "C" => "♣",
        _ => return id.to_string(),
    };
    format!("{rank}{symbol}")
}

/// Describe the move `choice`, made by the seat that had the decision in `before`, for the seat that owns
/// both views (`before` taken just before the move, `after` just after). The text uses only what that seat
/// could see: a card drawn from the stock is named only to the seat that drew it. Returns `None` for steps
/// that are not public acts (starting or cancelling a knock).
pub fn describe_move(before: &View, choice: &Choice, after: &View) -> Option<MoveNote> {
    let seat = before.decision_maker?;
    let mine = seat == before.viewer;
    let note = |text: String, card: Option<String>| Some(MoveNote { seat, text, card });
    match (before.phase.as_str(), choice) {
        ("offer-upcard", Choice::Mode { index: 1 }) => {
            let top = table_zone(before, "discard").and_then(|z| z.cards.as_ref()).and_then(|c| c.last()).map(|c| c.id.clone());
            note(format!("took the upcard{}", top.as_ref().map(|t| format!(" ({})", show(t))).unwrap_or_default()), top)
        }
        ("offer-upcard", Choice::Pass) => note("passed on the upcard".into(), None),
        ("draw", Choice::Mode { index: 0 }) => {
            if mine {
                let was: Vec<Handle> = hand_of(before).iter().map(|p| p.0).collect();
                let new = hand_of(after).into_iter().find(|p| !was.contains(&p.0)).map(|p| cards::id(p.1));
                note(format!("drew {} from the stock", new.as_deref().map(show).unwrap_or_else(|| "a card".into())), new)
            } else {
                note("drew from the stock".into(), None)
            }
        }
        ("draw", Choice::Mode { index: 1 }) => {
            let top = table_zone(before, "discard").and_then(|z| z.cards.as_ref()).and_then(|c| c.last()).map(|c| c.id.clone());
            note(format!("took {} from the discard pile", top.as_deref().map(show).unwrap_or_else(|| "the top card".into())), top)
        }
        ("discard", Choice::Select { card }) => {
            let id = id_of(*card, &[before, after]);
            note(format!("discarded {}", id.as_deref().map(show).unwrap_or_else(|| "a card".into())), id)
        }
        ("knock-discard", Choice::Select { card }) => {
            let round = after.round.as_ref();
            let gin = round.is_some_and(|r| r.gin);
            let dw = round.and_then(|r| r.seats.get(seat)).map(|s| s.deadwood_points).unwrap_or(0);
            let id = id_of(*card, &[before, after]);
            let text = if gin { "went gin".to_string() } else { format!("knocked with {dw} deadwood") };
            note(text, id)
        }
        ("lay-off", Choice::Select { card }) => {
            let id = id_of(*card, &[before, after]);
            note(format!("laid off {}", id.as_deref().map(show).unwrap_or_else(|| "a card".into())), id)
        }
        ("lay-off", Choice::EndPhase) => note("finished laying off".into(), None),
        _ => None,
    }
}
