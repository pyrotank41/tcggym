//! Card moves of one step, for the interface's move animations, described for ONE viewer.
//!
//! The engine can say where every card is (`State::card_places`) before and after a choice. This module turns the
//! difference into a list of moves that is safe to show the viewer:
//! - zone names, seats and counts are public structure and always shown;
//! - a card's handle is given only when the viewer may see that card before or after the move (so the interface can
//!   draw its face); a card the viewer cannot see travels as a face-down back and has no handle at all;
//! - a move between two hidden zones (the opponent's hand to their life, say) is reported with no handle: the viewer
//!   already sees both counts change and reads the event log, and nothing says which card moved.

use crate::dto::{MoveEnd, MoveView};
use std::collections::{BTreeMap, BTreeSet};
use tcggym_engine::state::Handle;
use tcggym_engine::view::{CardPlace, CardView, View};

/// Every card handle the viewer's view shows (face-up cards of hidden zones and attached cards included).
fn visible_handles(v: &View) -> BTreeSet<Handle> {
    fn add(c: &CardView, out: &mut BTreeSet<Handle>) {
        out.insert(c.handle);
        for a in &c.attached {
            add(a, out);
        }
    }
    let mut out = BTreeSet::new();
    for p in &v.players {
        for z in &p.zones {
            for c in z.cards.iter().flatten() {
                add(c, &mut out);
            }
            for f in &z.face_up {
                add(&f.card, &mut out);
            }
        }
    }
    out
}

/// The moves between two states of the same game, for the viewer whose views `pre_view` and `post_view` are.
pub fn moves_between(pre: &[CardPlace], post: &[CardPlace], pre_view: &View, post_view: &View) -> Vec<MoveView> {
    let before: BTreeMap<Handle, &CardPlace> = pre.iter().map(|p| (p.handle, p)).collect();
    let (seen_pre, seen_post) = (visible_handles(pre_view), visible_handles(post_view));
    let mut moves = Vec::new();
    for to in post {
        let Some(from) = before.get(&to.handle) else { continue };
        if (from.seat, &from.zone, from.host) == (to.seat, &to.zone, to.host) {
            continue;
        }
        let (face_from, face_to) = (seen_pre.contains(&to.handle), seen_post.contains(&to.handle));
        let end = |p: &CardPlace, seen: &BTreeSet<Handle>| MoveEnd { seat: p.seat, zone: p.zone.clone(), host: p.host.filter(|h| seen.contains(h)) };
        moves.push(MoveView { from: end(from, &seen_pre), to: end(to, &seen_post), handle: (face_from || face_to).then_some(to.handle), face_from, face_to });
    }
    moves
}
