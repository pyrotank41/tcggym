//! Translate only after filtering. Allocate in visible encounter order, never
//! from a card index or a count of cards mixed out of sight.
use super::*;
use tcggym_engine::{
    AttackTarget, Handle,
    observation::{PendingObs, TriggerObs},
    save::{TargetSave, UsedSave},
    view::{CardView, OptionView},
};

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct References {
    last: u32,
    visible: HashMap<Handle, Handle>,
}

impl References {
    pub fn retire_all(&mut self) {
        self.visible.clear();
    }

    pub fn forget(&mut self, shuffled: &[Handle]) {
        for h in shuffled {
            self.visible.remove(h);
        }
    }

    pub fn translate(&mut self, observation: &mut Observation) {
        let mut current = HashMap::new();
        visit(observation, |h| {
            *h = *current.entry(*h).or_insert_with(|| {
                self.visible.get(h).copied().unwrap_or_else(|| {
                    self.last += 1;
                    Handle(self.last)
                })
            });
        });
        self.visible = current;
    }
}

fn card(c: &mut CardView, map: &mut impl FnMut(&mut Handle)) {
    map(&mut c.handle);
    for child in &mut c.attached {
        card(child, map);
    }
}

fn trigger(t: &mut TriggerObs, map: &mut impl FnMut(&mut Handle)) {
    t.source.iter_mut().for_each(&mut *map);
    if let Some(d) = &mut t.detail {
        d.chosen.iter_mut().for_each(map);
    }
}

// Keep the matches exhaustive so a new choice or pending task requires review.
fn visit(o: &mut Observation, mut map: impl FnMut(&mut Handle)) {
    for p in &mut o.view.players {
        for z in &mut p.zones {
            for c in z.cards.iter_mut().flatten() {
                card(c, &mut map);
            }
            for c in &mut z.face_up {
                card(&mut c.card, &mut map);
            }
        }
        for r in &mut p.rules {
            r.eligible.iter_mut().flatten().for_each(&mut map);
        }
        for d in &mut p.delayed {
            d.source.iter_mut().chain(&mut d.chosen).for_each(&mut map);
        }
        for m in &mut p.turn_log {
            m.unit.iter_mut().for_each(&mut map);
        }
    }
    for zone in &mut o.view.table {
        for c in zone.cards.iter_mut().flatten() {
            card(c, &mut map);
        }
        for c in &mut zone.face_up {
            card(&mut c.card, &mut map);
        }
    }
    if let Some(hand) = &mut o.view.melds {
        for c in hand
            .melds
            .iter_mut()
            .flat_map(|m| &mut m.cards)
            .chain(&mut hand.deadwood)
        {
            card(c, &mut map);
        }
    }
    if let Some(round) = &mut o.view.round {
        if let Some(c) = &mut round.knock_card {
            card(c, &mut map);
        }
        for seat in &mut round.seats {
            for c in seat
                .melds
                .iter_mut()
                .flat_map(|m| m.cards.iter_mut().chain(&mut m.laid_off))
                .chain(&mut seat.deadwood)
            {
                card(c, &mut map);
            }
        }
    }
    for choice in &mut o.view.legal_choices {
        use Choice::*;
        match choice {
            Play { card, .. }
            | Activate { card, .. }
            | Select { card }
            | Redirect { card }
            | Counter { card }
            | Trigger { card, .. } => map(card),
            Attach { card, target, .. } | CounterTo { card, target } => {
                map(card);
                map(target);
            }
            Attack {
                attacker, target, ..
            } => {
                map(attacker);
                if let AttackTarget::Unit { card } = target {
                    map(card);
                }
            }
            Seat { .. } | Mode { .. } | EndPhase | Answer { .. } | Pass => (),
        }
    }
    if let Some(prompt) = &mut o.view.prompt {
        for option in &mut prompt.options {
            use OptionView::*;
            match option {
                Card { card, .. }
                | Redirect { card, .. }
                | Counter { card, .. }
                | Trigger { card, .. } => map(card),
                CounterTo { card, target, .. } => {
                    map(card);
                    map(target);
                }
                Mode { source, .. } => source.iter_mut().for_each(&mut map),
                Yes | No | Pass | Seat { .. } | Missing => (),
            }
        }
        if let Some(pick) = &mut prompt.resource_pick {
            pick.payment_cards.iter_mut().for_each(&mut map);
        }
        if let Some(g) = &mut prompt.give_rested {
            map(&mut g.target);
            g.cards.iter_mut().for_each(&mut map);
        }
    }
    for pick in &mut o.resource_picks {
        pick.candidates.iter_mut().chain(&mut pick.taken).chain(&mut pick.chosen).for_each(&mut map);
    }
    o.place_given_at_turn_start
        .iter_mut()
        .chain(&mut o.picked)
        .chain(&mut o.revealed_buffer)
        .chain(&mut o.cost_reveals)
        .chain(o.exposed.iter_mut().flatten().flatten())
        .for_each(&mut map);
    for used in &mut o.used {
        if let UsedSave::Card { handle, .. } = used {
            map(handle);
        }
    }
    for (x, y) in &mut o.memories {
        map(x);
        map(y);
    }
    for c in o
        .known_order
        .iter_mut()
        .flat_map(|z| &mut z.cards)
        .chain(&mut o.known_top)
    {
        map(&mut c.handle);
    }
    for task in &mut o.pending {
        use PendingObs::*;
        match task {
            Effect { source, detail, .. } => {
                source.iter_mut().for_each(&mut map);
                if let Some(d) = detail {
                    d.chosen.iter_mut().for_each(&mut map);
                }
            }
            AttackCost {
                attacker, target, ..
            }
            | Battle {
                source: attacker,
                target,
                ..
            } => {
                map(attacker);
                if let TargetSave::Unit { card } = target {
                    map(card);
                }
            }
            AttackPayment {
                attacker,
                target,
                cursor,
                ..
            } => {
                attacker
                    .iter_mut()
                    .chain(&mut cursor.chosen)
                    .for_each(&mut map);
                if let Some(TargetSave::Unit { card }) = target {
                    map(card);
                }
            }
            Setup { .. } | Window { .. } | Damage { .. } => (),
            Order { chosen, rest, .. } => {
                for t in chosen.iter_mut().chain(rest) {
                    trigger(t, &mut map);
                }
            }
            Taken { source, .. } | Enter { card: source, .. } => {
                source.iter_mut().for_each(&mut map)
            }
            FinishTaken { source, .. } => map(source),
            ClearReveals { cards } => cards.iter_mut().for_each(&mut map),
            DamageTriggers { visible } | EntryTriggers { visible } => {
                for (_, t) in visible {
                    trigger(t, &mut map);
                }
            }
            Replace { target, order, .. } => {
                map(target);
                if let Some(r) = order {
                    for (_, _, h) in r.declined.iter_mut().chain(&mut r.selected) {
                        map(h);
                    }
                }
            }
            DestroyGroup {
                remaining,
                confirmed,
                protection,
            } => {
                for (_, h) in remaining.iter_mut().chain(confirmed) {
                    map(h);
                }
                protection.affected.iter_mut().for_each(&mut map);
                for (_, (_, _, h)) in &mut protection.offered {
                    map(h);
                }
            }
        }
    }
}
