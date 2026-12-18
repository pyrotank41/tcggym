//! Record and replay. A game is fully described by the ruleset id and version, the pack
//! id and version, the seed, the decks and the sequence of choices.

use crate::error::{GameError, ReplayError};
use crate::catalog::{Game, Leaving};
use crate::pack::fnv1a;
use crate::state::{AttackTarget, CardInst, Choice, EffectTask, EndReason, GameResult, Opt, Purpose, State, TargetRef, Task, Used};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const REPLAY_FORMAT: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    pub format: u32,
    pub ruleset_id: String,
    pub ruleset_version: String,
    pub pack_id: String,
    pub pack_version: String,
    pub pack_hash: String,
    pub seed: u64,
    pub decks: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deck_formats: Vec<Option<String>>,
    pub choices: Vec<Choice>,
    /// How the game stood after the last recorded choice. `run` checks all three, so a
    /// truncated or altered replay is detected even if every choice is still legal.
    pub final_result: Option<GameResult>,
    pub final_turn: u32,
    /// Fingerprint of the whole final state (FNV-1a 64, hex; a sanity check, not security).
    pub final_hash: String,
}

fn hash_origin(w: &mut impl FnMut(u64), origin: Option<crate::state::ExpiryOrigin>) {
    if let Some(origin) = origin {
        for value in [0xe8f1, origin.group, origin.controller as u64, origin.def as u64, origin.effect as u64] {
            w(value);
        }
    }
}

fn hash_card(w: &mut impl FnMut(u64), c: &CardInst) {
    w(c.def as u64);
    w(c.rested as u64);
    w(c.handle.0 as u64);
    w(c.mods.len() as u64);
    for (s, a) in &c.mods {
        w(*s as u64);
        w(*a as u64);
    }
    // Battle-long bonuses are written only when there are some, so older replays keep their fingerprint.
    if !c.battle_mods.is_empty() {
        w(0xba77_1e00);
        w(c.battle_mods.len() as u64);
        for (s, a) in &c.battle_mods {
            w(*s as u64);
            w(*a as u64);
        }
    }
    // Granted flags are written only when there are some, so older replays keep their fingerprint.
    if !c.grants.is_empty() {
        w(0x6a47_5e00);
        w(c.grants.len() as u64);
        for (f, b) in &c.grants {
            w(*f as u64);
            w(*b as u64);
        }
    }
    // Lasting bonuses and grants are written only when there are some, so older replays keep their fingerprint.
    if !c.lasting_mods.is_empty() || !c.lasting_grants.is_empty() {
        w(0x1a57_0000);
        w(c.lasting_mods.len() as u64);
        for (s, a, u, origin) in &c.lasting_mods {
            w(*s as u64);
            w(*a as u64);
            w(*u as u64);
            hash_origin(w, *origin);
        }
        w(c.lasting_grants.len() as u64);
        for (f, u, origin) in &c.lasting_grants {
            w(*f as u64);
            w(*u as u64);
            hash_origin(w, *origin);
        }
    }
    // Base values set by effects are written only when there are some, so older replays keep their fingerprint.
    if !c.base_sets.is_empty() {
        w(0xba5e);
        for set in &c.base_sets {
            w(set.stat as u64 | (u64::from(set.fixed) << 63));
            w(set.value as u64);
            w(set.until as u64);
            hash_origin(w, set.origin);
        }
    }
    w(c.entered as u64);
    w(c.face_up as u64);
    w(c.attached.len() as u64);
    for a in &c.attached {
        hash_card(w, a);
    }
}

fn hash_effect(w: &mut impl FnMut(u64), e: &EffectTask) {
    for x in [e.player as u64, e.source.0 as u64, e.def as u64, e.effect as u64, e.stage as u64, e.action as u64, e.sub as u64] {
        w(x);
    }
}

impl State {
    /// The replay record of this game so far.
    pub fn replay(&self) -> Replay {
        let g = &self.game.0;
        Replay {
            format: REPLAY_FORMAT,
            ruleset_id: g.ruleset.id.clone(),
            ruleset_version: g.ruleset.version.clone(),
            pack_id: g.manifest.pack_id.clone(),
            pack_version: g.manifest.pack_version.clone(),
            pack_hash: g.pack_hash.clone(),
            seed: self.seed,
            deck_formats: self.deck_ids.iter().map(|&d| g.decks[d].format.clone()).collect(),
            decks: self.deck_ids.iter().map(|&d| g.decks[d].id.clone()).collect(),
            choices: self.history.clone(),
            final_result: self.result.clone(),
            final_turn: self.turn,
            final_hash: self.state_hash(),
        }
    }

    /// Fingerprint of everything that defines the game state: cards in every zone, counters,
    /// the random generator, the effect queue and any open question. Written field by field
    /// (not through `Debug`) so it is stable across compiler versions.
    pub fn state_hash(&self) -> String {
        if let Some(f) = &self.family {
            return f.hash(self.seed);
        }
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut w = |x: u64| fnv1a(&mut h, &x.to_le_bytes());
        w(self.seed);
        w(self.deck_ids.len() as u64);
        for d in &self.deck_ids {
            w(*d as u64);
        }
        for a in &self.alive {
            w(*a as u64);
        }
        for x in self.rng.state_words() {
            w(x);
        }
        w(self.turn as u64);
        w(self.active as u64);
        w(self.phase as u64);
        w(self.phase_started as u64);
        w(self.actions_this_turn as u64);
        w(self.first_seat as u64);
        for t in &self.turns_taken {
            w(*t as u64);
        }
        if self.ending {
            w(0xe4d1_4700);
        }
        w(self.used.len() as u64);
        for u in &self.used {
            match *u {
                Used::Card(h, e) => {
                    w(1);
                    w(h.0 as u64);
                    w(e as u64)
                }
                Used::Name(g, e) => {
                    w(2);
                    w(g as u64);
                    w(e as u64)
                }
            }
        }
        for p in &self.players {
            for z in &p.zones {
                w(z.len() as u64);
                for c in z {
                    hash_card(&mut w, c);
                }
            }
            for c in &p.counters {
                w(*c as u64);
            }
            w(p.known_bottom.len() as u64);
            for h in &p.known_bottom {
                w(h.0 as u64);
            }
            if !p.known_top.is_empty() {
                w(0x74_6f_70);
                w(p.known_top.len() as u64);
                for h in &p.known_top {
                    w(h.0 as u64);
                }
            }
            // a pending deck-out loss only when set, so older replays keep their fingerprint
            if p.deck_out_pending {
                w(0xdec0);
            }
            if p.extra_turns > 0 {
                w(0xe7a0);
                w(p.extra_turns as u64);
            }
            // the record of the turn only when it holds something
            if !p.turn_log.is_empty() {
                w(0x7e10);
                for m in &p.turn_log {
                    let k = match m.kind {
                        crate::catalog::MarkKind::Activated => 1,
                        crate::catalog::MarkKind::Destroyed => 2,
                        crate::catalog::MarkKind::Battled => 3,
                        crate::catalog::MarkKind::Revealed => 4,
                        crate::catalog::MarkKind::HandTrashed => 5,
                    };
                    for x in [k, m.def as u64, m.unit.map_or(0, |h| h.0 as u64 + 1), m.other as u64] {
                        w(x);
                    }
                }
            }
            // player rules are written only when there are some, so older replays keep their fingerprint
            if !p.rules.is_empty() {
                w(0x7a1e);
                for r in &p.rules {
                    for x in [r.def as u64, r.effect as u64, r.action as u64, r.controller as u64, r.until as u64] {
                        w(x);
                    }
                    hash_origin(&mut w, r.origin);
                    if let Some(eligible) = &r.eligible {
                        w(0x7a1f);
                        w(eligible.len() as u64);
                        for handle in eligible {
                            w(handle.0 as u64);
                        }
                    }
                }
            }
        }
        // what cards remember, only when they remember something
        if !self.memories.is_empty() {
            w(0x91e);
            for (a, b) in &self.memories {
                w(a.0 as u64);
                w(b.0 as u64);
            }
        }
        // the picks of a bonus under way, only when there are some
        if !self.picked.is_empty() {
            w(0x91c);
            for h in &self.picked {
                w(h.0 as u64);
            }
        }
        // Life cards an effect revealed, only when there are some
        if !self.revealed_buffer.is_empty() {
            w(0x91d);
            for h in &self.revealed_buffer {
                w(h.0 as u64);
            }
        }
        if let Some(target) = self.place_given_at_turn_start {
            w(0x91e);
            w(target.0 as u64);
        }
        if !self.cost_reveals.is_empty() {
            w(0x91f);
            w(self.cost_reveals.len() as u64);
            for handle in &self.cost_reveals {
                w(handle.0 as u64);
            }
        }
        // effects kept for the end of the turn are written only when there are some, so older replays keep their fingerprint
        for (pi, p) in self.players.iter().enumerate() {
            if !p.delayed.is_empty() {
                w(0xde1a);
                w(pi as u64);
                for d in &p.delayed {
                    for x in [d.def as u64, d.effect as u64, d.action as u64, d.source.0 as u64, d.chosen.map_or(u64::MAX, |h| h.0 as u64), d.turn as u64] {
                        w(x);
                    }
                }
            }
        }
        // The recorded choices too: two different choice lists can end in the same board.
        w(self.history.len() as u64);
        for c in &self.history {
            match *c {
                Choice::EndPhase => w(0),
                Choice::Play { action, card } => {
                    w(1);
                    w(action as u64);
                    w(card.0 as u64)
                }
                Choice::Attack { action, attacker, target } => {
                    w(2);
                    w(action as u64);
                    w(attacker.0 as u64);
                    match target {
                        AttackTarget::Player { seat } => w(u64::MAX - seat as u64),
                        AttackTarget::Unit { card } => w(card.0 as u64),
                    }
                }
                Choice::Select { card } => {
                    w(3);
                    w(card.0 as u64)
                }
                Choice::Answer { yes } => {
                    w(4);
                    w(yes as u64)
                }
                Choice::Pass => w(5),
                Choice::Attach { action, card, target } => {
                    w(6);
                    w(action as u64);
                    w(card.0 as u64);
                    w(target.0 as u64)
                }
                Choice::Redirect { card } => {
                    w(7);
                    w(card.0 as u64)
                }
                Choice::Counter { card } => {
                    w(8);
                    w(card.0 as u64)
                }
                Choice::CounterTo { card, target } => {
                    w(13);
                    w(card.0 as u64);
                    w(target.0 as u64);
                }
                Choice::Seat { seat } => {
                    w(9);
                    w(seat as u64)
                }
                Choice::Trigger { card, effect } => {
                    w(10);
                    w(card.0 as u64);
                    w(effect as u64)
                }
                Choice::Activate { card, effect } => {
                    w(11);
                    w(card.0 as u64);
                    w(effect as u64)
                }
                Choice::Mode { index } => {
                    w(12);
                    w(index as u64)
                }
            }
        }
        w(self.stack.len() as u64);
        for t in &self.stack {
            match t {
                Task::Effect(e) => {
                    for x in [1, e.player as u64, e.source.0 as u64, e.def as u64, e.effect as u64, e.stage as u64, e.action as u64, e.sub as u64] {
                        w(x);
                    }
                    // written only when set, so games without it hash as before
                    if let Some(h) = e.chosen {
                        w(0x7c);
                        w(h.0 as u64);
                    }
                    if let Some(v) = e.number {
                        w(0x7d);
                        w(v as u64);
                    }
                    if let Some(group) = e.expiry_group {
                        w(0xe8f2);
                        w(group);
                    }
                }
                Task::Window { window, actor, responders, pos, passes, depth } => {
                    for x in [3, *window as u64, *actor as u64, responders.len() as u64, *pos as u64, *passes as u64, *depth as u64] {
                        w(x);
                    }
                    for r in responders {
                        w(*r as u64);
                    }
                }
                Task::AttackCost { player, action, attacker, target, left } => {
                    let (k, u) = match target {
                        TargetRef::Player(s) => (0, *s as u64),
                        TargetRef::Unit(u) => (1, u.0 as u64),
                    };
                    for x in [11, *player as u64, *action as u64, attacker.0 as u64, k, u, *left as u64] {
                        w(x);
                    }
                }
                Task::AttackPayment { player, action, attacker, target, flags, legacy_discard, cursor } => {
                    let (kind, value) = match target {
                        TargetRef::Player(seat) => (0, *seat as u64),
                        TargetRef::Unit(card) => (1, card.0 as u64),
                    };
                    for value in [12, *player as u64, *action as u64, attacker.0 as u64, kind, value, *legacy_discard as u64,
                        cursor.part as u64, cursor.sub as u64, cursor.chosen.map_or(u64::MAX, |card| card.0 as u64), flags.len() as u64] {
                        w(value);
                    }
                    for flag in flags { w(*flag as u64); }
                }
                Task::Battle { player, source, target, action, bonus, redirects, step, held_blocker } => {
                    let (k, u) = match target {
                        TargetRef::Player(s) => (0, *s as u64),
                        TargetRef::Unit(u) => (1, u.0 as u64),
                    };
                    for x in [2, *player as u64, source.0 as u64, k, u, *action as u64, *bonus as u64, *redirects as u64] {
                        w(x);
                    }
                    // covered only when set, so games without battle end steps hash as before
                    if *step != 0 {
                        w(0x5eb);
                        w(*step as u64);
                    }
                    // likewise covered only when set
                    if *held_blocker {
                        w(0xb10c);
                    }
                }
                Task::Setup { step, pos } => {
                    for x in [4, *step as u64, *pos as u64] {
                        w(x);
                    }
                }
                Task::Replace { player, target, leaving, tried, payment, applying, order } => {
                    let (k, to, top) = match leaving {
                        Leaving::DestroyedInBattle => (0, 0, false),
                        Leaving::DestroyedByEffect => (1, 0, false),
                        Leaving::Move { to, top, .. } => (2, *to as u64, *top),
                        Leaving::Rest => (3, 0, false),
                        Leaving::Damage { n, discard_damage_cards, .. } => (4, *n as u64, *discard_damage_cards),
                    };
                    for x in [10, *player as u64, target.0 as u64, k, to, top as u64, *tried as u64] {
                        w(x);
                    }
                    if let Leaving::Damage { dealer, hit_by, .. } = leaving {
                        for x in [*dealer as u64, hit_by.map_or(u64::MAX, |h| h.0 as u64)] {
                            w(x);
                        }
                    }
                    let mut flags = u64::from(*payment) | (u64::from(*applying) << 1);
                    if let Leaving::Move { face_up, private, reveal, .. } = leaving {
                        flags |= (u64::from(*face_up) << 2) | (u64::from(*private) << 3) | (u64::from(*reveal) << 4);
                    }
                    if flags != 0 {
                        w(0x72657000 | flags);
                    }
                    if let Some(order) = order {
                        w(0x72706f);
                        w(order.declined.len() as u64);
                        w(u64::from(order.selected.is_some()));
                        for &(def, effect, source) in order.declined.iter().chain(&order.selected) {
                            w(def as u64);
                            w(effect.map_or(u64::MAX, |effect| effect as u64));
                            w(source.0 as u64);
                        }
                    }
                }
                Task::DestroyGroup { remaining, confirmed, protection } => {
                    w(13);
                    w(remaining.len() as u64);
                    w(confirmed.len() as u64);
                    for (player, target) in remaining.iter().chain(confirmed) {
                        w(*player as u64);
                        w(target.0 as u64);
                    }
                    if !protection.is_empty() {
                        w(0x677270);
                        w(protection.offered.len() as u64);
                        for (owner, (def, effect, source)) in &protection.offered {
                            for value in [*owner as u64, *def as u64, effect.map_or(u64::MAX, |effect| effect as u64), source.0 as u64] {
                                w(value);
                            }
                        }
                        w(protection.affected.len() as u64);
                        for handle in &protection.affected {
                            w(handle.0 as u64);
                        }
                        w(u64::from(protection.count));
                    }
                }
                Task::Damage { player, left, discard_damage_cards, was_empty } => {
                    for x in [9, *player as u64, *left as u64, *discard_damage_cards as u64, *was_empty as u64] {
                        w(x);
                    }
                }
                Task::Taken { player, source, def } => {
                    for x in [6, *player as u64, source.0 as u64, *def as u64] {
                        w(x);
                    }
                }
                Task::FinishTaken { player, source } => {
                    for value in [15, *player as u64, source.0 as u64] {
                        w(value);
                    }
                }
                Task::ClearReveals(cards) => {
                    w(16);
                    w(cards.len() as u64);
                    for handle in cards {
                        w(handle.0 as u64);
                    }
                }
                Task::DamageTriggers(batch) | Task::EntryTriggers(batch) => {
                    w(if matches!(t, Task::EntryTriggers(_)) { 17 } else { 14 });
                    w(batch.len() as u64);
                    for effect in batch {
                        hash_effect(&mut w, effect);
                    }
                }
                Task::Enter { player, card, action, fire_play, rested, grouped } => {
                    for x in [7, *player as u64, card.0 as u64, action.map_or(u64::MAX, |a| a as u64), *fire_play as u64] {
                        w(x);
                    }
                    // covered only when set, so older games hash as before
                    if *rested {
                        w(8);
                    }
                    if *grouped {
                        w(0x656e7472);
                    }
                }
                Task::Order { player, chosen, rest } => {
                    for x in [5, *player as u64, chosen.len() as u64, rest.len() as u64] {
                        w(x);
                    }
                    for e in chosen.iter().chain(rest.iter()) {
                        hash_effect(&mut w, e);
                    }
                }
            }
        }
        match &self.prompt {
            None => w(0),
            Some(p) => {
                w(1);
                w(p.player as u64);
                w(match p.purpose {
                    Purpose::PayCost => 0,
                    Purpose::Discard => 1,
                    Purpose::Target => 2,
                    Purpose::TakeTop => 3,
                    Purpose::Respond => 4,
                    Purpose::FirstPlayer => 5,
                    Purpose::Mulligan => 6,
                    Purpose::Order => 7,
                    Purpose::Taken => 8,
                    Purpose::Search => 9,
                    Purpose::BottomOrder => 10,
                    Purpose::Pick => 11,
                    Purpose::Replace => 12,
                    Purpose::CostDiscard => 13,
                    Purpose::CostPick => 14,
                    Purpose::TopOrBottom => 15,
                    Purpose::ChooseOne => 16,
                    Purpose::HowMany => 17,
                    Purpose::TopOrder => 18,
                    Purpose::PlaceEnd => 19,
                    Purpose::DelayedOrder => 20,
                    Purpose::ReplaceInstead => 21,
                    Purpose::LookBuffer => 22,
                    Purpose::BufferPlace => 23,
                    Purpose::BufferToLibrary => 24,
                    Purpose::BufferOrder => 25,
                    Purpose::May => 26,
                    Purpose::ReturnResource => 27,
                    Purpose::ChooseNumber => 28,
                    Purpose::Peek => 29,
                    Purpose::ReplaceMay => 30,
                    Purpose::CostAlternative => 31,
                    Purpose::MoveGiven => 32,
                    Purpose::PlayFirst => 33,
                    Purpose::BlindHand => 34,
                    Purpose::ArrangeHand => 35,
                    Purpose::ReplacementOrder => 36,
                    Purpose::EndPhaseOrder => 37,
                    Purpose::ResourcePick => 38,
                });
                w(p.auto as u64);
                w(p.options.len() as u64);
                for o in &p.options {
                    match *o {
                        Opt::Yes => w(10),
                        Opt::No => w(11),
                        Opt::Card(h) => {
                            w(12);
                            w(h.0 as u64)
                        }
                        Opt::Pass => w(15),
                        Opt::Redirect(h) => {
                            w(16);
                            w(h.0 as u64)
                        }
                        Opt::Counter(h) => {
                            w(17);
                            w(h.0 as u64)
                        }
                        Opt::CounterTo { card, target } => {
                            w(21);
                            w(card.0 as u64);
                            w(target.0 as u64);
                        }
                        Opt::Seat(sn) => {
                            w(18);
                            w(sn as u64)
                        }
                        Opt::Trigger { card, effect } => {
                            w(19);
                            w(card.0 as u64);
                            w(effect as u64)
                        }
                        Opt::Mode(k) => {
                            w(20);
                            w(k as u64)
                        }
                    }
                }
            }
        }
        // open questions about which resource cards a rule used (only games with resource variants have them, so other
        // games keep their hashes)
        for pick in &self.resource_picks {
            w(39);
            w(pick.decider as u64);
            w(pick.owner as u64);
            w(pick.kind as u64);
            for list in [&pick.candidates, &pick.taken, &pick.chosen] {
                w(list.len() as u64);
                for card in list {
                    w(card.0 as u64);
                }
            }
        }
        match &self.result {
            None => w(0),
            Some(GameResult { winner, reason }) => {
                w(1);
                w(winner.map_or(u64::MAX, |x| x as u64));
                match reason {
                    EndReason::CounterLoss { counter } => {
                        w(1);
                        fnv1a(&mut h, counter.as_bytes());
                    }
                    EndReason::DeckOut => w(2),
                    EndReason::TurnLimit => w(3),
                    EndReason::DamageOut => w(4),
                    EndReason::Loop => w(5),
                    EndReason::Effect => w(6),
                    EndReason::Score => w(7),
                }
            }
        }
        format!("{h:016x}")
    }
}

impl Replay {
    /// Apply a recorded step, including a historical off-defender counter when
    /// that exact choice was offered by the old rules in this position.
    pub fn apply_step(&self, state: &mut State, step: usize) -> Result<(), GameError> {
        let choice = *self.choices.get(step).ok_or(GameError::IllegalChoice)?;
        if matches!(choice, Choice::Counter { .. } | Choice::CounterTo { .. })
            && !state.legal_choices().contains(&choice)
            && let Some(options) = state.response_prompt_options(true)
            && let Some(option) = options.into_iter().find(|o| o.choice() == choice)
        {
            state.prompt.as_mut().expect("response prompt exists").options.push(option);
        }
        state.apply(choice)
    }

    /// Rebuild the game by playing every recorded choice. Fails if the replay belongs to
    /// another ruleset or pack version, or a choice is not legal.
    pub fn run(&self, game: Arc<Game>) -> Result<State, ReplayError> {
        let mismatch = |what: &str, a: &str, b: &str| ReplayError::Mismatch(format!("{what}: replay has `{a}`, pack has `{b}`"));
        if self.format != REPLAY_FORMAT {
            return Err(ReplayError::Mismatch(format!("replay format {} is not supported", self.format)));
        }
        if self.ruleset_id != game.ruleset.id {
            return Err(mismatch("ruleset id", &self.ruleset_id, &game.ruleset.id));
        }
        if self.ruleset_version != game.ruleset.version {
            return Err(mismatch("ruleset version", &self.ruleset_version, &game.ruleset.version));
        }
        if self.pack_id != game.manifest.pack_id {
            return Err(mismatch("pack id", &self.pack_id, &game.manifest.pack_id));
        }
        if self.pack_version != game.manifest.pack_version {
            return Err(mismatch("pack version", &self.pack_version, &game.manifest.pack_version));
        }
        if self.pack_hash != game.pack_hash {
            return Err(mismatch("pack hash", &self.pack_hash, &game.pack_hash));
        }
        if !self.deck_formats.is_empty() && self.deck_formats != game.deck_formats(&self.decks) {
            return Err(ReplayError::Mismatch("The recorded deck formats do not match this game.".into()));
        }
        let mut st = State::new(game, self.seed, &self.decks)
            .map_err(|error: GameError| ReplayError::Game { step: 0, error })?;
        for i in 0..self.choices.len() {
            self.apply_step(&mut st, i).map_err(|error| ReplayError::Game { step: i + 1, error })?;
        }
        if st.result != self.final_result {
            return Err(ReplayError::Mismatch(format!(
                "final result: replay says {:?}, playing the choices gives {:?}",
                self.final_result, st.result
            )));
        }
        if st.turn != self.final_turn {
            return Err(ReplayError::Mismatch(format!(
                "final turn: replay says {}, playing the choices gives {}",
                self.final_turn, st.turn
            )));
        }
        let hash = st.state_hash();
        if hash != self.final_hash {
            // A replay can end at an open question, including when the game was conceded.
            let legacy_hash = st.response_prompt_options(true).map(|options| {
                let mut legacy = st.clone();
                legacy.prompt.as_mut().expect("response prompt exists").options = options;
                legacy.state_hash()
            });
            if legacy_hash.as_deref() != Some(&self.final_hash) {
                return Err(ReplayError::Mismatch(format!(
                    "final state: replay says hash {}, playing the choices gives {hash}",
                    self.final_hash
                )));
            }
        }
        Ok(st)
    }
}
