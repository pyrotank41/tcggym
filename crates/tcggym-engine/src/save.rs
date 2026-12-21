//! Saving and loading a full game state (milestone 2).
//!
//! A save holds everything needed to continue a game: cards in every zone with their
//! handles, counters, the random generator, whose turn it is, the effect queue, any open
//! question and the recorded choices. It is plain JSON, versioned (`format`), and is read
//! with the same rules as pack files: unknown and repeated fields are errors, sizes are
//! capped, and nothing in it is trusted. A loaded state is checked against the pack (every
//! card and handle exists, each player still has exactly the cards of their deck, the queue and
//! question are consistent) and against its own fingerprint, so a damaged or hand-edited file
//! is refused instead of crashing the engine later.
//!
//! A save contains hidden information (every hand, the deck order, the random generator).
//! It is for the game host, never for a player.

use crate::error::SaveError;
use crate::catalog::*;
use crate::pack::{MAX_ABS_VALUE, parse_file};
use crate::rng::Rng;
use crate::state::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A result-only review, separate from live observations and resumable saves.
/// Pile order is preserved. The original list is sorted independently.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinalZones {
    pub hand: Vec<String>,
    pub life: Vec<String>,
    pub deck: Vec<String>,
    pub deck_list: Vec<String>,
}

impl FinalZones {
    /// Call only once the match is irrevocably finished, including concessions.
    pub fn from_finished(state: &State) -> Vec<Self> {
        let game = state.game();
        let rules = &game.ruleset;
        state.save().players.iter().enumerate().map(|(seat, player)| {
            let ids = |zone: usize| player.zones[zone].iter().map(|card| card.card.clone()).collect();
            let recipe = &game.decks[state.deck_ids[seat]];
            let mut deck_list: Vec<_> = recipe.cards.iter().map(|&i| game.cards[i].id.clone()).collect();
            deck_list.sort_unstable();
            Self {
                hand: ids(rules.roles.hand),
                life: rules.damage_zone.map(ids).unwrap_or_default(),
                deck: ids(rules.roles.library),
                deck_list,
            }
        }).collect()
    }
}

pub const SAVE_FORMAT: u32 = 4;
/// Largest save text accepted (16 MiB).
pub const MAX_SAVE_BYTES: usize = 16 * 1024 * 1024;
/// Most recorded choices a save may carry.
const MAX_HISTORY: usize = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModSave {
    pub stat: String,
    pub amount: i64,
    /// The bonus ends with the battle in progress (otherwise with the turn). Left out when false, so
    /// saves without such bonuses are unchanged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_battle: bool,
    /// A lasting bonus: the turn number at whose `expire-bonuses` step it ends. Left out for bonuses of the turn or battle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_turn: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_end_phase: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ExpiryOrigin>,
}

/// A keyword flag granted to a card for a while.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantSave {
    pub flag: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_battle: bool,
    /// A lasting grant: the turn number at whose `expire-bonuses` step it ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_turn: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_end_phase: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ExpiryOrigin>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardSave {
    pub handle: Handle,
    pub card: String,
    pub rested: bool,
    pub mods: Vec<ModSave>,
    /// Cards attached to this one (only on units, only with an attach action).
    #[serde(default)]
    pub attached: Vec<CardSave>,
    /// The turn in which the card arrived on the board (0: never).
    #[serde(default)]
    pub entered: u32,
    /// The card lies face up in a hidden zone.
    #[serde(default)]
    pub face_up: bool,
    /// Keyword flags granted for a while.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<GrantSave>,
    /// Base values set by effects (`set-base`), each with the turn at whose `expire-bonuses` step it ends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<BaseSave>,
}

/// A base value set by an effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaseSave {
    pub stat: String,
    pub value: i64,
    pub until_turn: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_end_phase: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ExpiryOrigin>,
}

/// An `activate` ability used this turn: once per card instance, or once per card name (`card` is the id
/// of the first card with that name).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "kebab-case", deny_unknown_fields)]
pub enum UsedSave {
    Card { handle: Handle, effect: usize },
    Name { card: String, effect: usize },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerSave {
    /// One list per zone, in the ruleset's zone order; position 0 is the top of an ordered zone.
    pub zones: Vec<Vec<CardSave>>,
    /// In the ruleset's counter order.
    pub counters: Vec<i64>,
    /// What the player knows about the bottom of their library: handles from top to bottom,
    /// a suffix of the library.
    #[serde(default)]
    pub known_bottom: Vec<Handle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_top: Vec<Handle>,
    /// Rules the player is bound by for a while (`player-rule` blocks that resolved); left out when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<RuleSave>,
    /// Effects of the player kept for the end of the turn ("at the end of this turn, ..."); left out when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delayed: Vec<DelayedSave>,
    /// The library ran out this turn and the leader's rule makes the player lose at the end of the turn; left out when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deck_out_pending: bool,
    /// What happened to the player this turn that a condition reads (public: it happened in the open); left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turn_log: Vec<MarkSave>,
    /// Turns the player takes right after this one; left out when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub extra_turns: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// One thing that happened this turn (`PlayerSave::turn_log`): `kind` `activated` (an Event `card` activated), `ko` (the card `card`
/// K.O.'d) or `battled` (the unit `unit` fought the card `card` of the player `other`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkSave {
    pub kind: String,
    pub card: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<Handle>,
    pub other: usize,
}

impl MarkSave {
    pub(crate) fn of(game: &Game, m: &crate::state::TurnMark) -> MarkSave {
        let kind = match m.kind {
            MarkKind::Activated => "activated",
            MarkKind::Revealed => "revealed",
            MarkKind::Destroyed => "destroyed",
            MarkKind::Battled => "battled",
            MarkKind::HandTrashed => "hand-trashed",
        };
        MarkSave { kind: kind.to_string(), card: game.cards[m.def].id.clone(), unit: m.unit, other: m.other }
    }
    /// Check a saved mark against the pack and the position.
    pub(crate) fn load(&self, game: &Game, players: usize) -> Option<crate::state::TurnMark> {
        let kind = match self.kind.as_str() {
            "activated" => MarkKind::Activated,
            "revealed" => MarkKind::Revealed,
            "destroyed" | "ko" => MarkKind::Destroyed,
            "battled" => MarkKind::Battled,
            "hand-trashed" => MarkKind::HandTrashed,
            _ => return None,
        };
        let def = *game.card_index.get(&self.card)?;
        let unit_ok = match kind {
            // the unit may have left play since (the mark then simply matches nothing)
            MarkKind::Battled => self.unit.is_some(),
            _ => self.unit.is_none(),
        };
        ((game.any_turn_log || kind == MarkKind::Revealed) && unit_ok && self.other < players).then_some(crate::state::TurnMark { kind, def, unit: self.unit, other: self.other })
    }
}

/// An effect kept for the end of the turn: the `delayed` block (card, effect, action) that made it, the effect's own card, "that
/// card" when it was made, and the turn at whose end it runs (rule 6-6-1-2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelayedSave {
    pub card: String,
    pub effect: usize,
    pub action: usize,
    pub source: Handle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Handle>,
    pub turn: u32,
}

/// A rule a player is bound by: the `player-rule` block (card, effect, action) that made it, who controlled that effect, and the turn
/// at whose `expire-bonuses` step it ends. Public: the effect resolved in the open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleSave {
    pub card: String,
    pub effect: usize,
    pub action: usize,
    pub controller: usize,
    pub until_turn: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_end_phase: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eligible: Option<Vec<Handle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ExpiryOrigin>,
}

/// A trigger waiting to be ordered: effect `effect` of `card`, whose source is `source`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerSave {
    pub source: Handle,
    pub card: String,
    pub effect: usize,
    /// "That card" the trigger already remembers (the card a played-card reaction is about), when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Handle>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum TargetSave {
    Player { seat: usize },
    Unit { card: Handle },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum TaskSave {
    Effect {
        player: usize,
        source: Handle,
        card: String,
        effect: usize,
        stage: u8,
        action: usize,
        sub: u32,
        /// The card the latest step acted on ("that card"), when there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chosen: Option<Handle>,
        /// The number the controller chose ("choose a cost"), when there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expiry_group: Option<u64>,
    },
    Battle {
        player: usize,
        source: Handle,
        target: TargetSave,
        action: usize,
        #[serde(default)]
        bonus: i64,
        #[serde(default)]
        redirects: u32,
        /// How far the battle's end has got (`battle_end_steps`); left out when 0.
        #[serde(default, skip_serializing_if = "is_zero_u8")]
        step: u8,
        /// The attacked unit already had [Blocker] when attacked, so it cannot block for itself; left out when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        held_blocker: bool,
    },
    Setup { step: usize, pos: usize },
    Order { player: usize, chosen: Vec<TriggerSave>, rest: Vec<TriggerSave> },
    Window {
        window: usize,
        actor: usize,
        responders: Vec<usize>,
        pos: usize,
        passes: usize,
        #[serde(default)]
        depth: u32,
    },
    /// The owner of `source` (a card of `card` just taken from a damage zone) is asked whether to
    /// use its `on-taken` effects.
    Taken { player: usize, source: Handle, card: String },
    FinishTaken { player: usize, source: Handle },
    ClearReveals { cards: Vec<Handle> },
    DamageTriggers { effects: Vec<(usize, TriggerSave)> },
    EntryTriggers { effects: Vec<(usize, TriggerSave)> },
    /// The rest of a damage dealt one point at a time (see `Task::Damage`; ruleset `damage_one_at_a_time`).
    Damage {
        player: usize,
        left: u32,
        #[serde(default, alias = "banish", skip_serializing_if = "std::ops::Not::not")]
        discard_damage_cards: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        was_empty: bool,
    },
    /// An attack whose controller still has to trash `left` hand cards before it is declared (see `Task::AttackCost`).
    AttackCost {
        player: usize,
        action: usize,
        attacker: Handle,
        target: TargetSave,
        left: u32,
    },
    AttackPayment {
        player: usize,
        action: usize,
        attacker: Handle,
        target: TargetSave,
        flags: Vec<usize>,
        legacy_discard: u32,
        cursor: CostCursor,
    },
    /// A card would leave the field and a replacement effect of its owner may apply (see `Task::Replace`).
    Replace {
        player: usize,
        target: Handle,
        leaving: LeavingSave,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        tried: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        payment: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        applying: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        order: Option<ReplacementProgress>,
    },
    DestroyGroup {
        remaining: Vec<(usize, Handle)>,
        confirmed: Vec<(usize, Handle)>,
        #[serde(default, skip_serializing_if = "GroupProtection::is_empty")]
        protection: GroupProtection,
    },
    /// A card is about to enter play (see `Task::Enter`).
    Enter {
        player: usize,
        card: Handle,
        action: Option<usize>,
        fire_play: bool,
        /// The card enters tired (written only when set).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        rested: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        grouped: bool,
    },
}

/// How a card would leave the field (`Task::Replace`): K.O.'d in battle, K.O.'d by an effect, or moved by an effect to zone `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum LeavingSave {
    #[serde(alias = "ko-battle")]
    DestroyedInBattle,
    #[serde(alias = "ko-effect")]
    DestroyedByEffect,
    Move {
        to: usize,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        top: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        face_up: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        private: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reveal: bool,
    },
    /// An effect would rest the card.
    Rest,
    /// A player would take `n` points of damage (the target is their Leader); `hit_by` the attacking unit of an attack's damage.
    Damage {
        n: u32,
        #[serde(default, alias = "banish", skip_serializing_if = "std::ops::Not::not")]
        discard_damage_cards: bool,
        dealer: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hit_by: Option<Handle>,
    },
}

impl LeavingSave {
    pub(crate) fn of(l: Leaving) -> LeavingSave {
        match l {
            Leaving::DestroyedInBattle => LeavingSave::DestroyedInBattle,
            Leaving::DestroyedByEffect => LeavingSave::DestroyedByEffect,
            Leaving::Move { to, top, face_up, private, reveal } => LeavingSave::Move { to, top, face_up, private, reveal },
            Leaving::Rest => LeavingSave::Rest,
            Leaving::Damage { n, discard_damage_cards, dealer, hit_by } => LeavingSave::Damage { n, discard_damage_cards, dealer, hit_by },
        }
    }
    pub(crate) fn leaving(self) -> Leaving {
        match self {
            LeavingSave::DestroyedInBattle => Leaving::DestroyedInBattle,
            LeavingSave::DestroyedByEffect => Leaving::DestroyedByEffect,
            LeavingSave::Move { to, top, face_up, private, reveal } => Leaving::Move { to, top, face_up, private, reveal },
            LeavingSave::Rest => Leaving::Rest,
            LeavingSave::Damage { n, discard_damage_cards, dealer, hit_by } => Leaving::Damage { n, discard_damage_cards, dealer, hit_by },
        }
    }
}

fn is_zero_u32(x: &u32) -> bool {
    *x == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum OptSave {
    Yes,
    No,
    Pass,
    Card { card: Handle },
    Redirect { card: Handle },
    Counter { card: Handle },
    CounterTo { card: Handle, target: Handle },
    Seat { seat: usize },
    Trigger { card: Handle, effect: usize },
    /// An option of a "choose one" question.
    Mode { index: usize },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptSave {
    pub player: usize,
    /// `pay-cost`, `discard`, `target`, `take-top`, `respond`, `first-player`, `mulligan` or `order`.
    pub purpose: String,
    pub options: Vec<OptSave>,
    pub auto: bool,
}

/// A saved game. See the module notes; the layout is documented in `docs/FORMAT_V0.md`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateSave {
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
    pub rng: [u64; 4],
    pub turn: u32,
    pub active: usize,
    pub phase: usize,
    pub phase_started: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_given_at_turn_start: Option<Handle>,
    pub actions_this_turn: u32,
    pub alive: Vec<bool>,
    /// The seat that moves first.
    pub first_seat: usize,
    /// How many turns each seat has started.
    pub turns_taken: Vec<u32>,
    /// `activate` abilities used this turn.
    pub used: Vec<UsedSave>,
    /// The last phase is over and end-of-turn effects are resolving.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ending: bool,
    /// The cards an "up to N" bonus under way has picked so far (left out when none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picked: Vec<Handle>,
    /// What cards remember for the rest of the turn: `(card, the card it remembers)` (left out when none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memories: Vec<(Handle, Handle)>,
    /// Life cards an effect revealed (turned face up) until it is over (left out when none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(alias = "revealed_life")]
    pub revealed_buffer: Vec<Handle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost_reveals: Vec<Handle>,
    pub players: Vec<PlayerSave>,
    pub stack: Vec<TaskSave>,
    /// Open questions about which resource cards a rule used (left out when none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_picks: Vec<ResourcePickSave>,
    pub prompt: Option<PromptSave>,
    pub result: Option<GameResult>,
    pub history: Vec<Choice>,
    /// Fingerprint of the state (`State::state_hash`), checked on load.
    pub hash: String,
}

/// A `ResourcePick` in a save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePickSave {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub payment: bool,
    pub decider: usize,
    pub owner: usize,
    /// `rest`, `ready`, `give` or `return`.
    pub kind: String,
    pub candidates: Vec<Handle>,
    pub taken: Vec<Handle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chosen: Vec<Handle>,
}

fn pick_kind_name(k: PickKind) -> &'static str {
    match k {
        PickKind::Rest => "rest",
        PickKind::Ready => "ready",
        PickKind::Give => "give",
        PickKind::Return => "return",
    }
}

fn pick_kind_of(name: &str) -> Option<PickKind> {
    Some(match name {
        "rest" => PickKind::Rest,
        "ready" => PickKind::Ready,
        "give" => PickKind::Give,
        "return" => PickKind::Return,
        _ => return None,
    })
}

pub(crate) fn purpose_name(p: Purpose) -> &'static str {
    match p {
        Purpose::PayCost => "pay-cost",
        Purpose::Discard => "discard",
        Purpose::Target => "target",
        Purpose::TakeTop => "take-top",
        Purpose::Respond => "respond",
        Purpose::FirstPlayer => "first-player",
        Purpose::Mulligan => "mulligan",
        Purpose::Order => "order",
        Purpose::Taken => "taken",
        Purpose::Search => "search",
        Purpose::BottomOrder => "bottom-order",
        Purpose::Pick => "pick",
        Purpose::Replace => "replace",
        Purpose::CostDiscard => "cost-discard",
        Purpose::CostPick => "cost-pick",
        Purpose::TopOrBottom => "top-or-bottom",
        Purpose::ChooseOne => "choose-one",
        Purpose::DelayedOrder => "delayed-order",
        Purpose::LookBuffer => "look-buffer",
        Purpose::May => "may",
        Purpose::ReturnResource => "return-resource",
        Purpose::ChooseNumber => "choose-number",
        Purpose::Peek => "peek",
        Purpose::BufferToLibrary => "buffer-to-library",
        Purpose::BufferOrder => "buffer-order",
        Purpose::BufferPlace => "buffer-place",
        Purpose::ReplaceInstead => "replace-instead",
        Purpose::ReplaceMay => "replace-may",
        Purpose::HowMany => "how-many",
        Purpose::BlindHand => "blind-hand",
        Purpose::ArrangeHand => "arrange-hand",
        Purpose::TopOrder => "top-order",
        Purpose::PlaceEnd => "place-top-or-bottom",
        Purpose::CostAlternative => "cost-alternative",
        Purpose::MoveGiven => "move-given",
        Purpose::PlayFirst => "play-first",
        Purpose::ReplacementOrder => "replacement-order",
        Purpose::EndPhaseOrder => "end-phase-order",
        Purpose::ResourcePick => "resource-pick",
    }
}

pub(crate) fn purpose_of(name: &str) -> Option<Purpose> {
    Some(match name {
        "replacement-order" => Purpose::ReplacementOrder,
        "end-phase-order" => Purpose::EndPhaseOrder,
        "resource-pick" => Purpose::ResourcePick,
        "pay-cost" => Purpose::PayCost,
        "discard" => Purpose::Discard,
        "target" => Purpose::Target,
        "take-top" => Purpose::TakeTop,
        "respond" => Purpose::Respond,
        "first-player" => Purpose::FirstPlayer,
        "mulligan" => Purpose::Mulligan,
        "order" => Purpose::Order,
        "taken" => Purpose::Taken,
        "search" => Purpose::Search,
        "bottom-order" => Purpose::BottomOrder,
        "pick" => Purpose::Pick,
        "replace" => Purpose::Replace,
        "cost-discard" => Purpose::CostDiscard,
        "cost-pick" => Purpose::CostPick,
        "top-or-bottom" => Purpose::TopOrBottom,
        "choose-one" => Purpose::ChooseOne,
        "delayed-order" => Purpose::DelayedOrder,
        "look-buffer" | "look-life" => Purpose::LookBuffer,
        "may" => Purpose::May,
        "return-resource" => Purpose::ReturnResource,
        "choose-number" => Purpose::ChooseNumber,
        "peek" => Purpose::Peek,
        "buffer-to-library" | "life-to-deck" => Purpose::BufferToLibrary,
        "buffer-order" | "life-order" => Purpose::BufferOrder,
        "buffer-place" | "life-place" => Purpose::BufferPlace,
        "replace-instead" => Purpose::ReplaceInstead,
        "replace-may" => Purpose::ReplaceMay,
        "how-many" => Purpose::HowMany,
        "blind-hand" => Purpose::BlindHand,
        "arrange-hand" => Purpose::ArrangeHand,
        "top-order" => Purpose::TopOrder,
        "place-top-or-bottom" => Purpose::PlaceEnd,
        "cost-alternative" => Purpose::CostAlternative,
        "move-given" => Purpose::MoveGiven,
        "play-first" => Purpose::PlayFirst,
        _ => return None,
    })
}

/// Check one saved card (and what is attached to it) against the pack and turn it into a card.
fn build_card(
    game: &Game,
    c: &CardSave,
    total: usize,
    seen: &mut BTreeSet<u32>,
    held: &mut BTreeMap<usize, usize>,
    zi: usize,
    depth: usize,
    turn: u32,
) -> Result<CardInst, SaveError> {
    let rs = &game.ruleset;
    let bad = |m: String| SaveError::Invalid(m);
    if depth > 0 {
        let may_attach_rested = rs.attach.is_some_and(|action| matches!(&rs.actions[action], ActionDef::Attach { rules, .. } if !rules.from_ready));
        if (c.rested && !may_attach_rested) || !c.mods.is_empty() || !c.bases.is_empty() || !c.attached.is_empty() || c.entered != 0 || c.face_up || !c.grants.is_empty() {
            return Err(bad("an attached card has an invalid rested state, carries bonuses or carries another card".into()));
        }
    }
    if c.entered > turn {
        return Err(bad("a card arrived on the board in a turn that has not happened".into()));
    }
    if c.face_up && rs.zones[zi].visibility == Visibility::Public {
        return Err(bad(format!("a face-up card in the zone `{}`, which is public", rs.zones[zi].name)));
    }
    // A lasting effect ends at a later turn's expire step: never at a turn that has passed, never further ahead than two rounds.
    let lasting_ok = |until: u32| until == crate::state::UNTIL_LEFT || (until > turn.saturating_sub(1) && until <= turn.saturating_add(2 * rs.players as u32 + 2));
    let origin_ok = |origin: Option<ExpiryOrigin>, deadline: Option<u32>| origin.is_none_or(|origin| {
        origin.valid(game, rs.players) && deadline.is_some_and(|until| until != BASE_UNTIL_BATTLE && until != UNTIL_LEFT)
    });
    let mut grants = Vec::new();
    let mut lasting_grants = Vec::new();
    for g in &c.grants {
        let fi = rs.flags.iter().position(|x| x.name == g.flag).ok_or_else(|| bad(format!("unknown flag `{}`", g.flag)))?;
        // a status keeping a card rested through its owner's next refresh may also lie on a Stage or a card of the attach pool
        let pool = rs.attach.and_then(|i| if let crate::catalog::ActionDef::Attach { pool, .. } = &rs.actions[i] { Some(*pool) } else { None });
        let refresh_only = rs.flags[fi].meaning == crate::catalog::FlagMeaning::SkipRefresh && (Some(zi) == rs.roles.support_zone || Some(zi) == pool) && depth == 0;
        if rs.zones[zi].visibility != Visibility::Public || (zi != rs.roles.board && Some(zi) != rs.roles.primary_unit && !refresh_only) {
            return Err(bad("a granted flag on a card that is not a unit".into()));
        }
        if !origin_ok(g.origin, g.until_turn) {
            return Err(bad("a granted flag has an invalid expiry origin".into()));
        }
        match g.until_turn {
            None if !g.until_end_phase => grants.push((fi, g.until_battle)),
            Some(u) if !g.until_battle && lasting_ok(u) && (!g.until_end_phase || u != UNTIL_LEFT) => lasting_grants.push((fi, join_deadline(u, g.until_end_phase), g.origin)),
            _ => return Err(bad("a lasting granted flag ends at an impossible turn".into())),
        }
    }
    let def = *game.card_index.get(&c.card).ok_or_else(|| bad(format!("unknown card `{}`", c.card)))?;
    if c.handle.0 as usize >= total || !seen.insert(c.handle.0) {
        return Err(bad(format!("card handle {} is out of range or used twice", c.handle.0)));
    }
    let mut mods = Vec::new();
    let mut battle_mods = Vec::new();
    let mut lasting_mods = Vec::new();
    for m in &c.mods {
        let si = rs.stats.iter().position(|x| *x == m.stat).ok_or_else(|| bad(format!("unknown stat `{}`", m.stat)))?;
        if m.amount.unsigned_abs() > MAX_ABS_VALUE as u64 || !origin_ok(m.origin, m.until_turn) {
            return Err(bad("a stat bonus is out of range".into()));
        }
        if let Some(u) = m.until_turn {
            if m.until_battle || !lasting_ok(u) || (m.until_end_phase && u == UNTIL_LEFT) {
                return Err(bad("a lasting stat bonus ends at an impossible turn".into()));
            }
            lasting_mods.push((si, m.amount, join_deadline(u, m.until_end_phase), m.origin));
        } else if m.until_end_phase {
            return Err(bad("an end-phase stat bonus needs an expiry turn".into()));
        } else if m.until_battle {
            battle_mods.push((si, m.amount));
        } else {
            mods.push((si, m.amount));
        }
    }
    if c.rested && !rs.zones[zi].restable {
        return Err(bad(format!("a card in the unrestable zone `{}` is rested", rs.zones[zi].name)));
    }
    *held.entry(def).or_insert(0) += 1;
    let mut attached = Vec::new();
    for a in &c.attached {
        attached.push(build_card(game, a, total, seen, held, zi, depth + 1, turn)?);
    }
    let mut base_sets = Vec::new();
    for b in &c.bases {
        let si = rs.stats.iter().position(|x| *x == b.stat).ok_or_else(|| bad(format!("unknown stat `{}`", b.stat)))?;
        if b.value.unsigned_abs() > MAX_ABS_VALUE as u64 || !lasting_ok(b.until_turn) || (b.until_end_phase && b.until_turn == BASE_UNTIL_BATTLE) || depth > 0
            || (zi != rs.roles.board && Some(zi) != rs.roles.primary_unit && (!b.fixed || Some(zi) != rs.roles.support_zone))
            || b.fixed && (!rs.stat_fixed_zero[si] || b.value != 0) || !origin_ok(b.origin, Some(b.until_turn)) {
            return Err(bad("an impossible base value set by an effect".into()));
        }
        base_sets.push(StatSet { stat: si, value: b.value, until: join_deadline(b.until_turn, b.until_end_phase), fixed: b.fixed, origin: b.origin });
    }
    Ok(CardInst { def, rested: c.rested, mods, battle_mods, handle: c.handle, attached, entered: c.entered, face_up: c.face_up, grants, lasting_mods, lasting_grants, base_sets })
}

impl State {
    /// The open `ResourcePick` questions as saved.
    pub(crate) fn save_resource_picks(&self, for_save: bool) -> Vec<ResourcePickSave> {
        self.resource_picks.iter().map(|p| ResourcePickSave {
            decider: p.decider,
            owner: p.owner,
            kind: pick_kind_name(p.kind).to_string(),
            // Existing clients strictly decode this part of an observation. The prompt carries the hint there.
            payment: for_save && p.payment,
            candidates: p.candidates.clone(),
            taken: p.taken.clone(),
            chosen: p.chosen.clone(),
        }).collect()
    }

    /// A complete, restorable copy of the state. Contains hidden information.
    pub fn save(&self) -> StateSave {
        let g = &self.game.0;
        let rs = &g.ruleset;
        if self.family.is_some() {
            // A rules-family game is fully described by its seed, decks and recorded choices: the save keeps
            // those (the other fields hold neutral values) and loading plays the choices again.
            return StateSave {
                resource_picks: Vec::new(),
                format: SAVE_FORMAT,
                ruleset_id: rs.id.clone(),
                ruleset_version: rs.version.clone(),
                pack_id: g.manifest.pack_id.clone(),
                pack_version: g.manifest.pack_version.clone(),
                pack_hash: g.pack_hash.clone(),
                seed: self.seed,
                decks: self.deck_ids.iter().map(|&d| g.decks[d].id.clone()).collect(),
                deck_formats: self.deck_ids.iter().map(|&d| g.decks[d].format.clone()).collect(),
                rng: crate::rng::Rng::new(self.seed).state_words(),
                turn: self.turn,
                active: self.active,
                phase: 0,
                phase_started: false,
                place_given_at_turn_start: None,
                actions_this_turn: 0,
                alive: self.alive.clone(),
                first_seat: 0,
                turns_taken: self.turns_taken.clone(),
                used: Vec::new(),
                ending: false,
                picked: Vec::new(),
                memories: Vec::new(),
                revealed_buffer: Vec::new(),
                cost_reveals: Vec::new(),
                players: Vec::new(),
                stack: Vec::new(),
                prompt: None,
                result: self.result.clone(),
                history: self.history.clone(),
                hash: self.state_hash(),
            };
        }
        fn card_save(g: &Game, c: &CardInst) -> CardSave {
            CardSave {
                handle: c.handle,
                card: g.cards[c.def].id.clone(),
                rested: c.rested,
                mods: c
                    .mods
                    .iter()
                    .map(|(s, a)| ModSave { stat: g.ruleset.stats[*s].clone(), amount: *a, until_battle: false, until_turn: None, until_end_phase: false, origin: None })
                    .chain(c.battle_mods.iter().map(|(s, a)| ModSave { stat: g.ruleset.stats[*s].clone(), amount: *a, until_battle: true, until_turn: None, until_end_phase: false, origin: None }))
                    .chain(c.lasting_mods.iter().map(|(s, a, u, origin)| {
                        let (turn, until_end_phase) = split_deadline(*u);
                        ModSave { stat: g.ruleset.stats[*s].clone(), amount: *a, until_battle: false, until_turn: Some(turn), until_end_phase, origin: *origin }
                    }))
                    .collect(),
                attached: c.attached.iter().map(|a| card_save(g, a)).collect(),
                entered: c.entered,
                face_up: c.face_up,
                grants: c
                    .grants
                    .iter()
                    .map(|(f, b)| GrantSave { flag: g.ruleset.flags[*f].name.clone(), until_battle: *b, until_turn: None, until_end_phase: false, origin: None })
                    .chain(c.lasting_grants.iter().map(|(f, u, origin)| {
                        let (turn, until_end_phase) = split_deadline(*u);
                        GrantSave { flag: g.ruleset.flags[*f].name.clone(), until_battle: false, until_turn: Some(turn), until_end_phase, origin: *origin }
                    }))
                    .collect(),
                bases: c.base_sets.iter().map(|set| {
                    let (until_turn, until_end_phase) = split_deadline(set.until);
                    BaseSave { stat: g.ruleset.stats[set.stat].clone(), value: set.value, until_turn, until_end_phase, fixed: set.fixed, origin: set.origin }
                }).collect(),
            }
        }
        let card = |c: &CardInst| card_save(g, c);
        let trig = |t: &EffectTask| TriggerSave { source: t.source, card: g.cards[t.def].id.clone(), effect: t.effect, chosen: t.chosen };
        let _ = rs;
        StateSave {
            format: SAVE_FORMAT,
            ruleset_id: rs.id.clone(),
            ruleset_version: rs.version.clone(),
            pack_id: g.manifest.pack_id.clone(),
            pack_version: g.manifest.pack_version.clone(),
            pack_hash: g.pack_hash.clone(),
            seed: self.seed,
            deck_formats: self.deck_ids.iter().map(|&d| g.decks[d].format.clone()).collect(),
            decks: self.deck_ids.iter().map(|&d| g.decks[d].id.clone()).collect(),
            rng: self.rng.state_words(),
            turn: self.turn,
            active: self.active,
            phase: self.phase,
            phase_started: self.phase_started,
            place_given_at_turn_start: self.place_given_at_turn_start,
            actions_this_turn: self.actions_this_turn,
            alive: self.alive.clone(),
            first_seat: self.first_seat,
            turns_taken: self.turns_taken.clone(),
            used: self
                .used
                .iter()
                .map(|u| match *u {
                    Used::Card(handle, effect) => UsedSave::Card { handle, effect },
                    Used::Name(group, effect) => UsedSave::Name { card: g.cards[group].id.clone(), effect },
                })
                .collect(),
            ending: self.ending,
            picked: self.picked.clone(),
            memories: self.memories.clone(),
            revealed_buffer: self.revealed_buffer.clone(),
            cost_reveals: self.cost_reveals.clone(),
            players: self
                .players
                .iter()
                .map(|p| PlayerSave {
                    zones: p.zones.iter().map(|z| z.iter().map(card).collect()).collect(),
                    counters: p.counters.clone(),
                    known_bottom: p.known_bottom.clone(),
                    known_top: p.known_top.clone(),
                    rules: p.rules.iter().map(|r| r.save(g)).collect(),
                    delayed: p.delayed.iter().map(|d| d.save(g)).collect(),
                    deck_out_pending: p.deck_out_pending,
                    turn_log: p.turn_log.iter().map(|m| MarkSave::of(g, m)).collect(),
                    extra_turns: p.extra_turns,
                })
                .collect(),
            stack: self
                .stack
                .iter()
                .map(|t| match t {
                    Task::Effect(e) => TaskSave::Effect {
                        player: e.player,
                        source: e.source,
                        card: g.cards[e.def].id.clone(),
                        effect: e.effect,
                        stage: e.stage,
                        action: e.action,
                        sub: e.sub,
                        chosen: e.chosen,
                        number: e.number,
                        expiry_group: e.expiry_group,
                    },
                    Task::Setup { step, pos } => TaskSave::Setup { step: *step, pos: *pos },
                    Task::Order { player, chosen, rest } => TaskSave::Order {
                        player: *player,
                        chosen: chosen.iter().map(trig).collect(),
                        rest: rest.iter().map(trig).collect(),
                    },
                    Task::AttackCost { player, action, attacker, target, left } => TaskSave::AttackCost {
                        player: *player,
                        action: *action,
                        attacker: *attacker,
                        target: match target {
                            TargetRef::Player(s) => TargetSave::Player { seat: *s },
                            TargetRef::Unit(h) => TargetSave::Unit { card: *h },
                        },
                        left: *left,
                    },
                    Task::AttackPayment { player, action, attacker, target, flags, legacy_discard, cursor } => TaskSave::AttackPayment {
                        player: *player,
                        action: *action,
                        attacker: *attacker,
                        target: match target {
                            TargetRef::Player(seat) => TargetSave::Player { seat: *seat },
                            TargetRef::Unit(card) => TargetSave::Unit { card: *card },
                        },
                        flags: flags.clone(),
                        legacy_discard: *legacy_discard,
                        cursor: *cursor,
                    },
                    Task::Battle { player, source, target, action, bonus, redirects, step, held_blocker } => TaskSave::Battle {
                        step: *step,
                        held_blocker: *held_blocker,
                        player: *player,
                        source: *source,
                        target: match target {
                            TargetRef::Player(s) => TargetSave::Player { seat: *s },
                            TargetRef::Unit(h) => TargetSave::Unit { card: *h },
                        },
                        action: *action,
                        bonus: *bonus,
                        redirects: *redirects,
                    },
                    Task::Window { window, actor, responders, pos, passes, depth } => {
                        TaskSave::Window { window: *window, actor: *actor, responders: responders.clone(), pos: *pos, passes: *passes, depth: *depth }
                    }
                    Task::Taken { player, source, def } => TaskSave::Taken { player: *player, source: *source, card: g.cards[*def].id.clone() },
                    Task::FinishTaken { player, source } => TaskSave::FinishTaken { player: *player, source: *source },
                    Task::ClearReveals(cards) => TaskSave::ClearReveals { cards: cards.clone() },
                    Task::DamageTriggers(effects) => TaskSave::DamageTriggers { effects: effects.iter().map(|task| (task.player, trig(task))).collect() },
                    Task::EntryTriggers(effects) => TaskSave::EntryTriggers { effects: effects.iter().map(|task| (task.player, trig(task))).collect() },
                    Task::Replace { player, target, leaving, tried, payment, applying, order } => TaskSave::Replace { player: *player, target: *target, leaving: LeavingSave::of(*leaving), tried: *tried, payment: *payment, applying: *applying, order: order.clone() },
                    Task::DestroyGroup { remaining, confirmed, protection } => TaskSave::DestroyGroup { remaining: remaining.clone(), confirmed: confirmed.clone(), protection: protection.clone() },
                    Task::Damage { player, left, discard_damage_cards, was_empty } => TaskSave::Damage { player: *player, left: *left, discard_damage_cards: *discard_damage_cards, was_empty: *was_empty },
                    Task::Enter { player, card, action, fire_play, rested, grouped } => {
                        TaskSave::Enter { player: *player, card: *card, action: *action, fire_play: *fire_play, rested: *rested, grouped: *grouped }
                    }
                })
                .collect(),
            resource_picks: self.save_resource_picks(true),
            prompt: self.prompt.as_ref().map(|p| PromptSave {
                player: p.player,
                purpose: purpose_name(p.purpose).to_string(),
                options: p
                    .options
                    .iter()
                    .map(|o| match *o {
                        Opt::Yes => OptSave::Yes,
                        Opt::No => OptSave::No,
                        Opt::Pass => OptSave::Pass,
                        Opt::Card(h) => OptSave::Card { card: h },
                        Opt::Redirect(h) => OptSave::Redirect { card: h },
                        Opt::Counter(h) => OptSave::Counter { card: h },
                        Opt::CounterTo { card, target } => OptSave::CounterTo { card, target },
                        Opt::Seat(sn) => OptSave::Seat { seat: sn },
                        Opt::Trigger { card, effect } => OptSave::Trigger { card, effect },
                        Opt::Mode(index) => OptSave::Mode { index },
                    })
                    .collect(),
                auto: p.auto,
            }),
            result: self.result.clone(),
            history: self.history.clone(),
            hash: self.state_hash(),
        }
    }

    /// The save as JSON text.
    pub fn save_string(&self) -> String {
        serde_json::to_string(&self.save()).expect("a save always serialises")
    }

    /// Read a save from text (size cap, repeated keys and unknown fields refused) and restore it.
    pub fn load_save_str(game: Arc<Game>, text: &str) -> Result<State, SaveError> {
        if text.len() > MAX_SAVE_BYTES {
            return Err(SaveError::TooLarge(text.len()));
        }
        let save: StateSave = parse_file("saved game", text).map_err(|e| SaveError::Parse(e.to_string()))?;
        State::from_save(game, save)
    }

    /// Restore a state from a save, checking it against the pack.
    pub fn from_save(game: Arc<Game>, s: StateSave) -> Result<State, SaveError> {
        if game.family.is_some() {
            return State::restore_family(game, s);
        }
        State::restore(game, s, false)
    }

    /// Restore a rules-family game by playing the saved choices again from the seed, then checking the
    /// fingerprint and the saved turn, active seat and result.
    fn restore_family(game: Arc<Game>, s: StateSave) -> Result<State, SaveError> {
        let bad = |m: String| SaveError::Invalid(m);
        let mism = |what: &str, a: &str, b: &str| SaveError::Mismatch(format!("{what}: save has `{a}`, pack has `{b}`"));
        if s.format != SAVE_FORMAT {
            return Err(SaveError::Mismatch(format!("save format {} is not supported (this engine reads {SAVE_FORMAT})", s.format)));
        }
        if s.ruleset_id != game.ruleset.id {
            return Err(mism("ruleset id", &s.ruleset_id, &game.ruleset.id));
        }
        if s.ruleset_version != game.ruleset.version {
            return Err(mism("ruleset version", &s.ruleset_version, &game.ruleset.version));
        }
        if s.pack_id != game.manifest.pack_id {
            return Err(mism("pack id", &s.pack_id, &game.manifest.pack_id));
        }
        if s.pack_version != game.manifest.pack_version {
            return Err(mism("pack version", &s.pack_version, &game.manifest.pack_version));
        }
        if s.pack_hash != game.pack_hash {
            return Err(mism("pack hash", &s.pack_hash, &game.pack_hash));
        }
        if s.history.len() > MAX_HISTORY {
            return Err(bad(format!("more than {MAX_HISTORY} recorded choices")));
        }
        let mut st = State::new(game, s.seed, &s.decks).map_err(|e| bad(e.to_string()))?;
        for (i, c) in s.history.iter().enumerate() {
            st.apply(*c).map_err(|_| bad(format!("recorded choice {} is not legal", i + 1)))?;
        }
        if st.state_hash() != s.hash || st.turn != s.turn || st.active != s.active || st.result != s.result {
            return Err(bad("the saved fingerprint does not match the recorded choices".into()));
        }
        Ok(st)
    }

    /// Shared by loading and by sampling from an observation. With `sampled` the open question
    /// may be missing (the caller rebuilds it from the queue) and the fingerprint is not checked.
    pub(crate) fn restore(game: Arc<Game>, s: StateSave, sampled: bool) -> Result<State, SaveError> {
        let rs = &game.ruleset;
        let bad = |m: String| SaveError::Invalid(m);
        let mism = |what: &str, a: &str, b: &str| SaveError::Mismatch(format!("{what}: save has `{a}`, pack has `{b}`"));
        if s.format != SAVE_FORMAT {
            return Err(SaveError::Mismatch(format!("save format {} is not supported (this engine reads {SAVE_FORMAT})", s.format)));
        }
        if s.ruleset_id != rs.id {
            return Err(mism("ruleset id", &s.ruleset_id, &rs.id));
        }
        if s.ruleset_version != rs.version {
            return Err(mism("ruleset version", &s.ruleset_version, &rs.version));
        }
        if s.pack_id != game.manifest.pack_id {
            return Err(mism("pack id", &s.pack_id, &game.manifest.pack_id));
        }
        if s.pack_version != game.manifest.pack_version {
            return Err(mism("pack version", &s.pack_version, &game.manifest.pack_version));
        }
        if s.pack_hash != game.pack_hash {
            return Err(mism("pack hash", &s.pack_hash, &game.pack_hash));
        }
        if !s.deck_formats.is_empty() && s.deck_formats != game.deck_formats(&s.decks) {
            return Err(bad("The saved deck formats do not match this game.".into()));
        }
        let n = rs.players;
        if s.decks.len() != n || s.players.len() != n || s.alive.len() != n || s.turns_taken.len() != n {
            return Err(bad(format!("this ruleset has {n} players")));
        }
        if s.history.len() > MAX_HISTORY {
            return Err(bad(format!("more than {MAX_HISTORY} recorded choices")));
        }
        let mut deck_ids = Vec::new();
        for d in &s.decks {
            deck_ids.push(game.deck_index(d).ok_or_else(|| bad(format!("unknown deck `{d}`")))?);
        }
        let rng = Rng::from_state_words(s.rng).ok_or_else(|| bad("the random generator state is all zero".into()))?;
        if s.phase >= rs.phases.len() {
            return Err(bad(format!("phase {} does not exist", s.phase)));
        }
        if s.active >= n {
            return Err(bad(format!("active player {} does not exist", s.active)));
        }
        if s.turn == 0 {
            return Err(bad("turn must be at least 1".into()));
        }
        // A game ends when the turn after the limit would start, so no honest state is later than that.
        // Checked here, before the fingerprint, because the fingerprint is unkeyed and anyone can recompute it.
        let last_turn = u64::from(rs.turn_limit.turns) + 1;
        if u64::from(s.turn) > last_turn {
            return Err(bad(format!("turn {} is past the turn limit (the last possible turn is {last_turn})", s.turn)));
        }
        if s.actions_this_turn > rs.max_actions_per_turn {
            return Err(bad("more actions this turn than the ruleset allows".into()));
        }
        if s.first_seat >= n {
            return Err(bad(format!("first player {} does not exist", s.first_seat)));
        }
        if s.turns_taken.iter().any(|&t| t > s.turn) {
            return Err(bad("a seat has started more turns than have been played".into()));
        }
        if s.used.len() > 100_000 {
            return Err(bad("too many abilities used this turn".into()));
        }

        // Cards: names to indices, handles unique and in range, each player holds exactly their deck.
        let total: usize = deck_ids.iter().map(|&d| game.decks[d].cards.len()).sum();
        let mut seen: BTreeSet<u32> = BTreeSet::new();
        let mut players = Vec::new();
        for (p, ps) in s.players.iter().enumerate() {
            if ps.zones.len() != rs.zones.len() {
                return Err(bad(format!("player {p}: expected {} zones, found {}", rs.zones.len(), ps.zones.len())));
            }
            if ps.counters.len() != rs.counters.len() {
                return Err(bad(format!("player {p}: expected {} counters, found {}", rs.counters.len(), ps.counters.len())));
            }
            for (ci, v) in ps.counters.iter().enumerate() {
                let c = &rs.counters[ci];
                if v.unsigned_abs() > MAX_ABS_VALUE as u64 || *v < c.min || c.max.is_some_and(|m| *v > m) {
                    return Err(bad(format!("player {p}: counter `{}` has the impossible value {v}", c.name)));
                }
            }
            let mut zones: Vec<Vec<CardInst>> = Vec::new();
            let mut held: BTreeMap<usize, usize> = BTreeMap::new();
            for (zi, z) in ps.zones.iter().enumerate() {
                if let Some(cap) = rs.zones[zi].capacity {
                    if z.len() as u64 > cap as u64 {
                        return Err(bad(format!("player {p}: zone `{}` holds more than its capacity {cap}", rs.zones[zi].name)));
                    }
                }
                let mut cards = Vec::new();
                for c in z {
                    if !c.attached.is_empty() {
                        let ok = match rs.attach.map(|i| &rs.actions[i]) {
                            Some(ActionDef::Attach { max_per_unit, .. }) => {
                                (zi == rs.roles.board || Some(zi) == rs.roles.primary_unit) && c.attached.len() as u64 <= *max_per_unit as u64
                            }
                            _ => false,
                        };
                        if !ok {
                            return Err(bad(format!("a card in zone `{}` carries attached cards it cannot carry", rs.zones[zi].name)));
                        }
                    }
                    cards.push(build_card(&game, c, total, &mut seen, &mut held, zi, 0, s.turn)?);
                }
                zones.push(cards);
            }
            let mut want: BTreeMap<usize, usize> = BTreeMap::new();
            for &ci in &game.decks[deck_ids[p]].cards {
                *want.entry(ci).or_insert(0) += 1;
            }
            if held != want {
                return Err(bad(format!("player {p} does not hold exactly the cards of deck `{}`", s.decks[p])));
            }
            // What the player knows of their library's bottom must be a true suffix of it.
            let lib = &zones[rs.roles.library];
            let kb = &ps.known_bottom;
            if kb.len() > lib.len() || !lib[lib.len() - kb.len()..].iter().zip(kb).all(|(c, h)| c.handle == *h) {
                return Err(bad(format!("player {p}: the known bottom of the library is not the bottom of the library")));
            }
            if ps.known_top.len() > lib.len() || !lib.iter().zip(&ps.known_top).all(|(c, h)| c.handle == *h) {
                return Err(bad(format!("player {p}: the known top of the library is not its prefix")));
            }
            let mut rules = Vec::new();
            for r in &ps.rules {
                let rule = crate::state::RuleRef::load(&game, r, n, s.turn).ok_or_else(|| bad(format!("player {p}: an impossible player rule")))?;
                if let Some(eligible) = &rule.eligible {
                    if eligible.windows(2).any(|pair| pair[0].0 >= pair[1].0) || eligible.iter().any(|handle| {
                        !zones.iter().enumerate().any(|(zone, cards)| crate::state::replacement_snapshot_zone(rs, zone) && cards.iter().any(|card| card.handle == *handle))
                    }) {
                        return Err(bad(format!("player {p}: impossible replacement eligibility")));
                    }
                }
                rules.push(rule);
            }
            let mut turn_log = Vec::new();
            for m in &ps.turn_log {
                turn_log.push(m.load(&game, n).ok_or_else(|| bad(format!("player {p}: an impossible record of the turn")))?);
            }
            players.push(PlayerState { zones, counters: ps.counters.clone(), known_bottom: ps.known_bottom.clone(), known_top: ps.known_top.clone(), rules, delayed: Vec::new(), deck_out_pending: ps.deck_out_pending, turn_log, extra_turns: ps.extra_turns.min(100) });
        }
        if seen.len() != total {
            return Err(bad("handles are not one per card".into()));
        }
        // Effects kept for the end of the turn name cards that exist and `delayed` blocks of the pack, for this turn.
        for (p, ps) in s.players.iter().enumerate() {
            for d in &ps.delayed {
                let exists = |h: Handle| seen.contains(&h.0);
                let r = crate::state::DelayedRef::load(&game, d, &exists, s.turn).ok_or_else(|| bad(format!("player {p}: an impossible effect kept for the end of the turn")))?;
                players[p].delayed.push(r);
            }
        }
        let exists = |h: Handle| seen.contains(&h.0);
        if s.picked.iter().any(|h| !seen.contains(&h.0)) || s.picked.len() > crate::pack::MAX_PICKS as usize {
            return Err(bad("the picks under way name a card that does not exist".into()));
        }
        if s.memories.iter().any(|(a, b)| !seen.contains(&a.0) || !seen.contains(&b.0)) || s.memories.len() > 64 {
            return Err(bad("a card remembers a card that does not exist".into()));
        }
        if s.revealed_buffer.iter().any(|h| !seen.contains(&h.0)) || s.revealed_buffer.len() > 16 {
            return Err(bad("a revealed Life card that does not exist".into()));
        }
        let ctx = Ctx::new(&game, &players, &s.alive, s.active).at_turn(s.turn).with_picked(&s.picked);
        if s.cost_reveals.iter().any(|&handle| {
            !ctx.find(handle).is_some_and(|(owner, zone, index)| players[owner].zones[zone][index].face_up)
        }) {
            return Err(bad("a card revealed by a cost must still be face up".into()));
        }

        // Abilities used this turn.
        let mut used = Vec::new();
        for u in &s.used {
            let u = match u {
                UsedSave::Card { handle, effect } => {
                    let Some((o, z, i)) = ctx.find(*handle) else { return Err(bad("a used ability names a card that does not exist".into())) };
                    let def = &game.cards[players[o].zones[z][i].def];
                    if def.effects.get(*effect).and_then(|e| e.once) != Some(OnceScope::Card) {
                        return Err(bad("a used ability is not a once-per-card ability".into()));
                    }
                    Used::Card(*handle, *effect)
                }
                UsedSave::Name { card, effect } => {
                    let def = *game.card_index.get(card).ok_or_else(|| bad(format!("a used ability names the unknown card `{card}`")))?;
                    if game.cards[def].effects.get(*effect).and_then(|e| e.once) != Some(OnceScope::Name) {
                        return Err(bad("a used ability is not a once-per-name ability".into()));
                    }
                    Used::Name(game.cards[def].name_group, *effect)
                }
            };
            if used.contains(&u) {
                return Err(bad("an ability is listed as used twice".into()));
            }
            used.push(u);
        }

        // The queue.
        let mut stack = Vec::new();
        for (i, t) in s.stack.iter().enumerate() {
            let task = match t {
                TaskSave::Effect { player, source, card, effect, stage, action, sub, chosen, number, expiry_group } => {
                    if number.is_some_and(|v| v.abs() > crate::pack::MAX_ABS_VALUE) {
                        return Err(bad(format!("queue[{i}]: impossible chosen number")));
                    }
                    let def = *game.card_index.get(card).ok_or_else(|| bad(format!("queue: unknown card `{card}`")))?;
                    let Some(e) = game.cards[def].effects.get(*effect) else {
                        return Err(bad(format!("queue[{i}]: `{card}` has no effect {effect}")));
                    };
                    // A look-top block keeps its phase in the high bits of `sub` (see `look_phase`).
                    let look_sub = *stage == 2
                        && matches!(e.actions.get(*action), Some(Block::LookTop { .. }))
                        && match look_phase(*sub) {
                            LookPhase::Take(k) => k <= 1000,
                            LookPhase::End(m) => m <= 1000,
                            LookPhase::Arrange(m, left) => m <= 1000 && left <= m,
                            LookPhase::Bottom(_) => false,
                        };
                    // an ordered move keeps its counts in `sub` (see `ORDER_PHASE`)
                    let order_sub = *stage == 2 && matches!(e.actions.get(*action), Some(Block::Move { order: true, .. })) && (*sub & !(crate::state::ORDER_PHASE | crate::state::COUNT_PHASE | crate::catalog::ALSO_PHASE | 0x0FFF_FFFF)) == 0;
                    // a `give-resource` with `any_state` marks its answered how-many question in a high bit
                    let give_sub = matches!(*stage, 2 | APPLY_SELECTION) && match e.actions.get(*action) {
                        Some(Block::Give { any_state: true, up_to: false, .. }) => (*sub & !crate::state::GIVE_ASKED) <= 1000,
                        Some(Block::Give { up_to: true, rested_only: true, count, .. }) if *sub & crate::state::GIVE_PICK != 0 => {
                            let left = (*sub & crate::state::GIVE_TOTAL) >> 6;
                            left > 0 && left <= *count && chosen.is_some()
                                && *sub & !(crate::state::GIVE_PICK | crate::state::GIVE_TOTAL | 63) == 0
                        }
                        Some(Block::Give { up_to: true, any_state, .. }) => {
                            let allowed = crate::state::GIVE_AMOUNT | (if *any_state { crate::state::GIVE_SPLIT | crate::state::GIVE_TOTAL } else { 0 }) | 63;
                            *sub & crate::state::GIVE_AMOUNT != 0 && *sub & !allowed == 0 && chosen.is_some()
                        }
                        _ => false,
                    };
                    // a cost with alternatives keeps the chosen one in the high bits (checked with the cost below)
                    let alt_sub = *stage == 3 && (*sub >> crate::catalog::ALT_SHIFT) <= 4;
                    let apply_sub = *stage == APPLY_SELECTION && chosen.is_some() && e.actions.get(*action).is_some_and(|block| {
                        block.selector().is_some_and(|selector| deferred_pick(&game.ruleset, block, selector))
                            && (*sub <= 1 || give_sub || *sub <= COUNT_SELECTED_MOVE | 1 && matches!(block, Block::Move { .. }))
                    });
                    if *player >= n || !exists(*source) || *stage > APPLY_SELECTION || (*stage == APPLY_SELECTION && !apply_sub)
                        || (*stage != 3 && *action > e.actions.len()) || (*sub > 1_000_000 && !look_sub && !order_sub && !alt_sub && !give_sub) || chosen.is_some_and(|h| !exists(h)) {
                        return Err(bad(format!("queue[{i}]: impossible effect task")));
                    }
                    // The task must be about the card its source handle points to.
                    let holds = |h: Handle| players.iter().flat_map(|ps| ps.zones.iter().flatten()).find(|c| c.handle == h).map(|c| c.def);
                    if holds(*source) != Some(def) {
                        return Err(bad(format!("queue[{i}]: the effect says `{card}` but its source card is another card")));
                    }
                    if *stage == 1 && e.cost.is_none() && !e.optional {
                        return Err(bad(format!("queue[{i}]: waiting on a cost or decision the effect does not have")));
                    }
                    if *stage == 3 && e.cost.as_ref().is_none_or(|c| *action > c.question_parts().len()) {
                        return Err(bad(format!("queue[{i}]: paying a part of a cost the effect does not have")));
                    }
                    if *stage == 3 && ((*sub & ((1 << crate::catalog::ALT_SHIFT) - 1)) > 2000 || (*sub >> crate::catalog::ALT_SHIFT) > 4) {
                        return Err(bad(format!("queue[{i}]: impossible progress in paying a cost")));
                    }
                    if expiry_group.is_some_and(|group| !(1..u64::MAX).contains(&group) || !matches!(*stage, 2 | 3 | APPLY_SELECTION)) {
                        return Err(bad(format!("queue[{i}]: invalid expiry group")));
                    }
                    Task::Effect(EffectTask { player: *player, source: *source, def, effect: *effect, stage: *stage, action: *action, sub: *sub, chosen: *chosen, number: *number, expiry_group: *expiry_group })
                }
                TaskSave::Battle { player, source, target, action, bonus, redirects, step, held_blocker } => {
                    if *step > crate::state::BATTLE_INTERRUPTED || (matches!(*step, 1 | 2) && !rs.resolve_battle_in_steps) {
                        return Err(bad(format!("queue[{i}]: impossible battle step")));
                    }
                    if bonus.unsigned_abs() > MAX_ABS_VALUE as u64 * 1000 || *redirects > 1_000_000 {
                        return Err(bad(format!("queue[{i}]: impossible attack bonus")));
                    }
                    if *player >= n || !exists(*source) || !matches!(rs.actions.get(*action), Some(ActionDef::Attack { .. })) {
                        return Err(bad(format!("queue[{i}]: impossible attack")));
                    }
                    // A target can be changed at most as often as the windows after this attack allow.
                    let most = rs.windows.iter().filter(|w| w.after == *action).filter_map(|w| w.redirect.as_ref().map(|r| r.limit)).max().unwrap_or(0);
                    if *redirects > most {
                        return Err(bad(format!("queue[{i}]: the attack was redirected {redirects} times but the rules allow at most {most}")));
                    }
                    let target = match target {
                        TargetSave::Player { seat } if *seat < n => TargetRef::Player(*seat),
                        TargetSave::Unit { card } if exists(*card) => TargetRef::Unit(*card),
                        _ => return Err(bad(format!("queue[{i}]: impossible attack target"))),
                    };
                    Task::Battle { player: *player, source: *source, target, action: *action, bonus: *bonus, redirects: *redirects, step: *step, held_blocker: *held_blocker }
                }
                TaskSave::AttackCost { player, action, attacker, target, left } => {
                    let target = match target {
                        TargetSave::Player { seat } if *seat < n => TargetRef::Player(*seat),
                        TargetSave::Unit { card } if exists(*card) => TargetRef::Unit(*card),
                        _ => return Err(bad(format!("queue[{i}]: impossible attack target"))),
                    };
                    // only the player whose turn it is attacks; the task is the top of the queue's bottom part (nothing is declared yet)
                    if *player >= n || !exists(*attacker) || !matches!(rs.actions.get(*action), Some(ActionDef::Attack { .. })) || *left == 0 || *left > 10 || !game.any_attack_cost {
                        return Err(bad(format!("queue[{i}]: impossible attack cost")));
                    }
                    Task::AttackCost { player: *player, action: *action, attacker: *attacker, target, left: *left }
                }
                TaskSave::AttackPayment { player, action, attacker, target, flags, legacy_discard, cursor } => {
                    let target = match target {
                        TargetSave::Player { seat } if *seat < n && *seat != *player => TargetRef::Player(*seat),
                        TargetSave::Unit { card } if exists(*card) => TargetRef::Unit(*card),
                        _ => return Err(bad(format!("queue[{i}]: impossible attack target"))),
                    };
                    if *player != s.active || !exists(*attacker)
                        || !matches!(rs.actions.get(*action), Some(ActionDef::Attack { .. }))
                        || flags.len() > 10_000 || *legacy_discard > 100_000 || cursor.chosen.is_some_and(|card| !exists(card))
                    {
                        return Err(bad(format!("queue[{i}]: impossible attack payment")));
                    }
                    let cost = attack_payment_cost(&game, flags, *legacy_discard).ok_or_else(|| bad(format!("queue[{i}]: unknown attack cost")))?;
                    let parts = cost.question_parts();
                    if cursor.part > parts.len() || cursor.sub >> ALT_SHIFT > 4
                        || (cursor.sub >> ALT_SHIFT != 0 && !matches!(parts.get(cursor.part), Some(Cost::Either(alts)) if (cursor.sub >> ALT_SHIFT) as usize <= alts.len()))
                    {
                        return Err(bad(format!("queue[{i}]: impossible attack payment progress")));
                    }
                    Task::AttackPayment { player: *player, action: *action, attacker: *attacker, target, flags: flags.clone(), legacy_discard: *legacy_discard, cursor: *cursor }
                }
                TaskSave::Setup { step, pos } => {
                    // alone, or (the Leaders' start-of-the-game effects are resolving above it) right after the `start-effects` step
                    let active = crate::state::START_EFFECTS_ACTIVE;
                    let tracking = rs.shuffle_start_effect_decks && matches!(rs.setup.get(*step), Some(Step::StartEffects))
                        && *pos >= active && *pos < active + (1 << n);
                    let effects_above = tracking || (!rs.shuffle_start_effect_decks && *step > 0 && matches!(rs.setup.get(*step - 1), Some(Step::StartEffects)));
                    if i != 0 || (s.stack.len() != 1 && !effects_above) || *step > rs.setup.len() || (*pos > n && !tracking) {
                        return Err(bad(format!("queue[{i}]: impossible setup task")));
                    }
                    Task::Setup { step: *step, pos: *pos }
                }
                TaskSave::Order { player, chosen, rest } => {
                    if *player >= n || rest.is_empty() || chosen.len() + rest.len() > 10_000 {
                        return Err(bad(format!("queue[{i}]: impossible trigger order")));
                    }
                    let holds = |h: Handle| players.iter().flat_map(|ps| ps.zones.iter().flatten()).find(|c| c.handle == h).map(|c| c.def);
                    let owner_of = |h: Handle| players.iter().position(|ps| ps.zones.iter().flatten().any(|c| c.handle == h));
                    let mut list = Vec::new();
                    for (k, t) in chosen.iter().chain(rest.iter()).enumerate() {
                        let def = *game.card_index.get(&t.card).ok_or_else(|| bad(format!("queue: unknown card `{}`", t.card)))?;
                        if game.cards[def].effects.get(t.effect).is_none() || !exists(t.source) || holds(t.source) != Some(def) {
                            return Err(bad(format!("queue[{i}]: impossible trigger")));
                        }
                        // Only these triggers are ever ordered (responses and taken cards never are),
                        // and only by the player they belong to.
                        if matches!(game.cards[def].effects[t.effect].trigger, Trigger::OnResponse | Trigger::OnTaken | Trigger::Activate) {
                            return Err(bad(format!("queue[{i}]: trigger {k} of the order is an effect that is never ordered (responses, taken cards and activations are not)")));
                        }
                        if owner_of(t.source) != Some(*player) {
                            return Err(bad(format!("queue[{i}]: trigger {k} of the order belongs to a card the ordering player does not own")));
                        }
                        if t.chosen.is_some_and(|h| !exists(h)) {
                            return Err(bad(format!("queue[{i}]: a trigger remembers a card that does not exist")));
                        }
                        list.push(EffectTask { player: *player, source: t.source, def, effect: t.effect, stage: 0, action: 0, sub: 0, chosen: t.chosen, number: None, expiry_group: None });
                    }
                    let (c, r) = list.split_at(chosen.len());
                    Task::Order { player: *player, chosen: c.to_vec(), rest: r.to_vec() }
                }
                TaskSave::Taken { player, source, card } => {
                    let def = *game.card_index.get(card).ok_or_else(|| bad(format!("queue: unknown card `{card}`")))?;
                    let holds = |h: Handle| players.iter().flat_map(|ps| ps.zones.iter().flatten()).find(|c| c.handle == h).map(|c| c.def);
                    let owner = players.iter().position(|ps| ps.zones.iter().flatten().any(|c| c.handle == *source));
                    let damage = rs.damage_zone.and_then(|zone| rs.zones[zone].damage);
                    if damage.is_none() || *player >= n || !exists(*source) || holds(*source) != Some(def) || owner != Some(*player)
                        || damage.and_then(|rule| rule.check_in).is_some_and(|zone| !players[*player].zones[zone].iter().any(|card| card.handle == *source)) {
                        return Err(bad(format!("queue[{i}]: impossible taken-card question")));
                    }
                    Task::Taken { player: *player, source: *source, def }
                }
                TaskSave::FinishTaken { player, source } => {
                    let valid = rs.damage_zone.and_then(|zone| rs.zones[zone].damage).is_some_and(|damage| damage.finish_to.is_some());
                    if !valid || *player >= n || !exists(*source) {
                        return Err(bad(format!("queue[{i}]: impossible taken-card completion")));
                    }
                    Task::FinishTaken { player: *player, source: *source }
                }
                TaskSave::ClearReveals { cards } => {
                    let valid = cards.iter().all(|&handle| ctx.find(handle).is_some_and(|(owner, zone, index)| {
                        rs.zones[zone].visibility != Visibility::Public && players[owner].zones[zone][index].face_up
                    }));
                    if !rs.scoped_reveals || !valid || cards.len() > total {
                        return Err(bad(format!("queue[{i}]: impossible reveal scope")));
                    }
                    Task::ClearReveals(cards.clone())
                }
                TaskSave::DamageTriggers { effects } | TaskSave::EntryTriggers { effects } => {
                    let entry = matches!(t, TaskSave::EntryTriggers { .. });
                    let damage = rs.damage_zone.and_then(|zone| rs.zones[zone].damage);
                    if effects.len() > 10_000 || !entry && (damage.is_none() || !rs.wait_for_effect || rs.trigger_order != crate::catalog::TriggerOrder::Choose
                        || effects.is_empty() && damage.is_none_or(|rule| rule.check_in.is_none())) {
                        return Err(bad(format!("queue[{i}]: impossible trigger batch")));
                    }
                    let mut batch = Vec::new();
                    for (player, trigger) in effects {
                        let def = game.card_index.get(&trigger.card).copied().ok_or_else(|| bad(format!("queue: unknown card `{}`", trigger.card)))?;
                        if !ctx.find(trigger.source).is_some_and(|(owner, zone, pos)| owner == *player && players[owner].zones[zone][pos].def == def)
                            || game.cards[def].effects.get(trigger.effect).is_none_or(|effect| if entry {
                                !matches!(effect.trigger, Trigger::OnPlay | Trigger::OnCardPlayed)
                            } else {
                                matches!(effect.trigger, Trigger::OnResponse | Trigger::OnTaken | Trigger::Activate)
                            })
                            || trigger.chosen.is_some_and(|target| !exists(target)) {
                            return Err(bad(format!("queue[{i}]: impossible batched trigger")));
                        }
                        batch.push(EffectTask { player: *player, source: trigger.source, def, effect: trigger.effect, stage: 0, action: 0, sub: 0, chosen: trigger.chosen, number: None, expiry_group: None });
                    }
                    if entry { Task::EntryTriggers(batch) } else { Task::DamageTriggers(batch) }
                }
                TaskSave::Replace { player, target, leaving, tried, payment, applying, order } => {
                    // the card is still on the field, owned by the player asked; a move goes to a zone that is not a unit zone
                    let on_field = players.get(*player).is_some_and(|ps| {
                        ps.zones.iter().enumerate().any(|(z, zv)| (z == rs.roles.board || Some(z) == rs.roles.primary_unit || Some(z) == rs.roles.support_zone) && zv.iter().any(|c| c.handle == *target))
                    });
                    let to_ok = match leaving {
                        LeavingSave::Move { to, .. } => *to < rs.zones.len() && *to != rs.roles.board && Some(*to) != rs.roles.primary_unit && Some(*to) != rs.roles.support_zone,
                        _ => true,
                    };
                    let damage_ok = match leaving {
                        LeavingSave::Damage { n: dn, dealer, hit_by, .. } => rs.damage_zone.is_some() && *dn >= 1 && *dn <= 1000 && *dealer < n && hit_by.is_none_or(|h| exists(h)),
                        _ => true,
                    };
                    let parent = i.checked_sub(1).and_then(|index| s.stack.get(index));
                    let payment_ok = !*payment || matches!(parent, Some(TaskSave::Effect { stage: 3, .. } | TaskSave::AttackPayment { .. }));
                    let applying_ok = !*applying || matches!(s.stack.get(i + 1), Some(TaskSave::Effect { stage: 2 | 3, .. }));
                    let order_ok = order.as_ref().is_none_or(|order| {
                        let mut unique = BTreeSet::new();
                        *tried == 0 && order.declined.iter().chain(&order.selected).all(|&(def, effect, source)| {
                            exists(source) && unique.insert((def, effect, source)) && game.cards.get(def).is_some_and(|card|
                                effect.is_none_or(|effect| card.effects.get(effect).is_some_and(|effect| effect.trigger.replaces(leaving.leaving())
                                    || effect.or_event.is_some_and(|(trigger, _)| trigger.replaces(leaving.leaving())))))
                        })
                    });
                    if *player >= n || !(on_field || *applying && exists(*target)) || !to_ok || !damage_ok || !payment_ok || !applying_ok || *tried > 64 || !order_ok {
                        return Err(bad(format!("queue[{i}]: impossible replacement question")));
                    }
                    Task::Replace { player: *player, target: *target, leaving: leaving.leaving(), tried: *tried, payment: *payment, applying: *applying, order: order.clone() }
                }
                TaskSave::DestroyGroup { remaining, confirmed, protection } => {
                    let mut unique = std::collections::BTreeSet::new();
                    let child_ok = match s.stack.get(i + 1) {
                        Some(TaskSave::Replace { player, target, leaving: LeavingSave::DestroyedByEffect, applying, order: None, .. }) => {
                            protection.affected.iter().all(|handle| remaining.contains(&(*player, *handle)))
                                && (*applying || protection.is_empty() || protection.affected.contains(target)
                                    && protection.offered.last().is_some_and(|(owner, _)| owner == player))
                        }
                        None => protection.affected.is_empty()
                            && (sampled || s.prompt.as_ref().is_some_and(|prompt| prompt.purpose == "replacement-order")),
                        _ => false,
                    };
                    if protection.count && !matches!(i.checked_sub(1).and_then(|index| s.stack.get(index)), Some(TaskSave::Effect { stage: 2, .. }))
                        || !remaining.iter().chain(confirmed).all(|(player, target)| *player < n && exists(*target) && unique.insert(*target))
                        || !protection.offered.iter().all(|(owner, (def, effect, source))| *owner < n && exists(*source)
                            && game.cards.get(*def).is_some_and(|card| effect.is_none_or(|effect| card.effects.get(effect).is_some_and(|effect|
                                effect.trigger.replaces(Leaving::DestroyedByEffect) || effect.or_event.is_some_and(|(trigger, _)| trigger.replaces(Leaving::DestroyedByEffect))))))
                        || !child_ok {
                        return Err(bad(format!("queue[{i}]: impossible destruction group")));
                    }
                    Task::DestroyGroup { remaining: remaining.clone(), confirmed: confirmed.clone(), protection: protection.clone() }
                }
                TaskSave::Damage { player, left, discard_damage_cards, was_empty } => {
                    if rs.damage_batching != crate::catalog::DamageBatching::PerPoint || rs.damage_zone.is_none() || *player >= n || *left == 0 || *left > 1000 {
                        return Err(bad(format!("queue[{i}]: impossible rest of a damage")));
                    }
                    Task::Damage { player: *player, left: *left, discard_damage_cards: *discard_damage_cards, was_empty: *was_empty }
                }
                TaskSave::Enter { player, card, action, fire_play, rested, grouped } => {
                    let owner = players.iter().position(|ps| ps.zones.iter().flatten().any(|c| c.handle == *card));
                    let ok_action = action.is_none_or(|a| matches!(rs.actions.get(a), Some(ActionDef::Play { .. })));
                    if rs.replace_on_play.is_none() || *player >= n || owner != Some(*player) || !ok_action || action.is_some() && (!*fire_play || *grouped)
                        || *grouped && !stack.iter().any(|task| matches!(task, Task::EntryTriggers(_))) {
                        return Err(bad(format!("queue[{i}]: impossible card entry")));
                    }
                    // The card must lie outside the unit zones (a card already in play cannot be about to enter it) and its
                    // destination must have room, or be the board with the replace rule to make room.
                    let z = players[*player].zones.iter().position(|zv| zv.iter().any(|c| c.handle == *card)).expect("the owner was found above");
                    let in_unit_zone = z == rs.roles.board || Some(z) == rs.roles.primary_unit || Some(z) == rs.roles.support_zone;
                    let def = players[*player].zones[z].iter().find(|c| c.handle == *card).map(|c| c.def).expect("the card is in that zone");
                    let to = rs.kinds[game.cards[def].kind].play_to;
                    let room = rs.zones[to].capacity.is_none_or(|cap| (players[*player].zones[to].len() as u64) < cap as u64);
                    if in_unit_zone || !(room || (rs.replace_zones.contains(&to) && rs.replace_on_play.is_some())) {
                        return Err(bad(format!("queue[{i}]: impossible card entry (the card is already in play, or its zone has no room and no replace rule)")));
                    }
                    Task::Enter { player: *player, card: *card, action: *action, fire_play: *fire_play, rested: *rested, grouped: *grouped }
                }
                TaskSave::Window { window, actor, responders, pos, passes, depth } => {
                    if *window >= rs.windows.len()
                        || *depth > MAX_WINDOW_DEPTH
                        || rs.windows[*window].nested.is_some() != (*depth > 0)
                        || rs.windows[*window].nested.is_some_and(|n| *depth > n.limit)
                        || *actor >= n
                        || responders.is_empty()
                        || responders.iter().any(|r| *r >= n)
                        || *pos > 1_000_000_000
                        || *passes > responders.len()
                    {
                        return Err(bad(format!("queue[{i}]: impossible response window")));
                    }
                    Task::Window { window: *window, actor: *actor, responders: responders.clone(), pos: *pos, passes: *passes, depth: *depth }
                }
            };
            stack.push(task);
        }
        // An effect waits on a cost question only while it is the top of the queue with that question open.
        for (i, t) in stack.iter().enumerate() {
            if !sampled && matches!(t, Task::Effect(e) if e.stage == 1) && (i + 1 != stack.len() || s.prompt.as_ref().map(|p| p.purpose.as_str()) != Some("pay-cost")) {
                return Err(bad("an effect is waiting on a cost question that is not open".into()));
            }
        }

        // The open question.
        let prompt = match &s.prompt {
            None => None,
            Some(p) => {
                let purpose = purpose_of(&p.purpose).ok_or_else(|| bad(format!("unknown question purpose `{}`", p.purpose)))?;
                if p.player >= n || p.options.is_empty() || p.options.len() > 10_000 {
                    return Err(bad("impossible question".into()));
                }
                let options: Vec<Opt> = p
                    .options
                    .iter()
                    .map(|o| match *o {
                        OptSave::Yes => Opt::Yes,
                        OptSave::No => Opt::No,
                        OptSave::Pass => Opt::Pass,
                        OptSave::Card { card } => Opt::Card(card),
                        OptSave::Redirect { card } => Opt::Redirect(card),
                        OptSave::Counter { card } => Opt::Counter(card),
                        OptSave::CounterTo { card, target } => Opt::CounterTo { card, target },
                        OptSave::Seat { seat } => Opt::Seat(seat),
                        OptSave::Trigger { card, effect } => Opt::Trigger { card, effect },
                        OptSave::Mode { index } => Opt::Mode(index),
                    })
                    .collect();
                let find = |h: Handle| -> Option<(usize, usize)> {
                    players.iter().enumerate().find_map(|(pl, ps)| ps.zones.iter().position(|z| z.iter().any(|c| c.handle == h)).map(|z| (pl, z)))
                };
                let top_effect = match stack.last() {
                    Some(Task::Effect(e)) => Some(*e),
                    _ => None,
                };
                // The part of the cost a stage-3 effect is paying (for alternatives, the chosen one; the tests below read its own progress).
                let top_raw = top_effect;
                let whole_part = |e: EffectTask| -> Option<&Cost> { game.cards[e.def].effects[e.effect].cost.as_ref().and_then(|c| c.question_parts().get(e.action).copied()) };
                let top_effect = top_effect.map(|e| if e.stage == 3 { EffectTask { sub: whole_part(e).map_or(e.sub, |c| c.active(e.sub).1), ..e } } else { e });
                let cost_part = |_e: EffectTask| -> Option<&Cost> { top_raw.and_then(|r| whole_part(r).map(|c| c.active(r.sub).0)) };
                let ok = if let Some(Task::AttackPayment { player, attacker, flags, legacy_discard, cursor, .. }) = stack.last() {
                    let cost = attack_payment_cost(&game, flags, *legacy_discard).expect("already validated");
                    matches!(cost_step(&ctx, *player, *attacker, &cost, *cursor), CostStep::Ask(expected)
                        if expected == (Prompt { player: p.player, purpose, options: options.clone(), auto: p.auto }))
                } else { match purpose {
                    // checked against the open resource questions once the state is built
                    Purpose::ResourcePick => true,
                    Purpose::PayCost => {
                        options == [Opt::Yes, Opt::No] && top_effect.is_some_and(|e| e.stage == 1 && e.player == p.player)
                    }
                    Purpose::MoveGiven => top_raw.is_some_and(|e| {
                        e.player == p.player
                            && match e.stage {
                                3 => matches!(cost_part(e), Some(Cost::DetachChosen { count }) if top_effect.is_some_and(|x| x.sub < *count) && !options.is_empty() && options == crate::state::given_options(&ctx, p.player, None)),
                                2 => game.cards[e.def].effects[e.effect].actions.get(e.action).and_then(|b| crate::state::move_given_options(&ctx, &e, b)).is_some_and(|o| o == options),
                                _ => false,
                            }
                    }),
                    Purpose::CostAlternative => top_raw.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 3
                            && e.sub >> crate::catalog::ALT_SHIFT == 0
                            && matches!(whole_part(e), Some(c @ Cost::Either(_)) if !options.is_empty() && options == crate::state::cost_alternative_options(&ctx, p.player, c, Some(e.source)))
                    }),
                    Purpose::Discard => {
                        top_effect.is_some_and(|e| matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::Discard { .. } | Block::DiscardTo { .. })) && e.stage == 2)
                            && options.iter().all(|o| matches!(o, Opt::Card(h) if find(*h) == Some((p.player, rs.roles.hand))))
                    }
                    Purpose::Target => {
                        top_effect.is_some_and(|e| {
                            e.player == p.player
                                && e.stage == 2
                                && match game.cards[e.def].effects[e.effect].actions.get(e.action).and_then(|b| b.selector()) {
                                    Some(sel) if sel.pick.is_none() => {
                                        let who_ok = match sel.chooser {
                                            Chooser::SelfPlayer => p.player == e.player,
                                            Chooser::Opponent => p.player != e.player && p.player < n,
                                            _ => false,
                                        };
                                        who_ok && options.iter().all(|o| matches!(o, Opt::Card(h) if find(*h).is_some_and(|(_, z)| sel.filter.has_zone(z))))
                                    }
                                    _ => false,
                                }
                        })
                    }
                    Purpose::Pick => top_effect.is_some_and(|e| {
                        matches!(e.stage, 2 | APPLY_SELECTION)
                            && match game.cards[e.def].effects[e.effect].actions.get(e.action) {
                                Some(b) if e.sub & crate::state::GIVE_PICK != 0 && matches!(b, Block::Give { up_to: true, .. }) => {
                                    p.player == e.player && !options.is_empty() && options == crate::state::give_rested_options(&ctx, &e, b)
                                }
                                Some(b) if e.sub == 1 && crate::state::give_from_pool_choice(b, false) => {
                                    p.player == e.player && !options.is_empty() && options == crate::state::pool_give_options(&ctx, b, e.chosen)
                                }
                                Some(b) => match b.active_selector(e.sub) {
                                    Some(sel) if sel.pick.is_some() => {
                                        e.sub & (crate::state::ORDER_PHASE | crate::state::COUNT_PHASE) == 0
                                            && pick_options(&ctx.clone_with_number(e.number).with_chosen(e.chosen), e.player, crate::state::pick_count(b, e.sub), sel, sel.pick.unwrap_or(Pick { min: 0, max: 0, count: false, distinct: false, distinct_kinds: false, total: None }), b, Some(e.source)).is_some_and(|(who, opts)| who == p.player && opts == options)
                                    }
                                    _ => false,
                                },
                                None => false,
                            }
                    }),
                    Purpose::CostDiscard if matches!(stack.last(), Some(Task::AttackCost { .. })) => {
                        // an attack's cost: any card of the hand of the player whose attack it is
                        matches!(stack.last(), Some(Task::AttackCost { player, .. }) if *player == p.player)
                            && options == players[p.player].zones[rs.roles.hand].iter().map(|c| Opt::Card(c.handle)).collect::<Vec<_>>()
                    }
                    Purpose::CostDiscard => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 3
                            && matches!(cost_part(e), Some(Cost::Discard { filter, count }) if e.sub < *count && !options.is_empty() && options == cost_discard_options(&ctx, p.player, filter))
                    }),
                    Purpose::CostPick => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 3
                            && !options.is_empty() && matches!(cost_part(e), Some(Cost::Choose { block, count, .. }) if
                                (e.sub < *count && options == cost_choose_options(&ctx, p.player, block, Some(e.source)))
                                || (e.sub == 1 && crate::state::give_from_pool_choice(block, true)
                                    && options == crate::state::pool_give_options(&ctx, block, e.chosen)))
                    }),
                    Purpose::PlaceEnd => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::LookTop { rest: LookRest::TopOrBottom, .. }))
                            && matches!(look_phase(e.sub), LookPhase::End(m) if m >= 1 && m <= players[p.player].zones[rs.roles.library].len())
                            && options == [Opt::Yes, Opt::No]
                    }),
                    Purpose::TopOrBottom => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 3
                            && e.sub == 0
                            && options == [Opt::Yes, Opt::No]
                            && match cost_part(e) {
                                Some(Cost::BufferCards { from: BufferEnd::Either, to, .. }) => options == top_or_bottom_options(&ctx, p.player, *to),
                                Some(Cost::TurnBuffer { from: BufferEnd::Either, up, .. }) => options == crate::state::turn_end_options(&ctx, p.player, *up),
                                _ => false,
                            }
                    }),
                    Purpose::ChooseOne => top_effect.is_some_and(|e| {
                        e.stage == 2
                            && match game.cards[e.def].effects[e.effect].actions.get(e.action) {
                                Some(Block::Choose { modes, opponent }) => {
                                    let who_ok = if *opponent { p.player != e.player && p.player < n } else { p.player == e.player };
                                    who_ok && options == (0..modes.len()).map(Opt::Mode).collect::<Vec<_>>()
                                }
                                _ => false,
                            }
                    }),
                    Purpose::BlindHand | Purpose::ArrangeHand => top_effect.is_some_and(|task| {
                        task.stage == 2 && game.cards[task.def].effects[task.effect].actions.get(task.action)
                            .and_then(|block| crate::state::blind_hand_prompt(&ctx, task.player, task.sub, block))
                            .is_some_and(|want| want.player == p.player && want.purpose == purpose && want.options == options && !p.auto)
                    }),
                    Purpose::HowMany => top_effect.is_some_and(|e| {
                        matches!(e.stage, 2 | APPLY_SELECTION)
                            && game.cards[e.def].effects[e.effect].actions.get(e.action).is_some_and(|b| {
                                if matches!(b, Block::Give { up_to: true, .. }) {
                                    e.player == p.player && crate::state::give_amount_options(&ctx, &e, b) == options
                                } else {
                                    how_many_options(&ctx, e.player, b, e.sub, game.cards[e.def].kind).is_some_and(|(who, opts)| who == p.player && opts == options)
                                }
                            })
                    }),
                    Purpose::TopOrder if top_effect.is_some_and(|e| e.stage == 2 && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::Move { order: true, top: true, .. }))) => {
                        top_effect.is_some_and(|e| crate::state::order_turn(&ctx, e.player, e.sub, true).is_some_and(|(who, o)| who == p.player && o.len() >= 2 && o == options))
                    }
                    Purpose::TopOrder => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::LookTop { rest: LookRest::Top | LookRest::TopOrBottom, .. }))
                            && matches!(look_phase(e.sub), LookPhase::Arrange(m, left) if left >= 2 && left <= m && options == arrange_options(&ctx, p.player, m, left))
                    }),
                    Purpose::Replace => match stack.last() {
                        Some(Task::Enter { player, card, .. }) => {
                            let to = find(*card).map(|(_, z)| rs.kinds[game.cards[players[p.player].zones.get(z).and_then(|zv| zv.iter().find(|c| c.handle == *card)).map_or(0, |c| c.def)].kind].play_to);
                            let board = to.map(|t| &players[p.player].zones[t]);
                            *player == p.player
                                && to.is_some_and(|t| players[p.player].zones[t].len() as u64 >= rs.zones[t].capacity.unwrap_or(u32::MAX) as u64 && rs.replace_zones.contains(&t))
                                && find(*card).is_some_and(|(o, z)| o == p.player && Some(z) != to)
                                && board.is_some_and(|b| options == b.iter().map(|c| Opt::Card(c.handle)).collect::<Vec<_>>())
                        }
                        _ => false,
                    },
                    Purpose::TakeTop => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && match (game.cards[e.def].effects[e.effect].actions.get(e.action), look_phase(e.sub)) {
                                (Some(b @ Block::LookTop { take, .. }), LookPhase::Take(k)) => {
                                    k < *take && look_remaining(&ctx, p.player, b, e.number, k) > 0 && options == look_take_options(&ctx, p.player, b, e.number, k)
                                }
                                _ => false,
                            }
                    }),
                    Purpose::BottomOrder if top_effect.is_some_and(|e| e.stage == 2 && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::Move { order: true, top: false, .. }))) => {
                        top_effect.is_some_and(|e| crate::state::order_turn(&ctx, e.player, e.sub, false).is_some_and(|(who, o)| who == p.player && o.len() >= 2 && o == options))
                    }
                    Purpose::BottomOrder if top_effect.is_some_and(|e| e.stage == 3) => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && matches!(cost_part(e), Some(Cost::Choose { count, order: true, .. }) if {
                                let extra = game.cards[e.def].effects[e.effect].cost.as_ref().map_or(0, |c| c.order_extra(game.ruleset.roles.library));
                                e.sub >= *count && 2 * *count + extra - e.sub >= 2 && options == cost_order_options(&ctx, p.player, *count + extra, 2 * *count + extra - e.sub)
                            })
                    }),
                    Purpose::BottomOrder => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && matches!(look_phase(e.sub), LookPhase::Bottom(left) if left >= 1)
                            && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::LookTop { order_rest: true, rest: LookRest::Bottom, .. }))
                            && options == order_options(&ctx, p.player, e.sub as usize)
                    }),
                    Purpose::Search => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && match game.cards[e.def].effects[e.effect].actions.get(e.action) {
                                Some(Block::Search { filter, .. }) => options == search_options(&ctx, p.player, filter),
                                _ => false,
                            }
                    }),
                    Purpose::FirstPlayer => match stack.last() {
                        Some(Task::Setup { step, pos }) => {
                            (match rs.setup.get(*step) {
                                Some(Step::FirstPlayer { mode: FirstMode::Choice { seat } }) => *seat == p.player,
                                Some(Step::FirstPlayer { mode: FirstMode::FlipChoice }) => *pos >= 1 && *pos - 1 == p.player,
                                _ => false,
                            }) && options == (0..n).map(Opt::Seat).collect::<Vec<_>>()
                        }
                        _ => false,
                    },
                    Purpose::Mulligan => match stack.last() {
                        Some(Task::Setup { step, pos }) => {
                            matches!(rs.setup.get(*step), Some(Step::Mulligan))
                                && *pos < n
                                && (s.active + *pos) % n == p.player
                                && options == [Opt::Yes, Opt::No]
                        }
                        _ => false,
                    },
                    Purpose::BufferToLibrary | Purpose::BufferOrder => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && game.cards[e.def].effects[e.effect].actions.get(e.action).is_some_and(|b| {
                                crate::state::arrange_buffer_options(&ctx, p.player, b, e.sub).is_some_and(|(pp, o)| pp == purpose && o == options)
                            })
                    }),
                    Purpose::LookBuffer => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && e.sub == 0
                            && game.cards[e.def].effects[e.effect].actions.get(e.action).is_some_and(|b| matches!(b, Block::LookBuffer { .. }) && options == crate::state::look_buffer_options(&ctx, p.player, b))
                    }),
                    Purpose::BufferPlace => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::LookBuffer { .. }))
                            && crate::state::buffer_place_options(&ctx, p.player, e.sub).is_some_and(|o| o == options)
                    }),
                    Purpose::ReturnResource if top_effect.is_some_and(|e| e.stage == 3) => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && match cost_part(e) {
                                Some(Cost::ReturnChosen { count, or_more }) => {
                                    let mut o = crate::state::return_options(&ctx, p.player, false);
                                    if e.sub >= *count && *or_more {
                                        o.push(Opt::No);
                                    }
                                    (e.sub < *count || *or_more) && !o.is_empty() && options == o
                                }
                                _ => false,
                            }
                    }),
                    Purpose::ReturnResource => top_effect.is_some_and(|e| {
                        e.stage == 2
                            && match game.cards[e.def].effects[e.effect].actions.get(e.action) {
                                Some(Block::ReturnChosen { count, who, down_to, active_only }) => {
                                    let more = match down_to {
                                        Some(a) => (crate::state::resources_on_field(&ctx, p.player) as i64) > ctx.amount(e.player, Some(e.source), a),
                                        None => e.sub < *count,
                                    };
                                    ctx.who_players(*who, e.player).first() == Some(&p.player) && more && options == crate::state::return_options(&ctx, p.player, *active_only)
                                }
                                _ => false,
                            }
                    }),
                    Purpose::Peek => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && game.cards[e.def].effects[e.effect].actions.get(e.action).is_some_and(|b| matches!(b, Block::Peek { .. }) && options == crate::state::peek_options(&ctx, e.player, b))
                    }),
                    Purpose::ChooseNumber => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::ChooseNumber { min, max }) if options == (*min as usize..=*max as usize).map(Opt::Mode).collect::<Vec<_>>())
                    }),
                    Purpose::May => top_effect.is_some_and(|e| {
                        e.stage == 2
                            && game.cards[e.def].effects[e.effect].actions.get(e.action).is_some_and(|b| {
                                matches!(b, Block::May { .. })
                                    && crate::state::may_options(&ctx, &e, b, |c| crate::state::effect_conditions_hold(&ctx, &stack, &e, std::slice::from_ref(c))) == (p.player, options.clone())
                            })
                    }),
                    Purpose::ReplaceMay => matches!(stack.last(), Some(Task::Replace { player, applying: false, .. }) if *player == p.player) && options == [Opt::Yes, Opt::No],
                    Purpose::ReplacementOrder => matches!(stack.last(), Some(Task::DestroyGroup { protection, .. }) if protection.affected.is_empty())
                        || matches!(stack.last(), Some(Task::Replace { order: Some(order), applying: false, .. }) if order.selected.is_none()),
                    Purpose::ReplaceInstead => {
                        matches!(stack.last(), Some(Task::Replace { player, applying: false, .. }) if *player == p.player) && options == crate::state::replace_options(&ctx, p.player)
                    }
                    Purpose::DelayedOrder | Purpose::EndPhaseOrder => {
                        (stack.is_empty() && s.ending && ending_processes(&ctx).is_some_and(|(who, due)| {
                            due.len() >= 2 && ending_prompt(who, &due) == (Prompt { player: p.player, purpose, options: options.clone(), auto: p.auto })
                        })) || (purpose == Purpose::DelayedOrder && matches!(stack.last(), Some(Task::Battle { step, .. }) if *step >= 2)
                            && delayed_due_at(&ctx, s.turn, crate::catalog::DelayedAt::EndOfBattle).is_some_and(|(who, due)| who == p.player && due.len() >= 2 && options == (0..due.len()).map(Opt::Mode).collect::<Vec<_>>()))
                    }
                    Purpose::PlayFirst => top_effect.is_some_and(|e| {
                        e.player == p.player
                            && e.stage == 2
                            && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::Play { src: PlaySource::Picked, .. }))
                            && options.len() >= 2
                            && options == crate::state::picked_play_options(&ctx, p.player)
                    }),
                    Purpose::Taken => {
                        options == [Opt::Yes, Opt::No] && matches!(stack.last(), Some(Task::Taken { player, .. }) if *player == p.player)
                    }
                    Purpose::Order => match stack.last() {
                        Some(Task::Order { player, rest, .. }) => {
                            *player == p.player
                                && rest.len() >= 2
                                && options == rest.iter().map(|t| Opt::Trigger { card: t.source, effect: t.effect }).collect::<Vec<_>>()
                        }
                        _ => false,
                    },
                    Purpose::Respond => match stack.last() {
                        // Exactly what the engine would offer this responder: Pass, then every
                        // response card in the zone that they can pay for and have room to play.
                        Some(Task::Window { window, responders, pos, .. }) => {
                            let battle = match stack[..stack.len() - 1].iter().rev().find(|x| matches!(x, Task::Battle { .. })) {
                                Some(Task::Battle { target, redirects, held_blocker, .. }) => Some((*target, *redirects, *held_blocker)),
                                _ => None,
                            };
                            responders[*pos % responders.len()] == p.player
                                && (options == crate::state::response_options(&ctx, *window, p.player, battle, false)
                                    || options == crate::state::response_options(&ctx, *window, p.player, battle, true))
                        }
                        _ => false,
                    },
                }};
                if !ok {
                    return Err(bad(format!("the open `{}` question does not fit the queue", p.purpose)));
                }
                Some(Prompt { player: p.player, purpose, options, auto: p.auto })
            }
        };
        // An effect kept for the end of a battle needs the battle.
        if players.iter().any(|ps| ps.delayed.iter().any(|d| d.at(&game) == crate::catalog::DelayedAt::EndOfBattle)) && !stack.iter().any(|t| matches!(t, Task::Battle { .. })) {
            return Err(bad("an effect is kept for the end of a battle but no battle is under way".into()));
        }
        // The end-of-turn state is only possible in the last phase while effects are resolving.
        // (A sampled state may also wait for the order question of the effects kept for the end of the turn, rebuilt below.)
        let delayed_question = sampled && {
            let ctx = crate::state::Ctx::new(&game, &players, &s.alive, s.active).at_turn(s.turn);
            ending_processes(&ctx).is_some_and(|(_, due)| due.len() >= 2)
        };
        if s.ending && (s.phase + 1 != rs.phases.len() || !s.phase_started || (stack.is_empty() && prompt.is_none() && s.result.is_none() && !delayed_question)) {
            return Err(bad("the turn is ending but the last phase is not running effects".into()));
        }
        // Where the game can be waiting.
        match (&s.result, &prompt) {
            (Some(r), _) => {
                if !stack.is_empty() || prompt.is_some() {
                    return Err(bad("a finished game cannot have a queue or an open question".into()));
                }
                if r.winner.is_some_and(|w| w >= n) {
                    return Err(bad("the winner does not exist".into()));
                }
            }
            (None, None) => {
                if !stack.is_empty() && !sampled {
                    return Err(bad("the queue is not empty but no question is open".into()));
                }
                if !stack.is_empty() || delayed_question {
                    // sampled: the question is rebuilt from the queue (or from the kept effects) by the caller
                } else if !s.phase_started || rs.phases[s.phase].allow.is_empty() {
                    return Err(bad("a game in progress must be waiting for a choice".into()));
                }
                if !s.alive[s.active] {
                    return Err(bad("the active player is out of the game".into()));
                }
            }
            (None, Some(_)) => {}
        }
        if s.result.is_none() && s.alive.iter().filter(|a| **a).count() < 2 {
            return Err(bad("a game in progress needs at least two players in it".into()));
        }

        let setup_running = matches!(stack.first(), Some(Task::Setup { .. }));
        let mut st = State {
            game: GameRef(game),
            seed: s.seed,
            deck_ids,
            rng,
            turn: s.turn,
            active: s.active,
            phase: s.phase,
            phase_started: s.phase_started,
            place_given_at_turn_start: s.place_given_at_turn_start,
            actions_this_turn: s.actions_this_turn,
            players,
            alive: s.alive.clone(),
            stack,
            prompt,
            result: s.result.clone(),
            history: s.history.clone(),
            setup_deck_outs: setup_running.then(|| vec![false; n]),
            queued: Vec::new(),
            queued_taken: Vec::new(),
            queued_damage: None,
            first_seat: s.first_seat,
            turns_taken: s.turns_taken.clone(),
            used,
            ending: s.ending,
            steps: 0,
            audit: None,
            shuffled: None,
            family: None,
            picked: s.picked.clone(),
            memories: s.memories.clone(),
            revealed_buffer: s.revealed_buffer.clone(),
            cost_reveals: s.cost_reveals.clone(),
            event_from: None,
            buffer_leaving: None,
            resource_picks: Vec::new(),
        };
        for p in &s.resource_picks {
            let kind = pick_kind_of(&p.kind).ok_or_else(|| bad(format!("unknown resource question kind `{}`", p.kind)))?;
            let distinct = |list: &[Handle]| list.iter().enumerate().all(|(i, h)| !list[..i].contains(h));
            if p.decider >= n || p.owner >= n || p.candidates.len() > 1000 || !distinct(&p.candidates) || !distinct(&p.taken) || !distinct(&p.chosen)
                || p.taken.is_empty() || p.taken.len() >= p.candidates.len() || p.chosen.len() > p.taken.len()
                || !p.taken.iter().chain(&p.chosen).all(|h| p.candidates.contains(h))
                || !p.candidates.iter().all(|&h| st.card_path(h).is_some_and(|(o, ..)| o == p.owner))
            {
                return Err(bad("impossible resource question".into()));
            }
            st.resource_picks.push(ResourcePick { decider: p.decider, owner: p.owner, kind, payment: p.payment && kind == PickKind::Rest, candidates: p.candidates.clone(), taken: p.taken.clone(), chosen: p.chosen.clone() });
        }
        if let Some(question) = st.prompt.as_ref().filter(|question| question.purpose == Purpose::ResourcePick) {
            if st.resource_picks.first().is_none_or(|pick| pick.decider != question.player) || question.auto || st.resource_pick_options().as_ref() != Some(&question.options) {
                return Err(bad("the resource question does not match the open resource choices".into()));
            }
        } else if !sampled && !st.resource_picks.is_empty() && st.prompt.is_none() && st.result.is_none() {
            return Err(bad("open resource choices need their question".into()));
        }
        if let Some(question) = st.prompt.as_ref().filter(|question| question.purpose == Purpose::ReplacementOrder) {
            if !st.replacement_order().is_some_and(|(player, order)| order.len() >= 2 && player == question.player
                && !question.auto && question.options.iter().copied().eq((0..order.len()).map(Opt::Mode))) {
                return Err(bad("the replacement-order question does not match the pending replacements".into()));
            }
        }
        if !sampled && st.state_hash() != s.hash {
            return Err(SaveError::Mismatch("the saved fingerprint does not match the saved state (the file was damaged or edited)".into()));
        }
        // Verify the old fingerprint first, then resume with the current counter choices.
        if let Some(options) = st.response_prompt_options(false) {
            st.prompt.as_mut().expect("response prompt exists").options = options;
        }
        Ok(st)
    }
}

fn is_zero_u8(x: &u8) -> bool {
    *x == 0
}
