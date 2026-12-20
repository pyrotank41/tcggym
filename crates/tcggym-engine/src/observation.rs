//! What a program player gets: an [`Observation`], and a way to rebuild a full game state that is
//! consistent with it (milestone 2).
//!
//! An observation is everything one seat may know, in a stable, serialisable shape: the
//! [`View`] (zones the seat may see, counters, the open question if it is the seat's, the
//! legal choices) plus the public bookkeeping needed to rebuild the state (turn, phase, the
//! pending effect queue, the decks each seat plays). It never contains the secret generator,
//! the order of any hidden zone, or the contents of a zone the seat may not see.
//!
//! [`Observation::sample`] fills the hidden cards from the multiset of cards that must be
//! there (each seat's deck list minus the cards already seen), using a caller-supplied seed.
//! The state it returns reproduces the observation exactly (checked before it is returned),
//! so a search can play out "what could be going on" without ever seeing the real hidden
//! cards. The returned state has an empty choice history and a fresh random generator; do not
//! compare its replay with the real game's.
//!
//! Format: `OBSERVATION_FORMAT` (see the constant below). Documented in `docs/FORMAT_V0.md`.

use crate::error::SampleError;
use crate::catalog::*;
use crate::rng::Rng;
use crate::save::*;
use crate::state::*;
use crate::view::{CardView, OptionView, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const OBSERVATION_FORMAT: u32 = 4;

fn cost_uses_hidden_cards(game: &Game, cost: &Cost) -> bool {
    let narrow = |filter: &Filter| !(0..game.cards.len()).all(|index| filter.matches_def(game, index));
    match cost {
        Cost::Either(alternatives) => alternatives.iter().any(|part| cost_uses_hidden_cards(game, part)),
        Cost::Discard { filter, .. } => narrow(filter),
        Cost::Choose { block, .. } => block.selector().is_some_and(|selector| {
            selector.filter.zones().any(|zone| game.ruleset.zones[zone].visibility != Visibility::Public) && narrow(&selector.filter)
        }),
        _ => false,
    }
}

/// What the viewer may know about one waiting task of the effect queue (bottom first).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PendingObs {
    /// A card's effect is resolving. `source` and `detail` are `None` when the source card is in a
    /// zone the viewer may not see (so which card and which effect it is stays secret, and the
    /// handle of a hidden card is never given out).
    Effect { player: usize, source: Option<Handle>, detail: Option<EffectDetail> },
    /// An attack that still waits for its controller to trash `left` hand cards before it is declared (public: the attack is open;
    /// which cards are trashed is chosen from a hand nobody else sees).
    AttackCost { player: usize, action: usize, attacker: Handle, target: TargetSave, left: u32 },
    AttackPayment {
        player: usize,
        action: usize,
        attacker: Option<Handle>,
        target: Option<TargetSave>,
        flags: Vec<usize>,
        legacy_discard: u32,
        cursor: CostCursor,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        chosen_hidden: bool,
    },
    /// An attack waiting to be carried out. `bonus` (the defence added by counters so far) and
    /// `redirects` are public: counters are discarded face up.
    /// `step`: how far the battle's end has got (0 before the damage step).
    Battle {
        player: usize,
        source: Handle,
        target: TargetSave,
        action: usize,
        bonus: i64,
        redirects: u32,
        #[serde(default, skip_serializing_if = "is_zero_u8")]
        step: u8,
        /// The attacked unit already had [Blocker] when attacked (public: the board shows it); left out when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        held_blocker: bool,
    },
    /// The setup steps are running: `step` is in progress, `pos` players have been asked of it.
    Setup { step: usize, pos: usize },
    /// A player is ordering their queued triggers: `chosen` resolve first (in order), `rest`
    /// are still to be placed.
    Order { player: usize, chosen: Vec<TriggerObs>, rest: Vec<TriggerObs> },
    /// An open response window: `responders` are asked in turn starting at `pos`.
    Window {
        window: usize,
        actor: usize,
        responders: Vec<usize>,
        pos: usize,
        passes: usize,
        #[serde(default)]
        depth: u32,
    },
    /// A player is deciding whether to use the `on-taken` effects of a card just taken from their
    /// damage zone. Asked for every taken card, so it tells nothing about the card. `source` and
    /// `card` are `None` when the card is in a zone the viewer may not see (always, for the
    /// opponent of a hidden hand).
    Taken { player: usize, source: Option<Handle>, card: Option<String> },
    FinishTaken { player: usize, source: Handle },
    ClearReveals { cards: Vec<Handle> },
    DamageTriggers { visible: Vec<(usize, TriggerObs)> },
    EntryTriggers { visible: Vec<(usize, TriggerObs)> },
    /// A card on the field would leave it and a replacement effect of its owner `player` may apply (public: the card is on the field
    /// and the effect's text is open).
    Replace {
        player: usize,
        target: Handle,
        leaving: crate::save::LeavingSave,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        tried: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        payment: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        applying: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        order: Option<crate::state::ReplacementProgress>,
    },
    DestroyGroup {
        remaining: Vec<(usize, Handle)>,
        confirmed: Vec<(usize, Handle)>,
        #[serde(default, skip_serializing_if = "GroupProtection::is_empty")]
        protection: GroupProtection,
    },
    /// The rest of a damage dealt one point at a time: `left` points still to deal to `player` (public: damage is open).
    Damage {
        player: usize,
        left: u32,
        #[serde(default, alias = "banish", skip_serializing_if = "std::ops::Not::not")]
        discard_damage_cards: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        was_empty: bool,
    },
    /// A card is about to enter play and the board is full: its player chooses a unit to send away. `card` is
    /// `None` when the card is in a zone the viewer may not see.
    Enter {
        player: usize,
        card: Option<Handle>,
        id: Option<String>,
        action: Option<usize>,
        fire_play: bool,
        /// The card enters tired (written only when set).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        rested: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        grouped: bool,
    },
}

/// A trigger waiting to be ordered. `detail` is `None` when the source card is in a zone the
/// viewer may not see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerObs {
    pub source: Option<Handle>,
    pub detail: Option<TriggerDetail>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerDetail {
    pub card: String,
    pub effect: usize,
    /// The card the trigger already remembers (a played card, on the field), when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Handle>,
}

/// A card whose identity and place the viewer has learned although its zone is hidden.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownCard {
    pub handle: Handle,
    pub id: String,
}

/// What the viewer knows about the order of the bottom of one of their own hidden zones (for
/// example after a "look at the top" effect put the cards it showed on the bottom in an order
/// they chose): `cards` are listed from top to bottom and are the last cards of the zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownOrder {
    pub zone: String,
    pub cards: Vec<KnownCard>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectDetail {
    pub card: String,
    pub effect: usize,
    pub stage: u8,
    pub action: usize,
    pub sub: u32,
    /// The card the latest step acted on ("that card"), when the viewer may see where it lies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Handle>,
    /// True when the effect remembers a card the viewer cannot see (the position then cannot be rebuilt).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chosen_hidden: bool,
    /// The number the controller chose in this effect (public: it is said aloud).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry_group: Option<u64>,
}

/// Everything one seat may know. See the module notes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub format: u32,
    pub ruleset_id: String,
    pub ruleset_version: String,
    pub pack_id: String,
    pub pack_version: String,
    pub pack_hash: String,
    /// The deck each seat plays. Deck lists are public unless the ruleset says `deck_lists: secret`; then
    /// only the viewer's own deck is named and the others are `None` (their order and who holds which card
    /// are never public).
    pub decks: Vec<Option<String>>,
    pub phase_started: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_given_at_turn_start: Option<Handle>,
    pub actions_this_turn: u32,
    /// The seat that moves first.
    pub first_seat: usize,
    /// How many turns each seat has started.
    pub turns_taken: Vec<u32>,
    /// `activate` abilities used this turn (public: using one is a public act).
    pub used: Vec<UsedSave>,
    /// The last phase is over and end-of-turn effects are resolving (public).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ending: bool,
    /// The cards an "up to N" bonus under way has picked so far (public: units on the field picked in the open).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picked: Vec<Handle>,
    /// What cards remember for the rest of the turn (public: units on the field).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memories: Vec<(Handle, Handle)>,
    /// Life cards an effect revealed until it is over (public: they lie face up).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(alias = "revealed_life")]
    pub revealed_buffer: Vec<Handle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost_reveals: Vec<Handle>,
    /// Open questions about which resource cards a rule used (public: resource cards lie in open zones).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_picks: Vec<crate::save::ResourcePickSave>,
    /// The effect queue, bottom first. Non-empty exactly while a question or window is open.
    pub pending: Vec<PendingObs>,
    /// For every seat and zone the viewer may not see: the handles of the cards in it that the
    /// observation names (in legal choices, questions or the queue), sorted by handle, so the list does not reveal where in the zone a card sits. A card is
    /// never named by anything else, and the opponent's hand stays a bare count.
    pub exposed: Vec<Vec<Vec<Handle>>>,
    /// What the viewer has learned about the order of the bottom of their own hidden zones.
    /// Optional: missing means nothing is known, and a sampler then treats the order as unknown.
    #[serde(default)]
    pub known_order: Vec<KnownOrder>,
    /// Known prefix of the viewer's deck, from top down.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_top: Vec<KnownCard>,
    /// The viewer's [`View`]: counters, visible zones, the question and legal choices.
    pub view: View,
}

fn handles_of_choice(c: &Choice, out: &mut BTreeSet<Handle>) {
    match *c {
        Choice::Play { card, .. }
        | Choice::Activate { card, .. }
        | Choice::Select { card }
        | Choice::Redirect { card }
        | Choice::Counter { card }
        | Choice::Trigger { card, .. } => {
            out.insert(card);
        }
        Choice::Attach { card, target, .. } | Choice::CounterTo { card, target } => {
            out.insert(card);
            out.insert(target);
        }
        Choice::Seat { .. } | Choice::Mode { .. } => {}
        Choice::Attack { attacker, target, .. } => {
            out.insert(attacker);
            if let AttackTarget::Unit { card } = target {
                out.insert(card);
            }
        }
        Choice::EndPhase | Choice::Answer { .. } | Choice::Pass => {}
    }
}

impl State {
    /// What `viewer` may know right now, including their legal choices.
    pub fn observe(&self, viewer: usize) -> Observation {
        let g = &self.game.0;
        let rs = &g.ruleset;
        if self.family.is_some() {
            // A rules-family game: everything a seat may know is in its view.
            return Observation {
                format: OBSERVATION_FORMAT,
                ruleset_id: rs.id.clone(),
                ruleset_version: rs.version.clone(),
                pack_id: g.manifest.pack_id.clone(),
                pack_version: g.manifest.pack_version.clone(),
                pack_hash: g.pack_hash.clone(),
                decks: self.deck_ids.iter().map(|&d| Some(g.decks[d].id.clone())).collect(),
                phase_started: false,
                place_given_at_turn_start: None,
                actions_this_turn: 0,
                first_seat: 0,
                turns_taken: vec![0; self.deck_ids.len()],
                used: Vec::new(),
                ending: false,
                picked: Vec::new(),
                memories: Vec::new(),
                revealed_buffer: Vec::new(),
                cost_reveals: Vec::new(),
                resource_picks: Vec::new(),
                pending: Vec::new(),
                exposed: vec![Vec::new(); self.deck_ids.len()],
                known_order: Vec::new(),
                known_top: Vec::new(),
                view: self.view(viewer),
            };
        }
        let view = self.view(viewer);
        let mut named: BTreeSet<Handle> = BTreeSet::new();
        for c in &view.legal_choices {
            handles_of_choice(c, &mut named);
        }
        if let Some(p) = &view.prompt {
            for o in &p.options {
                match o {
                    OptionView::Card { card, .. }
                    | OptionView::Redirect { card, .. }
                    | OptionView::Counter { card, .. }
                    | OptionView::Trigger { card, .. } => {
                        named.insert(*card);
                    }
                    _ => {}
                }
            }
        }
        let used: Vec<UsedSave> = self
            .used
            .iter()
            .map(|u| match *u {
                Used::Card(handle, effect) => {
                    named.insert(handle);
                    UsedSave::Card { handle, effect }
                }
                Used::Name(group, effect) => UsedSave::Name { card: g.cards[group].id.clone(), effect },
            })
            .collect();
        let lib_name = rs.zones[rs.roles.library].name.clone();
        // The engine keeps `known_bottom` a true suffix of the library at every zone move; should a
        // handle ever be missing anyway, nothing is claimed (never an empty id).
        let ids: Vec<Option<String>> = self.players[viewer]
            .known_bottom
            .iter()
            .map(|h| self.players[viewer].zones[rs.roles.library].iter().find(|c| c.handle == *h).map(|c| g.cards[c.def].id.clone()))
            .collect();
        let known_order: Vec<KnownOrder> = if ids.is_empty() || ids.iter().any(|i| i.is_none()) {
            Vec::new()
        } else {
            let cards = self.players[viewer]
                .known_bottom
                .iter()
                .zip(ids)
                .map(|(h, id)| {
                    named.insert(*h);
                    KnownCard { handle: *h, id: id.unwrap_or_default() }
                })
                .collect();
            vec![KnownOrder { zone: lib_name, cards }]
        };
        let owner = &self.players[viewer];
        let known_top: Vec<KnownCard> = owner.zones[rs.roles.library].iter()
            .take(owner.known_top.len().min(owner.zones[rs.roles.library].len() - owner.known_bottom.len()))
            .map(|card| {
                named.insert(card.handle);
                KnownCard { handle: card.handle, id: g.cards[card.def].id.clone() }
            }).collect();
        let mut pending = Vec::new();
        for t in &self.stack {
            pending.push(match t {
                Task::Effect(e) => {
                    let effect = &g.cards[e.def].effects[e.effect];
                    let seen = self.locate(e.source).is_some_and(|(seat, zone, i)| {
                        self.can_see(viewer, zone, seat) || (seat == viewer && zone == rs.roles.library && named.contains(&e.source)) || (effect.trigger == Trigger::OnTaken
                            && zone == rs.roles.hand && self.players[seat].zones[zone][i].face_up)
                    });
                    if seen {
                        named.insert(e.source);
                    }
                    PendingObs::Effect {
                        player: e.player,
                        source: seen.then_some(e.source),
                        detail: seen.then(|| {
                            let private_order = e.stage == 2 && matches!(effect.actions.get(e.action),
                                Some(Block::Move { order: true, private: true, .. }));
                            let chosen_seen = e.chosen.map(|h| self.locate(h).is_some_and(|(seat, zone, _)| {
                                self.can_see(viewer, zone, seat)
                                    || ((private_order || rs.select_before_resolving) && seat == viewer && zone == rs.roles.library && named.contains(&h))
                            }));
                            EffectDetail {
                                card: g.cards[e.def].id.clone(),
                                effect: e.effect,
                                stage: e.stage,
                                action: e.action,
                                sub: e.sub,
                                chosen: e.chosen.filter(|_| chosen_seen == Some(true)),
                                chosen_hidden: chosen_seen == Some(false),
                                number: e.number.filter(|_| chosen_seen != Some(false) || !effect.actions.get(e.action).is_some_and(|block| {
                                    block.active_selector(e.sub).is_some_and(|selector| deferred_pick(rs, block, selector))
                                })),
                                expiry_group: e.expiry_group,
                            }
                        }),
                    }
                }
                Task::Setup { step, pos } => PendingObs::Setup { step: *step, pos: *pos },
                Task::Replace { player, target, leaving, tried, payment, applying, order } => {
                    if !*applying || self.locate(*target).is_some_and(|(_, zone, _)| self.ctx().is_unit_zone(zone)) {
                        named.insert(*target);
                    }
                    let visible = |&(_, _, source): &crate::state::Replacement| self.locate(source).is_some_and(|(_, zone, _)| self.ctx().is_unit_zone(zone));
                    let order = order.as_ref().map(|order| crate::state::ReplacementProgress {
                        declined: order.declined.iter().copied().filter(visible).collect(),
                        selected: order.selected.filter(visible),
                    });
                    PendingObs::Replace { player: *player, target: *target, leaving: crate::save::LeavingSave::of(*leaving), tried: *tried, payment: *payment, applying: *applying, order }
                }
                Task::DestroyGroup { remaining, confirmed, protection } => {
                    let on_field = |handle| self.locate(handle).is_some_and(|(_, zone, _)| self.ctx().is_unit_zone(zone));
                    let present = |list: &[(usize, Handle)]| list.iter().copied().filter(|&(_, target)| on_field(target)).collect();
                    let mut protection = protection.clone();
                    protection.offered.retain(|&(_, (_, _, source))| on_field(source));
                    protection.affected.retain(|&target| on_field(target));
                    PendingObs::DestroyGroup { remaining: present(remaining), confirmed: present(confirmed), protection }
                }
                Task::Damage { player, left, discard_damage_cards, was_empty } => PendingObs::Damage { player: *player, left: *left, discard_damage_cards: *discard_damage_cards, was_empty: *was_empty },
                Task::DamageTriggers(batch) | Task::EntryTriggers(batch) => {
                    let seen = |handle| self.locate(handle).is_some_and(|(seat, zone, _)| self.can_see(viewer, zone, seat));
                    let visible: Vec<_> = batch.iter().filter(|effect| seen(effect.source) && effect.chosen.is_none_or(seen)).map(|effect| {
                        (effect.player, TriggerObs { source: Some(effect.source), detail: Some(TriggerDetail { card: g.cards[effect.def].id.clone(), effect: effect.effect, chosen: effect.chosen }) })
                    }).collect();
                    let private_check = g.ruleset.damage_zone.and_then(|zone| g.ruleset.zones[zone].damage).is_some_and(|rule| rule.check_in.is_some());
                    if matches!(t, Task::EntryTriggers(_)) {
                        PendingObs::EntryTriggers { visible }
                    } else if visible.is_empty() && !private_check {
                        continue;
                    } else {
                        PendingObs::DamageTriggers { visible }
                    }
                }
                Task::Enter { player, card, action, fire_play, rested, grouped } => {
                    let seen = self.locate(*card).is_some_and(|(seat, zone, i)| self.can_see(viewer, zone, seat) || self.players[seat].zones[zone][i].face_up);
                    if seen {
                        named.insert(*card);
                    }
                    let id = self.locate(*card).filter(|_| seen).map(|(seat, zone, i)| g.cards[self.players[seat].zones[zone][i].def].id.clone());
                    PendingObs::Enter { player: *player, card: seen.then_some(*card), id, action: *action, fire_play: *fire_play, rested: *rested, grouped: *grouped }
                }
                Task::Taken { player, source, def } => {
                    let seen = self.locate(*source).is_some_and(|(seat, zone, index)| self.can_see(viewer, zone, seat) || self.players[seat].zones[zone][index].face_up);
                    if seen {
                        named.insert(*source);
                    }
                    PendingObs::Taken { player: *player, source: seen.then_some(*source), card: seen.then(|| g.cards[*def].id.clone()) }
                }
                Task::FinishTaken { player, source } => {
                    let resolving = g.ruleset.damage_zone.and_then(|zone| g.ruleset.zones[zone].damage).and_then(|damage| damage.reveal_to);
                    if !self.locate(*source).is_some_and(|(owner, zone, _)| owner == *player && Some(zone) == resolving) {
                        continue;
                    }
                    PendingObs::FinishTaken { player: *player, source: *source }
                }
                Task::ClearReveals(cards) => {
                    let cards: Vec<_> = cards.iter().copied().filter(|&handle| self.locate(handle).is_some_and(|(owner, zone, index)| {
                        self.players[owner].zones[zone][index].face_up
                    })).collect();
                    named.extend(cards.iter().copied());
                    PendingObs::ClearReveals { cards }
                }
                Task::Order { player, chosen, rest } => {
                    let mut conv = |l: &Vec<EffectTask>| -> Vec<TriggerObs> {
                        l.iter()
                            .map(|e| {
                                let seen = self.locate(e.source).is_some_and(|(seat, zone, _)| self.can_see(viewer, zone, seat));
                                if seen {
                                    named.insert(e.source);
                                }
                                // a remembered card the viewer cannot see would have to be hidden too: the trigger then shows as unseen
                                let seen = seen && e.chosen.is_none_or(|h| self.locate(h).is_some_and(|(seat, zone, _)| self.can_see(viewer, zone, seat)));
                                TriggerObs { source: seen.then_some(e.source), detail: seen.then(|| TriggerDetail { card: g.cards[e.def].id.clone(), effect: e.effect, chosen: e.chosen }) }
                            })
                            .collect()
                    };
                    let (c, r) = (conv(chosen), conv(rest));
                    // Someone else's ordering of cards the viewer cannot see must not show how many
                    // triggers there are: one opaque entry stands for all of them.
                    if *player != viewer && c.iter().chain(r.iter()).any(|t| t.source.is_none()) {
                        PendingObs::Order { player: *player, chosen: Vec::new(), rest: vec![TriggerObs { source: None, detail: None }] }
                    } else {
                        PendingObs::Order { player: *player, chosen: c, rest: r }
                    }
                }
                Task::AttackCost { player, action, attacker, target, left } => {
                    named.insert(*attacker);
                    let target = match target {
                        TargetRef::Player(s) => TargetSave::Player { seat: *s },
                        TargetRef::Unit(h) => {
                            named.insert(*h);
                            TargetSave::Unit { card: *h }
                        }
                    };
                    PendingObs::AttackCost { player: *player, action: *action, attacker: *attacker, target, left: *left }
                }
                Task::AttackPayment { player, action, attacker, target, flags, legacy_discard, cursor } => {
                    let seen = |handle| self.locate(handle).is_some_and(|(seat, zone, _)| self.can_see(viewer, zone, seat));
                    let attacker = seen(*attacker).then_some(*attacker);
                    let target = match target {
                        TargetRef::Player(seat) => Some(TargetSave::Player { seat: *seat }),
                        TargetRef::Unit(card) if seen(*card) => Some(TargetSave::Unit { card: *card }),
                        TargetRef::Unit(_) => None,
                    };
                    let chosen = cursor.chosen.filter(|&handle| seen(handle));
                    let chosen_hidden = cursor.chosen.is_some() && chosen.is_none();
                    let cursor = CostCursor { chosen, ..*cursor };
                    PendingObs::AttackPayment { player: *player, action: *action, attacker, target, flags: flags.clone(), legacy_discard: *legacy_discard, cursor, chosen_hidden }
                }
                Task::Battle { player, source, target, action, bonus, redirects, step, held_blocker } => {
                    named.insert(*source);
                    let target = match target {
                        TargetRef::Player(s) => TargetSave::Player { seat: *s },
                        TargetRef::Unit(h) => {
                            named.insert(*h);
                            TargetSave::Unit { card: *h }
                        }
                    };
                    PendingObs::Battle { player: *player, source: *source, target, action: *action, bonus: *bonus, redirects: *redirects, step: *step, held_blocker: *held_blocker }
                }
                Task::Window { window, actor, responders, pos, passes, depth } => PendingObs::Window {
                    window: *window,
                    actor: *actor,
                    responders: responders.clone(),
                    pos: *pos,
                    passes: *passes,
                    depth: *depth,
                },
            });
        }
        let exposed = (0..self.players.len())
            .map(|seat| {
                (0..rs.zones.len())
                    .map(|zi| {
                        if self.can_see(viewer, zi, seat) {
                            Vec::new()
                        } else {
                            // `named` is a sorted set: the list is in handle order, never zone order.
                            named.iter().copied().filter(|h| self.players[seat].zones[zi].iter().any(|c| c.handle == *h)).collect()
                        }
                    })
                    .collect()
            })
            .collect();
        Observation {
            format: OBSERVATION_FORMAT,
            ruleset_id: rs.id.clone(),
            ruleset_version: rs.version.clone(),
            pack_id: g.manifest.pack_id.clone(),
            pack_version: g.manifest.pack_version.clone(),
            pack_hash: g.pack_hash.clone(),
            decks: self
                .deck_ids
                .iter()
                .enumerate()
                .map(|(seat, &d)| (!rs.secret_decks || seat == viewer).then(|| g.decks[d].id.clone()))
                .collect(),
            phase_started: self.phase_started,
            place_given_at_turn_start: self.place_given_at_turn_start.filter(|handle| {
                self.active == viewer && self.locate(*handle).is_some_and(|(owner, _, _)| owner == viewer)
            }),
            actions_this_turn: self.actions_this_turn,
            first_seat: self.first_seat,
            turns_taken: self.turns_taken.clone(),
            used,
            ending: self.ending,
            picked: self.picked.iter().copied().filter(|&h| {
                self.locate(h).is_some_and(|(owner, zone, _)| self.can_see(viewer, zone, owner) || (owner == viewer && named.contains(&h)))
            }).collect(),
            memories: self.memories.clone(),
            revealed_buffer: self.revealed_buffer.clone(),
            cost_reveals: self.cost_reveals.clone(),
            resource_picks: self.save_resource_picks(false),
            pending,
            exposed,
            known_order,
            known_top,
            view,
        }
    }
}

/// How many times `sample` tries before giving up (each try uses another stream of the seed).
const SAMPLE_TRIES: u64 = 16;

impl Observation {
    /// Build a full game state consistent with this observation: hidden cards are drawn at
    /// random from the cards that must be there, using `seed`. The same observation and seed
    /// always give the same state. Fails with an error (never panics) if the observation does
    /// not belong to the pack, contradicts itself, or hides something needed to rebuild the
    /// state (the effect that is resolving may come from a card the viewer cannot see).
    pub fn sample(&self, game: Arc<Game>, seed: u64) -> Result<State, SampleError> {
        if game.family.is_some() {
            return Err(SampleError::Unsupported("a game played by a rules family cannot be rebuilt from an observation".into()));
        }
        let mut last = None;
        for attempt in 0..SAMPLE_TRIES {
            let st = self.sample_once(game.clone(), seed, attempt)?;
            // Exactness check: the sampled state must look exactly like what was observed.
            if st.observe(self.view.viewer) == *self {
                return Ok(st);
            }
            last = Some(st);
        }
        let _ = last;
        Err(SampleError::Unsupported(
            "no state consistent with this observation was found (the hidden cards constrain the legal choices in a way sampling cannot meet)"
                .into(),
        ))
    }

    fn sample_once(&self, game: Arc<Game>, seed: u64, attempt: u64) -> Result<State, SampleError> {
        let rs = &game.ruleset;
        let bad = |m: String| SampleError::Inconsistent(m);
        if self.format != OBSERVATION_FORMAT {
            return Err(SampleError::Mismatch(format!("observation format {} is not supported", self.format)));
        }
        if self.ruleset_id != rs.id
            || self.ruleset_version != rs.version
            || self.pack_id != game.manifest.pack_id
            || self.pack_version != game.manifest.pack_version
            || self.pack_hash != game.pack_hash
        {
            return Err(SampleError::Mismatch("another ruleset or pack".into()));
        }
        let n = rs.players;
        let v = &self.view;
        if self.decks.len() != n || v.players.len() != n || self.exposed.len() != n || v.viewer >= n || self.turns_taken.len() != n || self.first_seat >= n {
            return Err(bad(format!("this ruleset has {n} players")));
        }
        // Deck lists: public ones are named; with secret lists only the viewer's own is, and the others'
        // are rebuilt below from the format rules.
        let mut deck_ids: Vec<Option<usize>> = Vec::new();
        for (seat, d) in self.decks.iter().enumerate() {
            let secret = rs.secret_decks && seat != v.viewer;
            match d {
                Some(name) if !secret => deck_ids.push(Some(game.deck_index(name).ok_or_else(|| bad(format!("unknown deck `{name}`")))?)),
                None if secret => deck_ids.push(None),
                Some(_) => return Err(bad("a secret deck list is named".into())),
                None => return Err(bad("a public deck list is missing".into())),
            }
        }
        fn count_card(c: &CardView) -> usize {
            1 + c.attached.iter().map(count_card).sum::<usize>()
        }
        // How many cards a seat has in all, as the view counts them (a secret deck's size).
        let seat_total = |seat: usize| -> usize {
            v.players[seat]
                .zones
                .iter()
                .map(|z| z.count + z.cards.iter().flatten().map(|c| count_card(c) - 1).sum::<usize>())
                .sum()
        };
        let total: usize = (0..n).map(|s| deck_ids[s].map_or_else(|| seat_total(s), |d| game.decks[d].cards.len())).sum();
        let phase = rs.phases.iter().position(|p| p.name == v.phase).ok_or_else(|| bad(format!("unknown phase `{}`", v.phase)))?;

        // Cards whose identity the observation gives although their zone is hidden (a "look at the top" question).
        let mut known_def: BTreeMap<Handle, usize> = BTreeMap::new();
        if let Some(p) = &v.prompt {
            for o in &p.options {
                if let OptionView::Card { card, id: Some(id), .. } = o {
                    let def = *game.card_index.get(id).ok_or_else(|| bad(format!("unknown card `{id}`")))?;
                    known_def.insert(*card, def);
                }
            }
        }
        // What the viewer has learned about the bottom of their own hidden zones.
        let mut known_by_zone: BTreeMap<usize, Vec<(Handle, usize)>> = BTreeMap::new();
        for known in &self.known_order {
            let zi = rs.zones.iter().position(|z| z.name == known.zone).ok_or_else(|| bad(format!("unknown zone `{}`", known.zone)))?;
            if !rs.zones[zi].ordered || zi != rs.roles.library {
                return Err(bad(format!("a known order is only supported for the library, not `{}`", known.zone)));
            }
            let mut list = Vec::new();
            for kc in &known.cards {
                let def = *game.card_index.get(&kc.id).ok_or_else(|| bad(format!("unknown card `{}`", kc.id)))?;
                if known_def.insert(kc.handle, def).is_some_and(|d| d != def) {
                    return Err(bad("a card is known as two different cards".into()));
                }
                list.push((kc.handle, def));
            }
            if known_by_zone.insert(zi, list).is_some() {
                return Err(bad("a zone's known order is listed twice".into()));
            }
        }
        let known_top: Vec<(Handle, usize)> = self.known_top.iter().map(|card| {
            let def = *game.card_index.get(&card.id).ok_or_else(|| bad(format!("unknown card `{}`", card.id)))?;
            if known_def.insert(card.handle, def).is_some_and(|d| d != def) {
                return Err(bad("a card is known as two different cards".into()));
            }
            Ok((card.handle, def))
        }).collect::<Result<_, _>>()?;
        // A question that lists only the cards matching a filter (a search, a filtered "look at the top"):
        // the unnamed cards of that zone must not match, or the sample would offer more options than were
        // observed. `(zone, filter, how many top cards were looked at)`; no limit means the whole zone.
        let mut constraints: Vec<(usize, Filter, Option<usize>)> = Vec::new();
        if let (Some(p), Some(PendingObs::Effect { detail: Some(d), .. })) = (&v.prompt, self.pending.last()) {
            if let Some(&ci) = game.card_index.get(&d.card) {
                match game.cards[ci].effects.get(d.effect).and_then(|e| e.actions.get(d.action)) {
                    Some(Block::Search { filter, .. }) if p.purpose == "search" => constraints.push((filter.zone, filter.clone(), None)),
                    Some(b @ Block::LookTop { play, filter: Some(f), .. }) if p.purpose == "take-top" => {
                        // the cards still looked at: the top ones, fewer by those already taken
                        let k = match crate::state::look_phase(d.sub) {
                            crate::state::LookPhase::Take(k) => k as usize,
                            _ => 0,
                        };
                        let lib_name = &rs.zones[rs.roles.library].name;
                        let len = v.players.get(v.viewer).and_then(|pv| pv.zones.iter().find(|z| &z.name == lib_name)).map_or(0, |z| z.count);
                        constraints.push((rs.roles.library, f.clone(), Some((crate::state::look_count(b, d.number) as usize).min(if *play { len } else { len + k }).saturating_sub(k))))
                    }
                    Some(b) if p.purpose == "pick" => {
                        // a filter for face-up cards can never match the unnamed (face-down) cards: nothing to constrain
                        // (with different names, kinds or a total cap, the cards that no longer qualify may still match the filter)
                        if let Some(sel) = b.selector().filter(|sel| sel.filter.face_up != Some(true) && sel.pick.as_ref().is_none_or(|pk| !pk.distinct && !pk.distinct_kinds && pk.total.is_none())) {
                            for z in sel.filter.zones() {
                                constraints.push((z, sel.filter.clone(), None));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        // A filter that compares a stat with a count read from the position cannot be tested on a card nobody has seen.
        if constraints.iter().any(|(_, f, _)| !f.stat_vs.is_empty()) {
            return Err(SampleError::Unsupported("a question whose filter compares a stat with a count".into()));
        }
        let def_matches = |def: usize, f: &Filter| -> bool { f.matches_def(&game, def) };
        // Every handle the observation uses, so fresh handles for hidden cards avoid them.
        let mut used: BTreeSet<u32> = BTreeSet::new();
        let mut note = |h: Handle| used.insert(h.0);
        fn note_all(c: &CardView, note: &mut dyn FnMut(Handle) -> bool) {
            note(c.handle);
            for a in &c.attached {
                note_all(a, note);
            }
        }
        for pv in &v.players {
            for z in &pv.zones {
                for c in z.cards.iter().flatten() {
                    note_all(c, &mut note);
                }
                for f in &z.face_up {
                    note_all(&f.card, &mut note);
                }
            }
        }
        for seat in &self.exposed {
            for zone in seat {
                for h in zone {
                    note(*h);
                }
            }
        }
        if used.iter().any(|&h| h as usize >= total) {
            return Err(bad("a handle is out of range".into()));
        }
        let mut fresh: Vec<u32> = (0..total as u32).filter(|h| !used.contains(h)).collect();
        Rng::new(seed ^ 0x51ed_270b_1a2c_3d4e ^ attempt.wrapping_mul(0x9e37_79b9_7f4a_7c15)).shuffle(&mut fresh);
        let mut fresh = fresh.into_iter();

        let mut players: Vec<PlayerSave> = Vec::new();
        let mut rebuilt_decks: Vec<Option<Vec<usize>>> = vec![None; n];
        for (seat, pv) in v.players.iter().enumerate() {
            if pv.zones.len() != rs.zones.len() || self.exposed[seat].len() != rs.zones.len() || pv.counters.len() != rs.counters.len() {
                return Err(bad(format!("seat {seat}: zones or counters do not match the ruleset")));
            }
            // Cards of this seat that must be in hidden zones: the deck minus what is seen. With a secret
            // deck list the "deck" is the whole card pool at the format's copy limit.
            let mut pool: BTreeMap<usize, usize> = BTreeMap::new();
            match deck_ids[seat] {
                Some(di) => {
                    for &ci in &game.decks[di].cards {
                        *pool.entry(ci).or_insert(0) += 1;
                    }
                }
                None => {
                    for (ci, c) in game.cards.iter().enumerate() {
                        if c.needs.is_empty() {
                            pool.insert(ci, rs.deck_rules.copies_of(c.kind) as usize);
                        }
                    }
                }
            }
            // With a secret deck list the pool is the format's copy limit per card; a card whose text lifts the copy limit
            // (rule 5-1-2-4) may be seen more often than that.
            let secret_pool = deck_ids[seat].is_none();
            let take = |pool: &mut BTreeMap<usize, usize>, def: usize| -> Result<(), SampleError> {
                match pool.get_mut(&def) {
                    Some(c) if *c > 0 => {
                        *c -= 1;
                        Ok(())
                    }
                    _ if secret_pool && game.cards[def].any_copies => Ok(()),
                    _ => Err(SampleError::Inconsistent(format!("more copies of `{}` are known than the deck holds", game.cards[def].id))),
                }
            };
            fn take_all(
                game: &Game,
                c: &CardView,
                pool: &mut BTreeMap<usize, usize>,
                take: &dyn Fn(&mut BTreeMap<usize, usize>, usize) -> Result<(), SampleError>,
            ) -> Result<(), SampleError> {
                let def = *game.card_index.get(&c.id).ok_or_else(|| SampleError::Inconsistent(format!("unknown card `{}`", c.id)))?;
                take(pool, def)?;
                for a in &c.attached {
                    take_all(game, a, pool, take)?;
                }
                Ok(())
            }
            for z in &pv.zones {
                for c in z.cards.iter().flatten() {
                    take_all(&game, c, &mut pool, &take)?;
                }
                for f in &z.face_up {
                    take_all(&game, &f.card, &mut pool, &take)?;
                }
            }
            // Identities known through questions belong to this seat's hidden zones.
            let mut placed_known: BTreeSet<Handle> = BTreeSet::new();
            for (zi, zv) in pv.zones.iter().enumerate() {
                if zv.cards.is_none() {
                    for h in &self.exposed[seat][zi] {
                        // A face-up card is already counted with the visible cards.
                        if zv.face_up.iter().any(|f| f.card.handle == *h) {
                            continue;
                        }
                        if let Some(def) = known_def.get(h) {
                            take(&mut pool, *def)?;
                            placed_known.insert(*h);
                        }
                    }
                }
            }
            // A known order belongs to the viewer's own zone and every card in it must be named there.
            if let Some(list) = known_by_zone.values().next() {
                let zi = *known_by_zone.keys().next().unwrap_or(&0);
                if seat == v.viewer && pv.zones[zi].cards.is_none() && !list.iter().all(|(h, _)| self.exposed[seat][zi].contains(h)) {
                    return Err(bad("a known-order card is not among the named cards of its zone".into()));
                }
            }
            let hidden_total: usize = pv
                .zones
                .iter()
                .filter(|z| z.cards.is_none())
                .map(|z| z.count.saturating_sub(z.face_up.len()))
                .sum::<usize>()
                .checked_sub(placed_known.len())
                .ok_or_else(|| bad("more cards are named than a zone holds".into()))?;
            let mut remaining: Vec<usize> = match deck_ids[seat] {
                Some(_) => pool.iter().flat_map(|(d, c)| std::iter::repeat_n(*d, *c)).collect(),
                None => {
                    // The format's card pool: cards of kinds that are dealt to a library, within each kind's
                    // limit and each card's copy limit, minus what is already seen.
                    let mut seen_per_kind: BTreeMap<usize, usize> = BTreeMap::new();
                    for (&def, &left) in &pool {
                        let seen = (rs.deck_rules.copies_of(game.cards[def].kind) as usize).saturating_sub(left);
                        *seen_per_kind.entry(game.cards[def].kind).or_insert(0) += seen;
                    }
                    let mut eligible: Vec<usize> = Vec::new();
                    for (&def, &left) in &pool {
                        let kind = game.cards[def].kind;
                        if rs.kinds[kind].start_zone.is_some() {
                            continue;
                        }
                        let room = match rs.deck_rules.kind_limits.iter().find(|l| l.kind == kind) {
                            Some(l) => (l.max as usize).saturating_sub(*seen_per_kind.get(&kind).unwrap_or(&0)),
                            None => usize::MAX,
                        };
                        eligible.extend(std::iter::repeat_n(def, left.min(room)));
                    }
                    Rng::new(seed ^ 0x3c6e_f372_fe94_f82b ^ (seat as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ attempt).shuffle(&mut eligible);
                    if eligible.len() < hidden_total {
                        return Err(bad(format!("seat {seat}: the format's card pool is too small for {hidden_total} unseen cards")));
                    }
                    eligible.truncate(hidden_total);
                    eligible
                }
            };
            if remaining.len() != hidden_total {
                return Err(bad(format!(
                    "seat {seat}: {} hidden cards but the deck leaves {} unseen",
                    hidden_total,
                    remaining.len()
                )));
            }
            Rng::new(seed ^ ((seat as u64 + 1).wrapping_mul(0xa076_1d64_78bd_642f)) ^ attempt.wrapping_mul(0x2545_f491_4f6c_dd1d)).shuffle(&mut remaining);

            let scoped_reveals: BTreeSet<_> = self.pending.iter().filter_map(|task| match task {
                PendingObs::ClearReveals { cards } => Some(cards),
                _ => None,
            }).flatten().copied().collect();
            let mut zones: Vec<Vec<CardSave>> = Vec::new();
            for (zi, zv) in pv.zones.iter().enumerate() {
                let mut cards: Vec<CardSave> = Vec::new();
                match &zv.cards {
                    Some(list) => {
                        if list.len() != zv.count {
                            return Err(bad("a zone's count and card list disagree".into()));
                        }
                        for c in list {
                            let mut card = visible_card(c);
                            // a card of the viewer's own visible zone stays face up while its reveal lasts (a scoped reveal or an open cost),
                            // and a card already lying face up (e.g. face-up Life) keeps that mark
                            card.face_up |= scoped_reveals.contains(&c.handle) || self.cost_reveals.contains(&c.handle);
                            cards.push(card);
                        }
                    }
                    None => {
                        if zv.face_up.len() > zv.count {
                            return Err(bad("more face-up cards than a zone holds".into()));
                        }
                        let count = zv.count - zv.face_up.len();
                        // The list is in handle order. Cards the viewer's open question lists (a "look at
                        // the top" question) go first, in that question's order, which is what the viewer
                        // knows; the rest follow in handle order.
                        let mut exposed = self.exposed[seat][zi].clone();
                        exposed.retain(|h| !zv.face_up.iter().any(|f| f.card.handle == *h));
                        if let Some(p) = &v.prompt {
                            let asked: Vec<Handle> = p.options.iter().filter_map(|o| if let OptionView::Card { card, .. } = o { Some(*card) } else { None }).collect();
                            exposed.sort_by_key(|h| asked.iter().position(|a| a == h).unwrap_or(usize::MAX));
                        }
                        // Known-order cards that lie face up are placed with the face-up cards.
                        let known_here: Vec<(Handle, usize)> = if seat == v.viewer {
                            known_by_zone.get(&zi).cloned().unwrap_or_default().into_iter().filter(|(h, _)| !zv.face_up.iter().any(|f| f.card.handle == *h)).collect()
                        } else {
                            Vec::new()
                        };
                        let prefix: Vec<_> = if seat == v.viewer && zi == rs.roles.library {
                            known_top.iter().copied().filter(|(h, _)| !zv.face_up.iter().any(|f| f.card.handle == *h)).collect()
                        } else {
                            Vec::new()
                        };
                        let known_set: BTreeSet<Handle> = known_here.iter().chain(&prefix).map(|(h, _)| *h).collect();
                        exposed.retain(|h| !known_set.contains(h));
                        let exposed = &exposed;
                        if exposed.len() + known_here.len() + prefix.len() > count {
                            return Err(bad("more cards are named in a zone than it holds".into()));
                        }
                        let mut ex = BTreeSet::new();
                        for h in exposed {
                            if !ex.insert(*h) {
                                return Err(bad("a handle is named twice".into()));
                            }
                        }
                        let restable = rs.zones[zi].restable;
                        let make = |handle: Handle, def: usize, rested: bool| CardSave {
                            handle,
                            card: game.cards[def].id.clone(),
                            rested,
                            mods: Vec::new(),
                            attached: Vec::new(),
                            entered: 0,
                            face_up: false,
                            grants: Vec::new(),
                            bases: Vec::new(),
                        };
                        // Cards in a hidden zone that the viewer's own legal choices do not name
                        // cannot be ready to act (they would be named), so they are tired.
                        let unexposed_rested = restable && seat == v.viewer;
                        for (h, def) in &prefix {
                            cards.push(make(*h, *def, false));
                        }
                        for h in exposed {
                            let def = match known_def.get(h) {
                                Some(d) => *d,
                                None => {
                                    if remaining.is_empty() {
                                        return Err(bad("ran out of unseen cards".into()));
                                    }
                                    remaining.remove(0)
                                }
                            };
                            cards.push(make(*h, def, false));
                        }
                        let limits: Vec<&(usize, Filter, Option<usize>)> = constraints.iter().filter(|(cz, _, _)| seat == v.viewer && *cz == zi).collect();
                        for u in 0..(count - exposed.len() - known_here.len() - prefix.len()) {
                            // Under a filtered question the unnamed cards (in the looked-at part) must not match.
                            let must_miss: Vec<&Filter> = limits.iter().filter(|(_, _, top)| top.is_none_or(|t| prefix.len() + exposed.len() + u < t)).map(|(_, f, _)| f).collect();
                            let at = if must_miss.is_empty() { (!remaining.is_empty()).then_some(0) } else { remaining.iter().position(|&d| must_miss.iter().all(|f| !def_matches(d, f))) };
                            let def = remaining.remove(at.ok_or_else(|| bad("ran out of unseen cards that fit the question".into()))?);
                            let handle = Handle(fresh.next().ok_or_else(|| bad("ran out of handles".into()))?);
                            cards.push(make(handle, def, unexposed_rested));
                        }
                        // The cards the viewer knows sit at the bottom, in the order they know.
                        for (h, def) in &known_here {
                            cards.push(make(*h, *def, false));
                        }
                        // Face-up cards lie where they were seen.
                        let mut ups: Vec<&crate::view::FaceUpCard> = zv.face_up.iter().collect();
                        ups.sort_by_key(|f| f.pos);
                        for f in ups {
                            let mut c = visible_card(&f.card);
                            c.face_up = true;
                            cards.insert(f.pos.min(cards.len()), c);
                        }
                    }
                }
                zones.push(cards);
            }
            if deck_ids[seat].is_none() {
                // The deck this seat must have played to hold exactly these cards.
                fn defs_of(game: &Game, c: &CardSave, out: &mut Vec<usize>) {
                    out.push(game.card_index[&c.card]);
                    for a in &c.attached {
                        defs_of(game, a, out);
                    }
                }
                let mut list = Vec::new();
                for c in zones.iter().flatten() {
                    defs_of(&game, c, &mut list);
                }
                rebuilt_decks[seat] = Some(list);
            }
            let known_bottom = if seat == v.viewer { known_by_zone.get(&rs.roles.library).map(|l| l.iter().map(|(h, _)| *h).collect()).unwrap_or_default() } else { Vec::new() };
            let mut delayed = Vec::new();
            for d in &pv.delayed {
                match d.source {
                    Some(source) if !d.hidden => delayed.push(crate::save::DelayedSave { card: d.card.clone(), effect: d.effect, action: d.action, source, chosen: d.chosen, turn: d.turn }),
                    _ => return Err(SampleError::Unsupported("an effect kept for the end of the turn names a card the viewer cannot see".into())),
                }
            }
            let known_top = if seat == v.viewer { known_top.iter().map(|(h, _)| *h).collect() } else { Vec::new() };
            players.push(PlayerSave { zones, counters: pv.counters.iter().map(|c| c.value).collect(), known_bottom, known_top, rules: pv.rules.clone(), delayed, deck_out_pending: pv.deck_out_pending, turn_log: pv.turn_log.clone(), extra_turns: pv.extra_turns });
            // counters are listed in ruleset order; check their names
            for (ci, c) in pv.counters.iter().enumerate() {
                if c.name != rs.counters[ci].name {
                    return Err(bad(format!("counter {ci} should be `{}`", rs.counters[ci].name)));
                }
            }
        }
        // Secret deck lists: the sample gets a deck of its own for each (the pack's deck list is unchanged).
        let mut deck_names: Vec<String> = Vec::new();
        let game = if rebuilt_decks.iter().any(|d| d.is_some()) {
            let mut g2 = (*game).clone();
            for seat in 0..n {
                match &rebuilt_decks[seat] {
                    Some(list) => {
                        let id = format!("sampled-seat-{seat}");
                        g2.decks.push(Deck { id: id.clone(), name: "a deck that fits what was seen".into(), cards: list.clone(), format: None });
                        deck_names.push(id);
                    }
                    None => deck_names.push(self.decks[seat].clone().unwrap_or_default()),
                }
            }
            Arc::new(g2)
        } else {
            deck_names = self.decks.iter().map(|d| d.clone().unwrap_or_default()).collect();
            game
        };
        let rs = &game.ruleset;

        let mut stack = Vec::new();
        for t in &self.pending {
            stack.push(match t {
                PendingObs::Effect { player, source, detail } => {
                    let Some(d) = detail else {
                        return Err(SampleError::Unsupported(
                            "an effect is resolving for a card the viewer cannot see, so it cannot be rebuilt".into(),
                        ));
                    };
                    let Some(source) = source else {
                        return Err(SampleError::Unsupported("an effect is resolving for a card the viewer cannot see".into()));
                    };
                    if d.chosen_hidden {
                        crate::cov::hit("sample-chosen-hidden");
                        return Err(SampleError::Unsupported("an effect remembers a card the viewer cannot see".into()));
                    }
                    // Another player paying a cost with cards of a zone the viewer cannot see (a hand): the cost was payable, so
                    // those cards exist, and a sample would have to put enough matching cards there. Not modelled.
                    if d.stage == 3 && *player != self.view.viewer {
                        let part = game.card_index.get(&d.card).and_then(|&ci| game.cards[ci].effects.get(d.effect)).and_then(|e| e.cost.as_ref()).and_then(|c| c.question_parts().get(d.action).map(|p| p.active(d.sub).0).cloned());
                        if part.as_ref().is_some_and(|cost| cost_uses_hidden_cards(&game, cost)) {
                            crate::cov::hit("sample-hidden-cost");
                            return Err(SampleError::Unsupported("another player is paying a cost with cards the viewer cannot see".into()));
                        }
                    }
                    TaskSave::Effect { player: *player, source: *source, card: d.card.clone(), effect: d.effect, stage: d.stage, action: d.action, sub: d.sub, chosen: d.chosen, number: d.number, expiry_group: d.expiry_group }
                }
                PendingObs::AttackPayment { player, action, attacker: Some(attacker), target: Some(target), flags, legacy_discard, cursor, chosen_hidden: false } => {
                    if *player != self.view.viewer {
                        let cost = attack_payment_cost(&game, flags, *legacy_discard)
                            .ok_or_else(|| SampleError::Unsupported("unknown attack payment".into()))?;
                        let parts = cost.question_parts();
                        if parts.get(cursor.part).is_some_and(|part| cost_uses_hidden_cards(&game, part.active(cursor.sub).0)) {
                            return Err(SampleError::Unsupported("another player is paying an attack cost with cards the viewer cannot see".into()));
                        }
                    }
                    TaskSave::AttackPayment { player: *player, action: *action, attacker: *attacker, target: target.clone(), flags: flags.clone(), legacy_discard: *legacy_discard, cursor: *cursor }
                }
                PendingObs::AttackPayment { .. } => return Err(SampleError::Unsupported("an attack payment refers to a hidden card".into())),
                PendingObs::AttackCost { player, action, attacker, target, left } => TaskSave::AttackCost { player: *player, action: *action, attacker: *attacker, target: target.clone(), left: *left },
                PendingObs::Battle { player, source, target, action, bonus, redirects, step, held_blocker } => {
                    TaskSave::Battle { player: *player, source: *source, target: target.clone(), action: *action, bonus: *bonus, redirects: *redirects, step: *step, held_blocker: *held_blocker }
                }
                PendingObs::Setup { step, pos } => TaskSave::Setup { step: *step, pos: *pos },
                PendingObs::Replace { player, target, leaving, tried, payment, applying, order } => TaskSave::Replace { player: *player, target: *target, leaving: *leaving, tried: *tried, payment: *payment, applying: *applying, order: order.clone() },
                PendingObs::DestroyGroup { remaining, confirmed, protection } => TaskSave::DestroyGroup { remaining: remaining.clone(), confirmed: confirmed.clone(), protection: protection.clone() },
                PendingObs::DamageTriggers { visible } | PendingObs::EntryTriggers { visible } => {
                    let effects = visible.iter().map(|(player, trigger)| match (trigger.source, &trigger.detail) {
                        (Some(source), Some(detail)) => Ok((*player, TriggerSave { source, card: detail.card.clone(), effect: detail.effect, chosen: detail.chosen })),
                        _ => Err(bad("a visible batched trigger lacks its source or effect".into())),
                    }).collect::<Result<_, _>>()?;
                    if matches!(t, PendingObs::EntryTriggers { .. }) { TaskSave::EntryTriggers { effects } } else { TaskSave::DamageTriggers { effects } }
                }
                PendingObs::Damage { player, left, discard_damage_cards, was_empty } => TaskSave::Damage { player: *player, left: *left, discard_damage_cards: *discard_damage_cards, was_empty: *was_empty },
                PendingObs::Order { player, chosen, rest } => {
                    let conv = |l: &Vec<TriggerObs>| -> Result<Vec<TriggerSave>, SampleError> {
                        l.iter()
                            .map(|t| match (&t.detail, t.source) {
                                (Some(d), Some(source)) => Ok(TriggerSave { source, card: d.card.clone(), effect: d.effect, chosen: d.chosen }),
                                _ => Err(SampleError::Unsupported(
                                    "triggers are being ordered for a card the viewer cannot see, so they cannot be rebuilt".into(),
                                )),
                            })
                            .collect()
                    };
                    TaskSave::Order { player: *player, chosen: conv(chosen)?, rest: conv(rest)? }
                }
                PendingObs::FinishTaken { player, source } => TaskSave::FinishTaken { player: *player, source: *source },
                PendingObs::ClearReveals { cards } => TaskSave::ClearReveals { cards: cards.clone() },
                PendingObs::Taken { player, source, card } => match (source, card) {
                    (Some(source), Some(card)) => TaskSave::Taken { player: *player, source: *source, card: card.clone() },
                    _ => {
                        return Err(SampleError::Unsupported(
                            "a player is deciding about a card taken from their damage zone that the viewer cannot see, so it cannot be rebuilt".into(),
                        ));
                    }
                },
                PendingObs::Enter { player, card, action, fire_play, rested, grouped, .. } => match card {
                    Some(card) => TaskSave::Enter { player: *player, card: *card, action: *action, fire_play: *fire_play, rested: *rested, grouped: *grouped },
                    None => {
                        return Err(SampleError::Unsupported(
                            "a card is entering play for a player who must replace a unit, and the viewer cannot see that card, so it cannot be rebuilt".into(),
                        ));
                    }
                },
                PendingObs::Window { window, actor, responders, pos, passes, depth } => {
                    TaskSave::Window { window: *window, actor: *actor, responders: responders.clone(), pos: *pos, passes: *passes, depth: *depth }
                }
            });
        }
        let save = StateSave {
            format: SAVE_FORMAT,
            ruleset_id: rs.id.clone(),
            ruleset_version: rs.version.clone(),
            pack_id: game.manifest.pack_id.clone(),
            pack_version: game.manifest.pack_version.clone(),
            pack_hash: game.pack_hash.clone(),
            seed,
            deck_formats: game.deck_formats(&deck_names),
            decks: deck_names,
            rng: Rng::new(seed ^ 0x7e57_ab1e ^ attempt).state_words(),
            turn: v.turn,
            active: v.active,
            phase,
            phase_started: self.phase_started,
            place_given_at_turn_start: self.place_given_at_turn_start,
            actions_this_turn: self.actions_this_turn,
            alive: v.players.iter().map(|p| p.alive).collect(),
            first_seat: self.first_seat,
            turns_taken: self.turns_taken.clone(),
            used: self.used.clone(),
            ending: self.ending,
            picked: self.picked.clone(),
            memories: self.memories.clone(),
            revealed_buffer: self.revealed_buffer.clone(),
            cost_reveals: self.cost_reveals.clone(),
            resource_picks: {
                let mut picks = self.resource_picks.clone();
                if let Some(first) = picks.first_mut() {
                    first.payment = self.view.prompt.as_ref().and_then(|p| p.resource_pick.as_ref())
                        .is_some_and(|p| !p.payment_cards.is_empty() && p.payment_cards == first.candidates);
                }
                picks
            },
            players,
            stack,
            prompt: None,
            result: v.result.clone(),
            history: Vec::new(),
            hash: String::new(),
        };
        let mut st = State::restore(game, save, true).map_err(|e| bad(e.to_string()))?;
        // Rebuild the open question (for any seat) from the queue.
        if st.result.is_none() && (!st.stack.is_empty() || st.ending || !st.resource_picks.is_empty()) {
            st.reopen_question();
            if st.prompt.is_none() {
                return Err(bad("the pending effects do not lead to a question".into()));
            }
        }
        Ok(st)
    }
}

fn visible_card(c: &CardView) -> CardSave {
    CardSave {
        handle: c.handle,
        card: c.id.clone(),
        rested: c.rested,
        mods: c.mods.iter().map(|m| ModSave { stat: m.stat.clone(), amount: m.amount, until_battle: m.until_battle, until_turn: m.until_turn, until_end_phase: m.until_end_phase, origin: m.origin }).collect(),
        attached: c.attached.iter().map(visible_card).collect(),
        entered: c.entered,
        face_up: c.face_up,
        grants: c.grants.iter().map(|g| GrantSave { flag: g.flag.clone(), until_battle: g.until_battle, until_turn: g.until_turn, until_end_phase: g.until_end_phase, origin: g.origin }).collect(),
        bases: c.bases.iter().map(|b| crate::save::BaseSave { stat: b.stat.clone(), value: b.amount, until_turn: if b.until_battle { crate::state::BASE_UNTIL_BATTLE } else { b.until_turn.unwrap_or(0) }, until_end_phase: b.until_end_phase, fixed: b.fixed, origin: b.origin }).collect(),
    }
}

fn is_zero_u8(x: &u8) -> bool {
    *x == 0
}

fn is_zero_u32(x: &u32) -> bool {
    *x == 0
}
